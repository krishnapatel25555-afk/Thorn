"""No-cost operational probe, never a primary trial. Separate capture (no execution) from grading."""

import argparse
import datetime
from contextlib import contextmanager
import socket
import subprocess
import sys
import tarfile
import time
from urllib.parse import urlsplit
from adapters import check_llama_props
import hashlib
import json
import os
from pathlib import Path
import re
from adapters import Model
from experiment import Corpus, LANGS, canonical, exercise, jsonl, messages, sha
from judge import RemoteJudge
from report import check_wire
from pilot import P, plan
import run
import headroom


def bundle(corpus):
    design = plan(corpus)
    key = design["task"]
    spec = run.git("show", run.BASE + ":spec/thorn.md").decode("utf-8")
    return {
        "scope": "unscored-local-dev-capture-v1",
        "corpus": run.MARK,
        "language": run.BASE,
        "task": key,
        "params": P,
        "spec_sha256": sha(spec.encode()),
        "messages": {lg: messages(corpus.public(key, lg), lg, spec) for lg in LANGS},
    }


def outside(path, corpus=None):
    p = path.resolve()
    if p.is_relative_to(run.ROOT.resolve()) or (corpus and p.is_relative_to(corpus.root)):
        raise ValueError("private artifact must stay outside both repositories")
    return p


def load_json(path):
    return json.loads(path.read_bytes())


def file_sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def enrollment(cfg):
    keys = {
        "kind",
        "id",
        "model",
        "base_url",
        "revision",
        "tokenizer_revision",
        "sampling",
        "weight_manifest_sha256",
        "engine_sha256",
        "template_sha256",
        "count_endpoint_usd",
        "usd_per_million",
    }
    if (
        set(cfg) != keys
        or cfg["kind"] != "llamacpp"
        or not re.fullmatch("[a-z0-9_-]{1,40}", cfg["id"])
    ):
        raise ValueError("only a pinned, no-cost local llama.cpp pilot is supported")
    for k, width in (
        ("revision", 40),
        ("tokenizer_revision", 40),
        ("weight_manifest_sha256", 64),
        ("engine_sha256", 64),
        ("template_sha256", 64),
    ):
        if not re.fullmatch("[a-f0-9]{" + str(width) + "}", cfg[k]):
            raise ValueError("missing local " + k)
    if (
        cfg["count_endpoint_usd"] != 0
        or cfg["usd_per_million"] != {"input": "0", "cached_input": "0", "output": "0"}
        or cfg["sampling"] != {"temperature": 0.4, "top_p": 0.95, "top_k": 40}
    ):
        raise ValueError("local pilot is zero-charge with one fixed common sampler")
    Model(cfg, P)  # verifies the loopback endpoint; performs no request


