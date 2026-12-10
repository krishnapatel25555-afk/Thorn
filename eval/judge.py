"""One fresh, offline OCI container per source/fixture. Do not run on a personal computer."""

import base64
import http.client
import ssl
from pathlib import Path
from urllib.parse import urlsplit
import json
import os
import re
import selectors
import signal
import subprocess
import sys
import tempfile
import time
import uuid
from experiment import InfraError, code_status, LANGS

IMAGE = re.compile(r"(?:[a-z0-9./:_-]+@)?sha256:[a-f0-9]{64}\Z")
MAX = 1024 * 1024
JOB_MAX = 512 * 1024


def encode_job(payload):
    # Both field bounds and actual wire bytes matter (e.g. escaped control characters).
    try:
        data = json.dumps(
            payload, ensure_ascii=False, allow_nan=False, separators=(",", ":")
        ).encode("utf-8")
    except (ValueError, TypeError, UnicodeError) as exc:
        raise InfraError("non-encodable judge transport payload") from exc
    if len(data) > JOB_MAX:
        raise InfraError(
            "encoded judge request exceeds the full wire limit; no fixture dispatched"
        )
    return data


def normalize(data):
    """Unlike Phase 1, empty records and literal trailing spaces may be the answer."""
    return data.decode("utf-8", errors="strict").replace("\r\n", "\n")


def outputs_match(actual, expected):
    # Accept an omitted terminator only after a nonempty last row. Never erase a blank row.
    return actual == expected or (
        len(expected) > 1
        and expected[-1] == "\n"
        and expected[-2] != "\n"
        and actual == expected[:-1]
    )


def args(image, name):
    return [
        "docker",
        "run",
        "--pull=never",
        "--rm",
        "--name",
        name,
        "--network=none",
        "--read-only",
        "--cap-drop=ALL",
        "--cap-add=SETUID",
        "--cap-add=SETGID",
        "--cap-add=KILL",
        "--security-opt=no-new-privileges",
        "--pids-limit=48",
        "--cpus=1",
        "--memory=1g",
        "--memory-swap=1g",
        "--user=0:0",
        "--ulimit=nofile=64:64",
        "--ulimit=core=0",
        "--tmpfs=/work:rw,exec,nosuid,nodev,size=96m,uid=0,gid=0,mode=1777",
        "--tmpfs=/tmp:rw,noexec,nosuid,nodev,size=16m,uid=0,gid=0,mode=1777",
        "--env=HOME=/work",
        "--env=THORN_CACHE=/work/cache",
        "--env=THORN_CC=gcc",
        "-w",
        "/work",
        "-i",
        image,
    ]


_EMPTY_DOCKER_HOME = None


def docker_env():
    global _EMPTY_DOCKER_HOME
    if _EMPTY_DOCKER_HOME is None:
        _EMPTY_DOCKER_HOME = tempfile.TemporaryDirectory(prefix="thorn-empty-docker-")
    root = _EMPTY_DOCKER_HOME.name
    # Never pass coordinator/provider credentials, arbitrary docker configuration, plugins,
    # proxies, credential helpers or the user's HOME to any judge child process.
    return {
        "PATH": "/usr/bin:/bin:/usr/local/bin",
        "HOME": root,
        "LANG": "C.UTF-8",
        "DOCKER_CONFIG": str(Path(root) / "docker"),
        "DOCKER_HOST": "unix:///var/run/docker.sock",
    }


def bounded(argv, data):
    with tempfile.TemporaryFile() as feed:
        feed.write(data)
        feed.seek(0)
        proc = subprocess.Popen(
            argv,
            stdin=feed,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
            env=docker_env(),
        )
        bufs = [bytearray(), bytearray()]
        try:
            with selectors.DefaultSelector() as sel:
                for i, pipe in enumerate([proc.stdout, proc.stderr]):
                    sel.register(pipe, selectors.EVENT_READ, i)
                end = time.monotonic() + 45
                while sel.get_map():
                    if time.monotonic() > end:
                        raise InfraError("judge transport timeout")
                    for key, _ in sel.select(0.25):
                        part = os.read(key.fileobj.fileno(), 16384)
                        if not part:
                            sel.unregister(key.fileobj)
                            continue
                        buf = bufs[key.data]
                        buf.extend(part)
                        if len(buf) > MAX:
                            raise InfraError("judge transport output exceeded cap")
            try:
                rc = proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                raise InfraError("judge transport failed to terminate") from None
            return rc, bytes(bufs[0]), bytes(bufs[1])
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait(timeout=3)
            proc.stdout.close()
            proc.stderr.close()


