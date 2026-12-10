"""A non-scored, five-language, first-attempt development-only operational pilot. No confirmation option."""

import argparse
import decimal
import json
import os
from pathlib import Path
from adapters import Model
from experiment import Corpus, LANGS, canonical, exercise, sha
from judge import RemoteJudge
import run
import headroom

P = {"max_input": 8192, "max_output": 2048}
FRONT = {
    "id": "pilot-frontier",
    "kind": "responses",
    "model": "gpt-5.4-2026-03-05",
    "sampling": {"reasoning": {"effort": "low"}},
    "usd_per_million": {"input": "2.50", "cached_input": "0.25", "output": "15.00"},
}
CAP = decimal.Decimal("0.256")


def plan(corpus):
    key = min(
        (k for k, v in corpus.rows.items() if v["split"] == "dev"),
        key=lambda v: sha(("operational-pilot-v1/" + v).encode()),
    )
    return {
        "scope": "dev-only operational pilot, excluded from all primary measurements",
        "corpus": run.MARK,
        "language": run.BASE,
        "task": key,
        "model": FRONT,
        "params": P,
        "attempts": 1,
        "languages": list(LANGS),
        "generation_calls_max": 5,
        "free_native_count_calls_max": 6,
        "generation_usd_max_pretax": str(CAP),
    }


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("command", choices=["plan", "run"])
    p.add_argument("--corpus", type=Path, required=True)
    p.add_argument("--approved-ceiling", type=decimal.Decimal)
    p.add_argument("--out", type=Path)
    p.add_argument("--judge-image")
    p.add_argument("--judge-connection", type=Path)
    a = p.parse_args()
    corpus = Corpus(a.corpus, run.MARK)
    design = plan(corpus)
    design["design_sha256"] = sha(canonical(design))
    if a.command == "plan":
        print(json.dumps(design, indent=2))
        return
    if (
        a.approved_ceiling is None
        or not a.approved_ceiling.is_finite()
        or a.approved_ceiling < CAP
        or not (a.out and a.judge_connection and a.judge_image)
    ):
        p.error(
            "explicit complete pilot authorization, separate judge and new private output directory required"
        )
    if run.git("status", "--porcelain", "--", "eval").strip():
        p.error("use a clean reviewed evaluator revision")
    out = a.out.resolve()
    if out.exists() or out.is_relative_to(run.ROOT.resolve()) or out.is_relative_to(corpus.root):
        p.error(
            "new private pilot directory outside both repositories required; no automatic resume"
        )
    os.umask(0o077)
    out.mkdir(parents=True, mode=0o700)
    judge = RemoteJudge(a.judge_image, a.judge_connection)
    proof = judge.preflight(run.BASE)
    timings = headroom.check(judge)
    (out / "pilot.json").write_bytes(
        canonical(
            {
                **design,
                "harness": run.git("rev-parse", "HEAD").decode().strip(),
                "judge_image": a.judge_image,
                "judge": proof,
                "public_headroom": timings,
            }
        )
        + b"\n"
    )
    spec = run.git("show", run.BASE + ":spec/thorn.md").decode("utf-8")
    for lang in LANGS:
        task = corpus.public(design["task"], lang)
        with (
            (out / (lang + "-events.jsonl")).open("xb") as f,
            (out / (lang + "-native.jsonl")).open("xb") as g,
        ):

            def record(file, typ, data):
                file.write(canonical({"event": typ, "utc": run.now(), **data}) + b"\n")
                file.flush()
                os.fsync(file.fileno())

            exercise(
                task=task,
                lang=lang,
                spec=spec,
                attempts=1,
                adapter=Model(FRONT, P, audit=lambda k, d: record(g, k, d)),
                judge=judge,
                hidden=lambda: corpus.hidden(design["task"]),
                log=lambda k, d: record(f, k, d),
            )
    print("Operational development pilot finished; not a primary estimate.")


if __name__ == "__main__":
    main()
