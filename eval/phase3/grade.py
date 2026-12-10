"""Grade the pilot's answers: build each in its cell's mode, run every test, count tokens.

Usage:
    python eval/phase3/grade.py ANSWERS_DIR [--json OUT.json]

ANSWERS_DIR holds MODEL-SPEC-TASK/tryN/ folders, as collect.py writes them, each with main.th and any
module files. Each answer is built with this branch's compiler, with `--v1` in v1 cells, and run on
every test with a 10-second limit. Its standard output must match the expected output, ignoring
trailing whitespace as bench/run.py does. Answers that name `read` or `write` outside strings and
comments are not run: the tasks need neither. This lexical filter is a benchmark convention, not
a sandbox. Only run trusted fixtures here, or use a separately isolated grading environment.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TASKS = Path(__file__).resolve().parent / "tasks"
THORN = ROOT / "target" / "release" / "thorn"
sys.path.insert(0, str(ROOT / "bench" / "tokens"))

STRING = re.compile(r'"(?:[^"\\]|\\.)*"')
COMMENT = re.compile(r"#[^\n]*")
FILE_IO = re.compile(r"\b(read|write)\b")


def same(got: str, want: str) -> bool:
    def norm(s: str) -> str:
        return "\n".join(line.rstrip() for line in s.rstrip().split("\n"))
    return norm(got) == norm(want)


def first_difference(got: str, want: str) -> str:
    g, w = got.rstrip().split("\n"), want.rstrip().split("\n")
    for i in range(max(len(g), len(w))):
        a = g[i].rstrip() if i < len(g) else None
        b = w[i].rstrip() if i < len(w) else None
        if a != b:
            return f"line {i + 1}: got {a if a is not None else '(nothing)'!r}, want {b if b is not None else '(nothing)'!r}"
    return "outputs differ"


def grade(answer: Path, spec: str, task: str) -> dict:
    files = sorted(answer.glob("*.th"))
    source = "\n".join(f.read_text(encoding="utf-8") for f in files)
    row: dict = {"files": [f.name for f in files], "tests": [], "failure": None}
    tests = sorted((TASKS / task / "tests").glob("*.in"))
    if not (answer / "main.th").exists():
        row["failure"] = "no main.th"
    elif FILE_IO.search(COMMENT.sub("", STRING.sub('""', source))):
        row["failure"] = "names read or write: not run"
    if row["failure"]:
        row["tests"] = [False] * len(tests)
    else:
        with tempfile.TemporaryDirectory() as tmp:
            exe = Path(tmp) / "prog"
            flags = ["--v1"] if spec == "v1" else []
            try:
                b = subprocess.run(["nice", "-n", "10", str(THORN), "build", *flags, "main.th", "-o", str(exe)],
                                   cwd=answer, capture_output=True, timeout=600)
            except subprocess.TimeoutExpired:
                row["failure"] = "build: over 600 seconds"
            else:
                if b.returncode != 0:
                    row["failure"] = "compile: " + b.stderr.decode("utf-8", "replace").strip()
            if row["failure"]:
                row["tests"] = [False] * len(tests)
            for test in tests if not row["failure"] else []:
                want = test.with_suffix(".out").read_text(encoding="utf-8")
                try:
                    with test.open("rb") as stdin:
                        r = subprocess.run([str(exe)], stdin=stdin, capture_output=True, timeout=10)
                except subprocess.TimeoutExpired:
                    row["tests"].append(False)
                    row["failure"] = row["failure"] or f"test {test.stem}: over 10 seconds"
                    continue
                out = r.stdout.decode("utf-8", "replace")
                ok = r.returncode == 0 and same(out, want)
                row["tests"].append(ok)
                if ok or row["failure"]:
                    continue
                if r.returncode != 0:
                    row["failure"] = (f"test {test.stem}: exit {r.returncode}: "
                                      + r.stderr.decode("utf-8", "replace").strip())
                else:
                    row["failure"] = f"test {test.stem}: " + first_difference(out, want)
    row["passed"] = bool(row["tests"]) and all(row["tests"])
    from registry import count  # noqa: E402  (loads the seven pinned tokenizers)
    row["tokens"] = count(source)["mean"] if source.strip() else 0.0
    return row


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("answers", type=Path)
    ap.add_argument("--json", type=Path)
    args = ap.parse_args()
    rows = []
    for trial in sorted(p for p in args.answers.iterdir() if p.is_dir()):
        model, spec, task = re.fullmatch(r"(\w+)-(v[01])-(.+)", trial.name).groups()
        for attempt in sorted(trial.glob("try*")):
            row = {"trial": trial.name, "model": model, "spec": spec, "task": task,
                   "try": int(attempt.name[3:]), **grade(attempt, spec, task)}
            rows.append(row)
            status = "pass" if row["passed"] else "FAIL"
            print(f"{trial.name:28} try{row['try']} {status} {row['tokens']:8.2f}  {(row['failure'] or '')[:160]}")
    if args.json:
        args.json.write_text(json.dumps(rows, indent=1) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
