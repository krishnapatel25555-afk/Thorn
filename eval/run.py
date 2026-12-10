"""Audit, quote and conduct the preregistered Thorn study; no network without explicit run."""

from __future__ import annotations
import argparse
import collections
import datetime
import decimal
import json
import os
import re
import subprocess
from pathlib import Path
from adapters import Model, LOCAL_KINDS
from experiment import (
    Corpus,
    PROTOCOL,
    canonical,
    exercise,
    nonneg,
    schedule,
    sha,
    InfraError,
)
from judge import RemoteJudge, IMAGE

ROOT = Path(__file__).resolve().parents[1]
MARK = "aec7649908d902e3725a106f0fb22806cd8220c55343adaffc9e79fafcc3ead9"
BASE = "5e314468b35cb3e51d96510554c45de4dddf127f"
D = decimal.Decimal

# This primary protocol deliberately does not accept arbitrary paid pricing profiles.
# GPT-5.4, global Standard, in-memory cache: no premium cache writes; max_input <272k.
# Confirm against the official model page before each real enrollment. Newer cache-write
# products require separate validated native categories and are not supported here.
FRONTIER = {"gpt-5.4-2026-03-05": ("2.50", "0.25", "15.00")}


def validate(c):
    if set(c) - {
        "split",
        "language_revision",
        "judge_image",
        "pricing_as_of",
        "pricing_source",
        "params",
        "models",
        "dev_decision_sha256",
    }:
        raise ValueError("unexpected config fields; never put credentials in the study")
    p = c["params"]
    if set(p) != {"attempts", "repeats", "max_input", "max_output", "seed"}:
        raise ValueError("unexpected or missing protocol parameters")
    for k, lo, hi in (
        ("attempts", 1, 8),
        ("repeats", 2, 20),
        ("max_input", 100, 131072),
        ("max_output", 128, 32768),
    ):
        if not nonneg(p[k]) or not lo <= p[k] <= hi:
            raise ValueError("bad experimental bound: " + k)
    if type(p["seed"]) is not int or c["split"] not in ("dev", "confirmation"):
        raise ValueError("invalid split or order seed")
    if not re.fullmatch("[0-9a-f]{40}", c["language_revision"]):
        raise ValueError("full language git revision required")
    if c["split"] == "dev" and c["language_revision"] != BASE:
        raise ValueError("baseline dev must use the initially frozen language")
    if c["split"] == "confirmation" and not re.fullmatch(
        "[0-9a-f]{64}", c.get("dev_decision_sha256", "")
    ):
        raise ValueError("confirmation requires the digest of the frozen dev-only decision")
    models = c["models"]
    kinds = collections.Counter(x["kind"] for x in models)
    if kinds["responses"] != 1 or sum(kinds[x] for x in LOCAL_KINDS) != 2 or len(models) != 3:
        raise ValueError("primary design: one frontier and two independent local code models")
    if len({x["id"] for x in models}) != len(models) or len({x["model"] for x in models}) != len(
        models
    ):
        raise ValueError("distinct enrollment IDs required")
    if len({x["weight_manifest_sha256"] for x in models if x["kind"] in LOCAL_KINDS}) != 2:
        raise ValueError("two distinct sets of weights required")
    for x in models:
        if not re.fullmatch("[a-z0-9_-]{1,40}", x["id"]) or not x["model"]:
            raise ValueError("invalid model identifier")
        kind = x["kind"]
        s = x["sampling"]
        common = {"id", "model", "kind", "sampling", "usd_per_million", "count_endpoint_usd"}
        if set(x) != (
            common
            if kind == "responses"
            else common
            | {
                "base_url",
                "revision",
                "tokenizer_revision",
                "weight_manifest_sha256",
                "engine_sha256",
            }
            | ({"template_sha256"} if kind == "llamacpp" else set())
        ):
            raise ValueError(
                "unexpected or missing enrollment fields; keep API keys out of configs"
            )
        if (
            not isinstance(s, dict)
            or not s
            or set(s)
            - (
                {"temperature", "top_p", "reasoning"}
                if kind == "responses"
                else {"temperature", "top_p", "top_k"}
            )
        ):
            raise ValueError("pin supported sampling settings only")
        for k, v in s.items():
            if k == "reasoning":
                if (
                    not isinstance(v, dict)
                    or set(v) != {"effort"}
                    or v["effort"] not in ("none", "minimal", "low", "medium", "high", "xhigh")
                ):
                    raise ValueError("pin reasoning effort")
            elif k == "top_k":
                if type(v) is not int or v < 1:
                    raise ValueError("invalid top_k")
            elif type(v) not in (int, float) or not 0 <= v <= (1 if k == "top_p" else 2):
                raise ValueError("invalid sampler")
        if kind == "responses":
            effort = s.get("reasoning", {}).get("effort", "none")
            if effort == "minimal" or (effort != "none" and ({"temperature", "top_p"} & s.keys())):
                raise ValueError(
                    "GPT-5.4 sampling controls require reasoning effort none; minimal is unsupported"
                )
            if not re.search(r"-\d{4}-\d{2}-\d{2}$", x["model"]):
                raise ValueError("use a dated immutable API snapshot, not a floating alias")
        else:
            for k, width in (
                ("revision", 40),
                ("tokenizer_revision", 40),
                ("weight_manifest_sha256", 64),
                ("engine_sha256", 64),
            ):
                if not re.fullmatch("[a-f0-9]{" + str(width) + "}", x[k]):
                    raise ValueError("local immutable provenance missing: " + k)
            if kind == "llamacpp" and not re.fullmatch("[a-f0-9]{64}", x["template_sha256"]):
                raise ValueError("llama.cpp requires exact rendered chat-template provenance")
            Model(x, p)  # includes endpoint checks
        rates = x["usd_per_million"]
        if set(rates) != {"input", "cached_input", "output"}:
            raise ValueError("unexpected rate fields")
        for k in ("input", "cached_input", "output"):
            rate = D(str(rates[k]))
            if not rate.is_finite() or rate < 0 or (kind in LOCAL_KINDS and rate != 0):
                raise ValueError("invalid approved rates")
        if D(str(rates["cached_input"])) > D(str(rates["input"])):
            raise ValueError("uncached upper bound below cached price")
        if kind == "responses" and (D(str(rates["input"])) <= 0 or D(str(rates["output"])) <= 0):
            raise ValueError("verified paid rates required")
        if kind == "responses" and (
            x["model"] not in FRONTIER
            or tuple(D(str(rates[k])) for k in ("input", "cached_input", "output"))
            != tuple(map(D, FRONTIER[x["model"]]))
        ):
            raise ValueError("unknown or changed Standard price/cache policy; do not spend")
        if x.get("count_endpoint_usd") != 0:
            raise ValueError(
                "this quote supports only preverified zero-cost native count endpoints"
            )
    if not c.get("pricing_as_of") or not c.get("pricing_source"):
        raise ValueError("record date and primary pricing source")
    return p


