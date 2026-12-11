"""Render a bench/measure.py JSON result as a human-readable timing table."""
import argparse
import json
import statistics
import sys
from pathlib import Path

LABEL = {"th": "Thorn", "rs": "Rust", "cpp": "C++", "py": "Python", "js": "Node/JS"}


def render(data, raw_name):
    cases = data["tasks"]
    medians = {task: {k: statistics.median(xs) for k, xs in row["wall_ms"].items()}
               for task, row in cases.items()}
    rounds, n = data["rounds"], len(cases)
    for task, row in cases.items():
        if set(row["wall_ms"]) != set(LABEL) or any(len(xs) != rounds or min(xs) <= 0 for xs in row["wall_ms"].values()):
            raise ValueError(f"incomplete/nonpositive timing row: {task}")
    def table(header, rows):
        def line(cols):
            return "| " + " | ".join(map(str, cols)) + " |"
        return [line(header), line(["---"] * len(header)), *(line(r) for r in rows)]
    comparison = []
    for key in ("py", "js", "cpp", "rs"):
        ratios = [m[key] / m["th"] for m in medians.values()]
        comparison.append([LABEL[key], f"{statistics.geometric_mean(ratios):.2f}×",
                           f"{sum(x > 1 for x in ratios)}/{n}"])
    sample_count = rounds * n * len(LABEL)
    tools = data["tools"]
    rows = [
        "# Phase 1 runtime: matched native and scripting baselines", "",
        f"{n} tasks, identical frozen large input per task, {rounds} randomized measured rounds per implementation "
        f"after one warmup. All **{sample_count} measured executions** and their warmups matched expected output "
        "under the benchmark's whitespace rule. Compilation is excluded.", "",
        *table(["Against", "Relative speed of Thorn (geometric mean)", "Tasks with lower Thorn median"],
               comparison), "",
        "Each ratio is the baseline median divided by Thorn's median. Greater than 1 means Thorn took less time. "
        "The geometric mean gives each task equal weight; it does not describe a user's particular workload. "
        "Win counts compare medians, not statistical significance. Especially close results should be read as ties.", "",
        "## Wall clock by task (milliseconds)", "",
        *table(["Task", *LABEL.values(), "Thorn min–max"],
               ([name, *(f"{m[k]:.2f}" for k in LABEL),
                 f"{min(cases[name]['wall_ms']['th']):.2f}–{max(cases[name]['wall_ms']['th']):.2f}"]
                for name, m in medians.items())), "",
        "## Setup and interpretation", "",
        f"- Started {data['start_utc']}. {data['os']}; {data['cpu']}; {data['logical_cpus']} logical CPUs visible. "
        f"Median whole-machine busy before / after: "
        f"{statistics.median(data['idle_busy_pct_before']):.2f}% / {statistics.median(data['idle_busy_pct_after']):.2f}%. "
        "This is one VM, not a cross-platform speed claim.",
        f"- {tools['thorn']}; {tools['rustc']}; {tools['cpp']}; Node {tools['node']}; Python {tools['python']}. "
        f"Thorn C driver: `{tools['THORN_CC']}` (`-O2 -std=gnu11 -ffp-contract=off`); C++ (`-O2 -std=c++17`); "
        "Rust (`-C opt-level=3 --edition 2021`). Different toolchains and optimization levels are visible, not assumed equivalent.",
        f"- Start a fresh process on every sample, including Python and Node. Read the fixture outside the timer; "
        "time process startup, stdin transfer, execution and captured stdout, then check the result outside the timer. "
        f"Each round permutes all five implementations (seed {data['seed']}); raw run order is retained. "
        "This is **not** a steady-state JIT, compiler-speed, memory-use or pure compute benchmark.",
        "- The programs solve the same task, not necessarily with the same algorithm or library calls. "
        "The corpus and builtins were developed together. Jelly and minified Python are source-density controls "
        "and are not included in this five-way speed table. The Windows Jelly pass/timeout checks are separate.", "",
        f"[Raw millisecond measurements and order for every run]({raw_name}) · [Task specifications](../tasks) · [Token measurements](tokens.md)", "",
        "Reproduce on an idle machine from the checkout root:",
        "```sh", "cargo build --release", "python bench/prepare_large.py", f"python bench/measure.py --rounds {rounds} --seed {data['seed']} --output bench/.work/local-timings.json",
        "python bench/summarize_timings.py bench/.work/local-timings.json -o bench/.work/local-timings.md", "```", "",
    ]
    return "\n".join(rows)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("input", type=Path)
    ap.add_argument("-o", "--output", type=Path)
    args = ap.parse_args()
    text = render(json.loads(args.input.read_text(encoding="utf-8")), args.input.name)
    if args.output:
        args.output.write_text(text, encoding="utf-8", newline="\n")
    else:
        sys.stdout.buffer.write(text.encode("utf-8"))


if __name__ == "__main__":
    main()