@contextmanager
def owned_server(a, cfg):
    """Launch the verified archive member on an unused loopback port, with its actual mapped GGUF.
    This is local operator evidence, not hardware attestation against a malicious host."""
    if not sys.platform.startswith("linux"):
        raise ValueError("native pilot server attachment needs Linux")
    exe = a.server_binary.resolve()
    weights = a.weights.resolve()
    with tarfile.open(a.engine_archive) as arch:
        members = [m for m in arch if m.isfile() and Path(m.name).name == "llama-server"]
        if len(members) != 1:
            raise ValueError("archive does not identify a single server executable")
        with arch.extractfile(members[0]) as f:
            binary_hash = hashlib.file_digest(f, "sha256").hexdigest()
    if binary_hash != file_sha(exe):
        raise ValueError("server executable differs from verified archive member")
    u = urlsplit(cfg["base_url"])
    if u.hostname != "127.0.0.1" or not u.port:
        raise ValueError("pilot needs dedicated IPv4 loopback port")
    if a.chat_template_file and file_sha(a.chat_template_file) != cfg["template_sha256"]:
        raise ValueError("local template differs")
    argv = [
        str(exe),
        "-m",
        str(weights),
        "-a",
        cfg["model"],
        "--host",
        "127.0.0.1",
        "--port",
        str(u.port),
        "-t",
        "2",
        "-tb",
        "2",
        "-ngl",
        "0",
        "-c",
        "16384",
        "-np",
        "1",
        "--no-webui",
        "--no-context-shift",
        "--no-warmup",
    ]
    if a.chat_template_file:
        argv += ["--chat-template-file", str(a.chat_template_file.resolve())]
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", u.port))
    env = {
        "PATH": "/usr/bin:/bin",
        "LANG": "C.UTF-8",
        "HOME": str(a.out.resolve()),
        "LD_LIBRARY_PATH": str(exe.parent),
    }
    with (a.out / "server.private.log").open("xb") as stream:
        proc = subprocess.Popen(
            argv, env=env, stdin=subprocess.DEVNULL, stdout=stream, stderr=stream
        )
        try:
            model = Model(cfg, P)
            until = time.monotonic() + 90
            while time.monotonic() < until:
                if proc.poll() is not None:
                    raise ValueError("verified local server exited during startup")
                try:
                    props = model.exchange("/props", None)
                except RuntimeError:
                    time.sleep(0.3)
                    continue
                if props.get("model_alias") != cfg["model"]:
                    time.sleep(0.3)
                    continue
                break
            else:
                raise ValueError("verified local server never became ready")
            check_llama_props(cfg, P, props)
            if (
                not props.get("model_path")
                or not weights.samefile(props["model_path"])
                or not props.get("build_info")
            ):
                raise ValueError("live server does not identify the verified weights and build")
            path = Path("/proc") / str(proc.pid)
            if not exe.samefile(path / "exe"):
                raise ValueError("owned PID executable mismatch")
            stat = weights.stat()
            expected = (os.major(stat.st_dev), os.minor(stat.st_dev), stat.st_ino)
            maps = (path / "maps").read_text().splitlines()

            def identity(line):
                fields = line.split(maxsplit=5)
                dev = fields[3].split(":")
                return int(dev[0], 16), int(dev[1], 16), int(fields[4])

            if not any(identity(line) == expected for line in maps):
                raise ValueError("GGUF not mapped by owned server PID")
            # Confirm the loopback listener inode belongs to this PID, not another server.
            table = (path / "net" / "tcp").read_text().splitlines()[1:]
            inodes = {
                line.split()[9]
                for line in table
                if line.split()[1].upper() == f"0100007F:{u.port:04X}" and line.split()[3] == "0A"
            }
            own = set()
            for fd in (path / "fd").iterdir():
                try:
                    own.add(os.readlink(fd))
                except FileNotFoundError:
                    pass
            if not any("socket:[" + inode + "]" in own for inode in inodes):
                raise ValueError("serving port does not belong to owned PID")
            proof = {
                "binary_sha256": binary_hash,
                "verified_model_file": weights.name,
                "build_info": props["build_info"],
                "mapped_weight": True,
                "owned_loopback_listener": True,
                "context": props["default_generation_settings"]["n_ctx"],
                "argv": argv,
            }
            yield proof
            if proc.poll() is not None:
                raise ValueError("verified server disappeared during capture")
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(5)


def capture(a):
    data = load_json(a.bundle)
    cfg = load_json(a.model)
    enrollment(cfg)
    if (
        sha(canonical(cfg)) != a.enrollment_sha256
        or sha(canonical(data)) != a.bundle_sha256
        or data["scope"] != "unscored-local-dev-capture-v1"
        or data["corpus"] != run.MARK
        or data["language"] != run.BASE
        or data["params"] != P
        or set(data["messages"]) != set(LANGS)
    ):
        raise ValueError("bundle or enrollment differs from independently locked commitments")
    if (
        file_sha(a.engine_archive) != cfg["engine_sha256"]
        or sha(canonical({a.weights.name: file_sha(a.weights)})) != cfg["weight_manifest_sha256"]
    ):
        raise ValueError("runtime archive or weight artifact differs from enrollment")
    if run.git("status", "--porcelain", "--", "eval").strip():
        raise ValueError("use clean checked-out harness")
    out = outside(a.out)
    out.mkdir(mode=0o700, parents=True, exist_ok=False)
    with owned_server(a, cfg) as proven:
        header = {
            "scope": data["scope"],
            "server_provenance": proven,
            "bundle_sha256": a.bundle_sha256,
            "enrollment_sha256": a.enrollment_sha256,
            "model": cfg,
            "harness": run.git("rev-parse", "HEAD").decode().strip(),
            "started_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
            "status": "generation only; no code executed or scored",
        }
        (out / "capture.json").write_bytes(canonical(header) + b"\n")
        for lg in LANGS:
            with (out / (lg + ".wire.jsonl")).open("xb") as native:

                def log(event, detail):
                    native.write(canonical({"event": event, "utc": run.now(), **detail}) + b"\n")
                    native.flush()
                    os.fsync(native.fileno())

                answer = Model(cfg, P, audit=log).complete(data["messages"][lg])
                with (out / (lg + ".answer.json")).open("xb") as f:
                    f.write(canonical(answer) + b"\n")
            # No model-generated text or task detail in stdout.
            print(lg, json.dumps(answer["usage"], sort_keys=True), flush=True)