def quote(c, corpus):
    p = validate(c)
    cells = schedule(corpus, c["split"], [m["id"] for m in c["models"]], p["repeats"], p["seed"])
    out = {}
    total = D(0)
    for x in c["models"]:
        n = sum(row[2] == x["id"] for row in cells)
        g = n * p["attempts"]
        r = x["usd_per_million"]
        maximum = (
            (D(str(r["input"])) * p["max_input"] + D(str(r["output"])) * p["max_output"])
            * g
            / D(10**6)
        )
        out[x["id"]] = {
            "cells": n,
            "generation_calls": [n, g],
            "native_count_calls_max": g
            + sum(z[1] == "th" and z[2] == x["id"] for z in cells) * p["attempts"],
            "uncached_usd_ceiling": str(maximum),
        }
        total += maximum
    return cells, {
        "split": c["split"],
        "task_count": len({v[0] for v in cells}),
        "models": out,
        "total_uncached_usd_ceiling": str(total),
        "excludes": "tax, electricity and independently provisioned hosts; no paid compute is authorized",
    }


def git(*argv):
    return subprocess.check_output(["git", "-C", str(ROOT), *argv])


def now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def cell_id(cell):
    return sha(canonical(cell))[:32]


def has_config(run, c):
    path = run / "study.json"
    b = canonical(c) + b"\n"
    if path.exists():
        if path.read_bytes() != b:
            raise ValueError("run directory belongs to different design")
    else:
        with path.open("xb") as f:
            f.write(b)
            f.flush()
            os.fsync(f.fileno())


