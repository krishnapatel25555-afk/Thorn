"""Generate the Phase 1, source-only token comparison; --check verifies checked-in output."""
from __future__ import annotations

import argparse
import hashlib
import importlib.metadata
import json
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

import python_minifier

from registry import KEYS, TOKENIZERS, encoder

ROOT = Path(__file__).resolve().parents[2]
TARGET = ROOT / "bench" / "report"
TASKS = ROOT / "bench" / "tasks"
LANGUAGES = {"th": "Thorn", "pymin": "Python minified", "py": "Python", "js": "JavaScript",
             "rs": "Rust", "cpp": "C++", "jelly": "Jelly"}
MINIFIER = {"rename_globals": True, "rename_locals": True, "remove_literal_statements": True}
PIN = "2.11.3"


def source_text(text: str) -> str:
    # Exclude one optional file terminator uniformly. All other source, including
    # comments, punctuation, leading whitespace and internal blank lines, counts.
    return text.replace("\r\n", "\n").replace("\r", "\n").removesuffix("\n")


def compare_output(data: bytes) -> str:
    return "\n".join(line.rstrip() for line in data.decode("utf-8").replace("\r\n", "\n").rstrip().split("\n"))


def verified_minification(task: Path, source: str, temp: Path) -> tuple[str, int]:
    compact = python_minifier.minify(source, **MINIFIER)
    script = temp / (task.name + ".py")
    script.write_text(compact, encoding="utf-8", newline="\n")
    inputs = sorted((task / "tests").glob("*.in"))
    if not inputs:
        raise ValueError(f"no tests for {task.name}")
    for fixture in inputs:
        result = subprocess.run([sys.executable, str(script)], input=fixture.read_bytes(),
                                capture_output=True, timeout=180, check=True)
        if compare_output(result.stdout) != compare_output(fixture.with_suffix(".out").read_bytes()):
            raise ValueError(f"minifier changed output: {task.name}/{fixture.name}")
    return compact, len(inputs)


def collect() -> dict:
    version = importlib.metadata.version("python-minifier")
    if version != PIN:
        raise RuntimeError(f"install python-minifier=={PIN}; found {version}")
    encoders = {key: encoder(key) for key in KEYS}
    cases = {}
    checks = 0
    with tempfile.TemporaryDirectory() as tmp:
        for task in sorted(p for p in TASKS.iterdir() if p.is_dir()):
            sources = {lang: (task / f"sol.{lang}").read_text(encoding="utf-8")
                       for lang in LANGUAGES if lang != "pymin"}
            sources["pymin"], n = verified_minification(task, sources["py"], Path(tmp))
            checks += n
            cases[task.name] = {}
            for lang in LANGUAGES:
                text = source_text(sources[lang])
                data = text.encode("utf-8")
                cases[task.name][lang] = {"sha256": hashlib.sha256(data).hexdigest(),
                                         "utf8_bytes": len(data),
                                         "tokens": {k: enc(text) for k, enc in encoders.items()}}
    totals = {lang: {k: sum(row[lang]["tokens"][k] for row in cases.values()) for k in KEYS}
              for lang in LANGUAGES}
    return {"schema": 1, "tokenizers": {t.key: [t.source, t.revision] for t in TOKENIZERS},
            "minifier": {"version": version, "options": MINIFIER, "verified_fixtures": checks},
            "cases": cases, "totals": totals}


def avg(row: dict) -> float:
    return statistics.mean(row.values())


def markdown(data: dict) -> str:
    cases, totals = data["cases"], data["totals"]
    def row(values):
        return "| " + " | ".join(map(str, values)) + " |"
    def table(header, rows):
        return [row(header), row(["---"] * len(header)), *(row(r) for r in rows)]
    nprograms = len(cases)
    def savings(key):
        return 100 * (1 - sum(totals["th"].values()) / sum(totals[key].values()))
    rows = [
        "# Phase 1: what does a working solution cost in tokens?", "",
        f"{nprograms} tasks, the same frozen input/output specifications, and {len(KEYS)} pinned tokenizers. "
        "This measures *these implementations*, not how efficiently a model can learn or write the language.", "",
        f"Summed over all tasks and vocabularies, Thorn uses **{savings('py'):.1f}% fewer source tokens "
        f"than the supplied Python** and **{savings('pymin'):.1f}% fewer than automatically minified Python**. "
        f"Jelly uses {avg(totals['jelly']):,.0f} tokens per corpus on average, versus {avg(totals['th']):,.0f} for Thorn. "
        "Jelly's large-input completion is reported separately; short source does not imply fast execution.", "",
        "## Total tokens for all tasks (lower is better)", "",
        *table(["Source", *KEYS, "Mean"], ([label, *(f"{totals[k][t]:,}" for t in KEYS),
            f"{avg(totals[k]):,.1f}"] for k, label in LANGUAGES.items())), "",
        "## Per task: average tokens across the seven vocabularies", "",
        *table(["Task", *LANGUAGES.values()], ([task, *(f"{avg(row_[lang]['tokens']):.1f}" for lang in LANGUAGES)]
            for task, row_ in cases.items())), "",
        "## How to read this test", "",
        "- Count the entire UTF-8 solution, including comments and whitespace; normalize line endings and "
        "exclude one optional terminal newline for every language. No BOS/EOS or chat framing. Individual files "
        "are encoded separately, not concatenated. Vocabularies get equal weight; corpus savings are ratios of "
        "totals, not averages of percentages across tasks.", "",
        f"- Python-minifier {PIN} renames local and global bindings and removes literal statements. Its generated "
        f"standalone scripts passed all **{data['minifier']['verified_fixtures']} fixtures** in making this report. "
        "It is a length-oriented mechanical control, not hand token-golfed Python or a guarantee of the best token count. "
        "Other baselines are shown as submitted, including their boilerplate.", "",
        "- Tasks 01–12 are small algorithms, 13–21 are small applications, and 22 is a numeric workload with shared "
        "high-precision constants. Runtime libraries, model instructions/spec, retries, prompts, learning time and "
        "correct-generation rates are not counted. Some builtins were introduced while implementing these tasks; "
        "future comparisons should use held-out problems.", "",
        "- A byte-efficient golfing alphabet is not necessarily token efficient. The JSON retains UTF-8 byte "
        "length and exact counts for each tokenizer; UTF-8 bytes are not Jelly code-page bytes. Each listed source "
        "has a token row even if a particular large test timed out. Do not interpret the table as an all-cases pass.", "",
        "- [Raw counts, source hashes, pins and minifier options](tokens.json) · "
        "[Syntax probes](../../docs/research/syntax-probe.md) · [Task sources](../tasks).", "",
        "Reproduce with the bench requirements installed: `python bench/tokens/report.py --check`. "
        "Use `python bench/tokens/report.py` to regenerate both files. Tokenizer downloads require network on "
        "first use; cached Hugging Face tokenizers work with `HF_HUB_OFFLINE=1`.", "",
    ]
    return "\n".join(rows)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="do not write; fail if published data differs")
    args = parser.parse_args()
    data = collect()
    files = {"tokens.json": json.dumps(data, indent=2) + "\n", "tokens.md": markdown(data)}
    for name, content in files.items():
        path = TARGET / name
        if args.check:
            if not path.is_file() or path.read_text(encoding="utf-8") != content:
                raise SystemExit(f"out of date: {path.name}")
        else:
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_text(content, encoding="utf-8", newline="\n")
    print(f"{len(data['cases'])} tasks, {len(KEYS)} vocabularies; "
          f"{data['minifier']['verified_fixtures']} minified Python fixtures passed.")


if __name__ == "__main__":
    main()