def grade(a):
    corpus = Corpus(a.corpus, run.MARK)
    data = bundle(corpus)
    hdr = load_json(a.capture / "capture.json")
    cfg = hdr["model"]
    enrollment(cfg)
    if (
        sha(canonical(data)) != hdr["bundle_sha256"]
        or sha(canonical(cfg)) != hdr["enrollment_sha256"]
        or hdr["enrollment_sha256"] != a.enrollment_sha256
        or hdr["harness"] != run.git("rev-parse", "HEAD").decode().strip()
        or run.git("status", "--porcelain", "--", "eval").strip()
    ):
        raise ValueError("cannot regrade a changed pilot enrollment, bundle or harness")
    key = data["task"]
    spec = run.git("show", run.BASE + ":spec/thorn.md").decode("utf-8")
    grades = {}
    ids = set()
    if not all(
        (a.capture / (language + ".answer.json")).is_file()
        and (a.capture / (language + ".wire.jsonl")).is_file()
        for language in LANGS
    ):
        raise ValueError("do not grade incomplete capture")
    answers = {}
    for lg in LANGS:
        task = corpus.public(key, lg)
        answer = load_json(a.capture / (lg + ".answer.json"))
        receipt = jsonl(a.capture / (lg + ".wire.jsonl"))
        pre = [
            {"event": "start"},
            {"messages": data["messages"][lg]},
            {"event": "response", "attempt": 1, **answer},
            {"event": "awaiting_grade"},
            {"attempt": 1},
        ]
        check_wire(receipt, pre, cfg, P, task, lg, spec, ids, capture_only=True)
        answers[lg] = (answer, receipt)
    # Only after every frozen prompt, native receipt and source matches do we open a judge.
    judge = RemoteJudge(a.image, a.judge_connection)
    judge.preflight(run.BASE)
    headroom.check(judge)
    ids = set()
    for lg in LANGS:
        task = corpus.public(key, lg)
        answer, receipt = answers[lg]
        es = [{"event": "start"}]

        class Recorded:
            def complete(self, prompt):
                if prompt != data["messages"][lg]:
                    raise ValueError("capture prompt differs from freeze")
                return answer

        exercise(
            task=task,
            lang=lg,
            spec=spec,
            adapter=Recorded(),
            judge=judge,
            hidden=lambda: corpus.hidden(key),
            attempts=1,
            log=lambda e, d: es.append({"event": e, **d}),
        )
        check_wire(receipt, es, cfg, P, task, lg, spec, ids)
        grades[lg] = es[-1]
    with outside(a.out, corpus).open("xb") as f:
        f.write(
            canonical({"scope": "operational only; not primary results", "grades": grades}) + b"\n"
        )
    print("Independently graded five preselected dev pilot programs; no additional inference.")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    subs = p.add_subparsers(dest="command", required=True)
    a = subs.add_parser("export")
    a.add_argument("--corpus", required=True, type=Path)
    a.add_argument("--out", required=True, type=Path)
    a = subs.add_parser("capture")
    a.add_argument("--chat-template-file", type=Path)
    for k in ("bundle", "model", "engine-archive", "weights", "server-binary", "out"):
        a.add_argument("--" + k, required=True, type=Path)
    for k in ("bundle-sha256", "enrollment-sha256"):
        a.add_argument("--" + k, required=True)
    a = subs.add_parser("grade")
    for k in ("corpus", "capture", "judge-connection", "out"):
        a.add_argument("--" + k, required=True, type=Path)
    for k in ("image", "enrollment-sha256"):
        a.add_argument("--" + k, required=True)
    a = p.parse_args()
    os.umask(0o077)
    if a.command == "export":
        corpus = Corpus(a.corpus, run.MARK)
        data = bundle(corpus)
        with outside(a.out, corpus).open("xb") as f:
            f.write(canonical(data) + b"\n")
        print("Private visible-only dev bundle sha256:", sha(canonical(data)))
    elif a.command == "capture":
        capture(a)
    else:
        grade(a)


if __name__ == "__main__":
    main()