def perform(args):
    c = json.loads(args.config.read_text("utf-8"))
    p = validate(c)
    corpus = Corpus(args.corpus, MARK)
    cells, q = quote(c, corpus)
    if args.command == "plan":
        print(json.dumps({**q, "config_sha256": sha(canonical(c))}, indent=2))
        return
    if args.config_sha256 != sha(canonical(c)):
        raise ValueError("configuration differs from independently frozen enrollment digest")
    if (
        args.approved_ceiling is None
        or not args.approved_ceiling.is_finite()
        or args.approved_ceiling < D(q["total_uncached_usd_ceiling"])
    ):
        raise ValueError(
            "explicit approved USD ceiling must cover the all-uncached envelope; quote first"
        )
    if c["split"] == "confirmation":
        if (
            args.dev_decision is None
            or sha(args.dev_decision.read_bytes()) != c["dev_decision_sha256"]
        ):
            raise ValueError("supply the matching locked dev-only decision before confirmation")
    if git("status", "--porcelain", "--", "eval").strip():
        raise ValueError("evaluation source has uncommitted changes")
    os.umask(0o077)
    rev = c["language_revision"]
    spec = git("show", rev + ":spec/thorn.md").decode("utf-8")
    if not IMAGE.fullmatch(c["judge_image"]):
        raise ValueError("pin sandbox image ID or digest, not a tag")
    out = args.out.resolve()
    if out.is_relative_to(ROOT.resolve()) or out.is_relative_to(corpus.root):
        raise ValueError("store private transcripts outside both repos")
    out.mkdir(parents=True, exist_ok=True, mode=0o700)
    local = {x["id"]: x for x in c["models"]}
    for m in local.values():
        if m["kind"] in LOCAL_KINDS:
            # Independently produced by the serving operator, not by the solving model.
            att = args.attestations / (m["id"] + ".json")
            doc = json.loads(att.read_text("utf-8"))
            for key in (
                "model",
                "revision",
                "tokenizer_revision",
                "weight_manifest_sha256",
                "engine_sha256",
                "sampling",
            ):
                if m[key] != doc.get(key):
                    raise ValueError("local service attestation differs: " + key)
            if m["kind"] == "llamacpp" and doc.get("template_sha256") != m["template_sha256"]:
                raise ValueError("template differs from enrollment")
            if (
                not doc.get("serving_command")
                or not doc.get("hardware")
                or not doc.get("template_sha256")
            ):
                raise ValueError("incomplete local server provenance")
            if (
                not re.fullmatch(r"[0-9a-f]{64}", doc["template_sha256"])
                or not nonneg(doc.get("max_model_len"))
                or doc["max_model_len"] < p["max_input"] + p["max_output"]
            ):
                raise ValueError(
                    "enroll a verified template and sufficient effective server context"
                )
            if (
                not nonneg(doc.get("server_max_output"))
                or doc["server_max_output"] < p["max_output"]
            ):
                raise ValueError("server-side output cap is below the common cap")
    judge = RemoteJudge(c["judge_image"], args.judge_connection)
    tools = judge.preflight(rev)
    import headroom

    controls = headroom.check(judge)
    if not (out / "headroom.json").exists():
        with (out / "headroom.json").open("x") as f:
            json.dump(
                {
                    "image": c["judge_image"],
                    "limits_seconds": headroom.LIMITS,
                    "records": controls,
                },
                f,
            )
    header = {
        "protocol": PROTOCOL,
        "config": c,
        "config_sha256": args.config_sha256,
        "corpus": MARK,
        "harness": git("rev-parse", "HEAD").decode().strip(),
        "language": rev,
        "spec_sha256": sha(spec.encode()),
        "expected_cells": cells,
        "judge": tools,
        "quote": q,
        "local_attestations": {
            k: sha((args.attestations / (k + ".json")).read_bytes())
            for k, v in local.items()
            if v["kind"] in LOCAL_KINDS
        },
    }
    has_config(out, header)
    (out / "cells").mkdir(exist_ok=True, mode=0o700)
    (out / "wire").mkdir(exist_ok=True, mode=0o700)
    from report import validated_cell

    ids = set()
    valid = {cell_id(cell): cell for cell in cells}
    existing = {f.stem for f in (out / "cells").glob("*.jsonl")}
    if existing != {f.stem for f in (out / "wire").glob("*.jsonl")} or existing - valid.keys():
        raise InfraError(
            "unpaired or foreign transcript; no automatic reattempt or double billing"
        )
    for idx in sorted(existing):
        old = valid[idx]
        try:
            validated_cell(old, local[old[2]], p, corpus, spec, out, ids, judge)
        except Exception as ex:
            raise InfraError(
                "unresolved/invalid cell " + idx + "; no automatic reattempt or double billing"
            ) from ex
    for cell in cells:
        key, lang, model, rep = cell
        idx = cell_id(cell)
        path = out / "cells" / (idx + ".jsonl")
        if idx in existing:
            continue
        with (
            path.open("x", encoding="utf-8", newline="\n") as f,
            (out / "wire" / (idx + ".jsonl")).open("x", encoding="utf-8", newline="\n") as wire,
        ):

            def log(event, row):
                obj = {"event": event, "utc": now(), **row}
                f.write(json.dumps(obj, ensure_ascii=False) + "\n")
                f.flush()
                os.fsync(f.fileno())

            task = corpus.public(key, lang)
            log("start", {"cell": list(cell), "category": task.category, "group": task.group})

            def audit(event, row):
                wire.write(
                    json.dumps({"event": event, "utc": now(), **row}, ensure_ascii=False) + "\n"
                )
                wire.flush()
                os.fsync(wire.fileno())

            try:
                exercise(
                    task=task,
                    lang=lang,
                    spec=spec,
                    adapter=Model(local[model], p, audit=audit),
                    judge=judge,
                    hidden=lambda: corpus.hidden(key),
                    attempts=p["attempts"],
                    log=log,
                )
            except Exception as exc:
                log("infrastructure", {"class": type(exc).__name__, "ambiguous_billing": True})
                raise
        validated_cell(cell, local[model], p, corpus, spec, out, ids)
        print("Completed", idx, flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    subs = p.add_subparsers(dest="command", required=True)
    a = subs.add_parser("audit")
    a.add_argument("--corpus", type=Path, required=True)
    for name in ("plan", "run"):
        a = subs.add_parser(name)
        a.add_argument("--corpus", type=Path, required=True)
        a.add_argument("--config", type=Path, required=True)
        if name == "run":
            a.add_argument("--approved-ceiling", type=D, required=True)
            a.add_argument("--config-sha256", required=True)
            a.add_argument("--out", type=Path, required=True)
            a.add_argument("--attestations", type=Path, required=True)
            a.add_argument("--judge-connection", type=Path, required=True)
            a.add_argument("--dev-decision", type=Path)
    args = p.parse_args()
    if args.command == "audit":
        c = Corpus(args.corpus, MARK)
        print(
            json.dumps(
                {
                    "verified": MARK,
                    "tasks": len(c.rows),
                    "splits": dict(collections.Counter(v["split"] for v in c.rows.values())),
                    "hidden": sum(len(v["hidden"]) for v in c.rows.values()),
                }
            )
        )
        return
    perform(args)


if __name__ == "__main__":
    main()