class Judge:
    def __init__(self, image):
        if not IMAGE.fullmatch(image):
            raise ValueError("sandbox needs immutable digest")
        if sys.platform != "linux" or os.environ.get("THORN_DISPOSABLE_JUDGE") != "1":
            raise InfraError(
                "requires a dedicated disposable Linux judge; host fallback is forbidden"
            )
        if os.environ.get("DOCKER_HOST") or os.environ.get("DOCKER_CONTEXT"):
            raise InfraError("do not use a remote Docker endpoint")
        ctx = subprocess.run(
            ["docker", "context", "inspect", "--format", "{{.Endpoints.docker.Host}}"],
            capture_output=True,
            env=docker_env(),
            text=True,
            timeout=10,
            check=True,
        ).stdout.strip()
        if not ctx.startswith("unix://"):
            raise InfraError("judge requires local Unix socket on disposable host")
        self.image = image

    def job(self, payload):
        data = encode_job(payload)
        name = "thorn-eval-" + uuid.uuid4().hex
        try:
            rc, out, _ = bounded(args(self.image, name), data)
            if rc:
                raise InfraError(f"sandbox infrastructure exited {rc}; do not score this cell")
            try:
                d = json.loads(out)
            except (UnicodeError, ValueError):
                raise InfraError("malformed sandbox status") from None
            if not isinstance(d, dict):
                raise InfraError("invalid sandbox status")
            return d
        finally:
            # A terminated Docker client need not terminate its container. Only this UUID is owned.
            subprocess.run(
                ["docker", "rm", "-f", name],
                env=docker_env(),
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=10,
            )

    def preflight(self, compiler):
        info = self.job({"probe": True})
        if info.get("language_revision") != compiler:
            raise InfraError("image language revision does not match study")
        smoke = {
            "th": "print(4+5)\n",
            "py": "print(4+5)\n",
            "js": "console.log(4+5)\n",
            "rs": 'fn main(){println!("{}",4+5)}\n',
            "cpp": "#include <iostream>\nint main(){std::cout<<4+5<<'\\n';}\n",
        }
        for lang in LANGS:
            if self.check(lang, smoke[lang], "", "9\n")[0] != "pass":
                raise InfraError("sandbox entry-point smoke failed for " + lang)
        return info

    def check(self, language, source, inp, want):
        if language not in LANGS or len(source.encode()) > 131072 or len(inp.encode()) > 131072:
            raise InfraError("unsupported runtime payload")
        d = self.job({"language": language, "source": source, "stdin": inp})
        status = d.get("status")
        detail = d.get("detail", "")[:1600]
        if status == "compile":
            return code_status(detail), "Compiler: " + detail
        if status in ("runtime", "timeout", "output_limit"):
            return status, detail
        if status != "ok":
            raise InfraError("unrecognized sandbox status")
        try:
            raw = base64.b64decode(d["out"], validate=True)
        except (KeyError, TypeError, ValueError):
            raise InfraError("invalid sandbox output framing") from None
        try:
            actual = normalize(raw)
        except UnicodeError:
            return "wrong_output", "Output is not UTF-8."
        expected = normalize(want.encode())
        if not outputs_match(actual, expected):
            return "wrong_output", f"Expected stdout {expected[:500]!r}; got {actual[:500]!r}."
        return "pass", ""


class RemoteJudge(Judge):
    """Production coordinator. A separate, operator-attested disposable VM hosts the judge.
    Mutual TLS authenticates both ends. No SSH shell, Docker socket, mounts, credentials,
    input filenames or expected outputs are exposed to the worker or model program."""

    def __init__(self, image, profile):
        if not IMAGE.fullmatch(image):
            raise ValueError("sandbox needs immutable digest")
        doc = json.loads(Path(profile).read_bytes())
        if (
            set(doc) != {"url", "ca_file", "client_cert", "client_key", "dedicated_disposable_vm"}
            or doc["dedicated_disposable_vm"] is not True
        ):
            raise ValueError("explicit dedicated disposable VM profile required")
        u = urlsplit(doc["url"])
        if (
            u.scheme != "https"
            or u.path != "/v1/job"
            or not u.hostname
            or u.username
            or u.password
            or u.query
            or u.fragment
        ):
            raise ValueError("judge requires direct pinned HTTPS /v1/job")
        self.host, self.port, self.image = u.hostname, u.port or 443, image
        self.ctx = ssl.create_default_context(cafile=doc["ca_file"])
        self.ctx.minimum_version = ssl.TLSVersion.TLSv1_2
        self.ctx.load_cert_chain(doc["client_cert"], doc["client_key"])

    def job(self, payload):
        raw = (
            b'{"image":'
            + json.dumps(self.image).encode()
            + b',"job":'
            + encode_job(payload)
            + b"}"
        )
        if len(raw) > MAX:
            raise InfraError("remote judge request exceeds limit")
        conn = http.client.HTTPSConnection(self.host, self.port, context=self.ctx, timeout=55)
        try:
            conn.request("POST", "/v1/job", body=raw, headers={"Content-Type": "application/json"})
            res = conn.getresponse()
            if res.status != 200:
                raise InfraError("unavailable remote judge; status " + str(res.status))
            out = res.read(MAX + 1)
            if len(out) > MAX:
                raise InfraError("oversize remote judge reply")
            doc = json.loads(out)
            if not isinstance(doc, dict):
                raise InfraError("malformed remote judge response")
            return doc
        finally:
            conn.close()
