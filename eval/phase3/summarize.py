"""Summarize the pilot as markdown tables: correctness, Claude-native task tokens, source tokens.

Usage:
    python eval/phase3/summarize.py [RESULTS_DIR]

Reads grades-RUN.json (grade.py), usage-RUN.json (collect.py) and calibration.json from RESULTS_DIR
(default eval/phase3/results). Run b is the main run; run a is the preliminary one, whose subagents
also saw the repository's agent instructions, so only its correctness is summarized.

Task tokens count what a trial added to the conversation, once: the prompt as the model saw it, the
repair message, and every output token, thinking included. The subagent's fixed context and the
re-sending of the conversation on each call are left out; they depend on the harness, not on Thorn.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
CELLS = [(m, s) for m in ("haiku", "sonnet") for s in ("v0", "v1")]
TASKS = sorted(p.name for p in (HERE / "tasks").iterdir() if p.is_dir())

# Heuristics for the v1 features an answer uses; checked by hand for the report.
FEATURES = {
    "results": re.compile(r":[^\n=]*\w!\w|\b(Ok|Err)\("),
    "?": re.compile(r"[\w)\]]\?[ \t]*($|[),\]])", re.M),
    "??": re.compile(r"\?\?"),
    "&": re.compile(r"[(,]\s*&\w"),
    "fixed width": re.compile(r"\b(u8|u16|u32|u64|i8|i16|i32|f32)\b"),
    "wrapping": re.compile(r"[+\-*]%|<<%"),
    "modules": re.compile(r"^use \w", re.M),
    "function types": re.compile(r":\s*(\w+|\([^)\n]*\))->"),
}


def load(d: Path, name: str):
    return json.loads((d / name).read_text(encoding="utf-8"))


def by_trial(grades: list[dict]) -> tuple[dict, dict]:
    first, last = {}, {}
    for g in grades:
        if g["try"] == 1:
            first[g["trial"]] = g
        if g["trial"] not in last or g["try"] > last[g["trial"]]["try"]:
            last[g["trial"]] = g
    return first, last


def cell(trials: dict, model: str, spec: str) -> list[dict]:
    return [g for t, g in sorted(trials.items()) if g["model"] == model and g["spec"] == spec]


def correctness(d: Path) -> None:
    print("| Model | Spec | Run B first / final (of 7) | Run A first / final (of 7) |")
    print("|---|---|---:|---:|")
    runs = {run: by_trial(load(d, f"grades-{run}.json")) for run in ("b", "a")}
    for model, spec in CELLS:
        cols = []
        for run in ("b", "a"):
            first, last = runs[run]
            f = sum(g["passed"] for g in cell(first, model, spec))
            n = sum(g["passed"] for g in cell(last, model, spec))
            cols.append(f"{f} / {n}")
        print(f"| {model.title()} 5.5 | {spec} | {cols[0]} | {cols[1]} |")


def tokens(d: Path) -> None:
    cal = load(d, "calibration.json")["after_first_read"]
    usage = {u["trial"]: u for u in load(d, "usage-b.json")}
    first, last = by_trial(load(d, "grades-b.json"))
    print("| Model | Spec | Prompt as read | Repair input | Output (thinking) | Task tokens | Per correct | Final source |")
    print("|---|---|---:|---:|---:|---:|---:|---:|")
    for model, spec in CELLS:
        prompt = repair = out = thinking = 0
        for g in cell(last, model, spec):
            tries = usage[g["trial"]]["tries"]
            prompt += tries[0]["read"] - tries[0]["read_call_out"] - cal[model]
            repair += sum(t.get("repair_in", 0) for t in tries[1:])
            out += sum(t["out"] for t in tries)
            thinking += sum(t["thinking"] for t in tries)
        correct = [g for g in cell(last, model, spec) if g["passed"]]
        total = prompt + repair + out
        per = f"{total / len(correct):,.0f}" if correct else "undefined"
        source = sum(g["tokens"] for g in correct)
        print(f"| {model.title()} 5.5 | {spec} | {prompt:,} | {repair:,} | {out:,} ({thinking:,}) | "
              f"{total:,} | {per} | {source:,.1f} ({len(correct)}) |")
    print()
    print("Paired source tokens, tasks both specs solved (pinned-tokenizer mean):")
    print()
    print("| Model | Tasks | v0 | v1 | v1 vs v0 |")
    print("|---|---:|---:|---:|---:|")
    for model in ("haiku", "sonnet"):
        both = [t for t in TASKS if last[f"{model}-v0-{t}"]["passed"] and last[f"{model}-v1-{t}"]["passed"]]
        v0 = sum(last[f"{model}-v0-{t}"]["tokens"] for t in both)
        v1 = sum(last[f"{model}-v1-{t}"]["tokens"] for t in both)
        change = f"{100 * (v1 / v0 - 1):+.1f}%" if v0 else "undefined"
        print(f"| {model.title()} 5.5 | {len(both)} | {v0:,.1f} | {v1:,.1f} | {change} |")


def per_task(d: Path) -> None:
    _, last = by_trial(load(d, "grades-b.json"))
    print("| Task | " + " | ".join(f"{m.title()} {s}" for m, s in CELLS) + " |")
    print("|---|" + "---:|" * len(CELLS))
    for t in TASKS:
        cells = []
        for m, s in CELLS:
            g = last[f"{m}-{s}-{t}"]
            mark = "" if g["passed"] else " (fail)"
            cells.append(f"{g['tokens']:.1f}{mark}" + (f" [try {g['try']}]" if g["try"] > 1 else ""))
        print(f"| {t} | " + " | ".join(cells) + " |")


def features(d: Path) -> None:
    _, last = by_trial(load(d, "grades-b.json"))
    answers = HERE / "answers" / "b"
    print("| Task | Haiku v1 | Sonnet v1 |")
    print("|---|---|---|")
    for t in TASKS:
        cols = []
        for m in ("haiku", "sonnet"):
            g = last[f"{m}-v1-{t}"]
            src = "\n".join(f.read_text(encoding="utf-8")
                            for f in sorted((answers / g["trial"] / f"try{g['try']}").glob("*.th")))
            used = [name for name, rx in FEATURES.items() if rx.search(src)]
            cols.append(", ".join(used) or "none")
        print(f"| {t} | {cols[0]} | {cols[1]} |")


def failures(d: Path) -> None:
    print("| Run | Trial | Try | First line of the compiler's message |")
    print("|---|---|---:|---|")
    for run in ("b", "a"):
        for g in load(d, f"grades-{run}.json"):
            if not g["passed"]:
                line = g["failure"].split("\n")[0].removeprefix("compile: ").replace("|", "\\|")
                # a double-backtick code span may contain the message's own backticks
                print(f"| {run.upper()} | {g['trial']} | {g['try']} | `` {line} `` |")


def main() -> None:
    d = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE / "results"
    for title, fn in (("Correctness", correctness), ("Run B tokens", tokens), ("Run B final source tokens per task", per_task),
                      ("v1 features in Run B's final v1 answers", features), ("Failures", failures)):
        print(f"### {title}\n")
        fn(d)
        print()


if __name__ == "__main__":
    main()
