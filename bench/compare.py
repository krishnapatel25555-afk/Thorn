"""Compare Thorn builds of the same programs: another compiler against this one, v0 against v1,
and ways of counting references.

    python bench/compare.py [--baseline OTHER/target/release/thorn [--baseline-v1]]
                            [--no-baseline-for PAIR ...] [--rounds 11] [-p PROGRAM ...] [--output OUT.json]
    python bench/compare.py --rc-variants [--rounds 11] [-p TASK ...] [--output OUT.json]

Programs:
- every task's sol.th on its large input: tests/3.in when present, else the same input generated
  in memory the way bench/gen_inputs.py makes it;
- every pair in bench/features/: NAME.v0.th and NAME.v1.th do the same work, written the v0 way
  and the v1 way, to measure what the v1 features cost at run time. NAME.in, when present, is
  their input, and NAME.out their expected output (NAME.py computes it in Python).

Builds: `base` is the v0 program compiled by --baseline (for example main's compiler), `v0` the
v0 program compiled by this checkout's target/release/thorn, and `v1` the same compiler with --v1
(a task's own sol.th, a pair's NAME.v1.th). With --baseline-v1, `base1` is the v1 program compiled
by the baseline with --v1, to compare two versions of v1. --no-baseline-for skips the baseline for
a pair it would take too long on.

With --rc-variants, each task's v0 program is compiled from this checkout's C (`thorn emit-c`) four
ways, with the C compiler and flags `thorn build` uses: `plain` as generated; `plain2`, the same
again, as a control for the noise between two identical programs; and `atomic` and `lean`, which
docs/decisions/data/rc-variants.pl rewrites to make every reference-count update atomic, or to use
Lean 4's thread-local fast path.

Every build of a program must print the same output, and it must match the expected output when
there is one. Like bench/measure.py, this times whole processes after a warmup, in a fresh random
order each round, and refuses to start on a busy machine. On a shared machine, pin it to one idle
core: `nice -n 10 taskset -c 5 python bench/compare.py ...`.
"""
from __future__ import annotations

import argparse
import datetime
import json
import math
import os
import platform
import random
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import gen_inputs
import measure
import run

FEATURES = run.ROOT / "bench" / "features"
RC_VARIANTS = run.ROOT / "docs" / "decisions" / "data" / "rc-variants.pl"
# build name -> how its C is made (rc mode)
RC_BUILDS = (("plain", "plain"), ("plain2", "plain"), ("atomic", "atomic"), ("lean", "lean"))


def checked(cmd: list[str], cwd: Path | None = None, env: dict | None = None) -> str:
    proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, errors="replace", env=env)
    if proc.returncode != 0:
        raise SystemExit(f"{' '.join(cmd)} failed:\n{proc.stderr[-2000:]}")
    return proc.stdout


def build(thorn: str, src: Path, v1: bool, variant: str | None, work: Path, name: str) -> Path:
    """`thorn build`, or with a variant, thorn's C rewritten and compiled the way `thorn build` does."""
    out = work / f"{name}{run.EXE}"
    mode = ["--v1"] if v1 else []
    if variant is None:
        # a fresh cache per build, so the C compiler really runs for each compiler under test
        env = {**os.environ, "THORN_CACHE": str(work / f"{name}-cache")}
        checked([thorn, "build", *mode, src.name, "-o", str(out)], cwd=src.parent, env=env)
    else:
        c = work / f"{name}.c"
        checked([thorn, "emit-c", *mode, src.name, "-o", str(c)], cwd=src.parent)
        if variant != "plain":
            c.write_text(checked(["perl", str(RC_VARIANTS), variant, str(c)]), encoding="utf-8", newline="\n")
        # the command thorn's driver runs (compiler/src/driver.rs)
        checked([*cc_argv(), "-O2", "-std=gnu11", "-w", "-ffp-contract=off", "-o", str(out), str(c), *([] if os.name == "nt" else ["-lm"])])
    if not out.is_file():
        raise SystemExit(f"building {src} made no executable")
    return out


def execute(exe: Path, stdin: bytes) -> tuple[float, bytes]:
    start = time.perf_counter()
    proc = subprocess.run([str(exe)], input=stdin, capture_output=True, timeout=600)
    elapsed = time.perf_counter() - start
    if proc.returncode != 0:
        raise SystemExit(f"{exe.name} exited with {proc.returncode}: {proc.stderr.decode(errors='replace')[-500:]}")
    return elapsed * 1000, proc.stdout


def checked_sample(exe: Path, stdin: bytes, expected: bytes, label: str) -> float:
    elapsed, output = execute(exe, stdin)
    if output != expected:
        raise SystemExit(f"{label}: output changed after warmup")
    return elapsed


def programs(baseline: str | None, baseline_v1: bool, selected: list[str] | None, no_baseline: set[str],
             rc: bool):
    """(name, input bytes, expected output or None, {build: (thorn, source, v1, C variant or None)})"""
    thorn = run.thorn_bin()
    out = []
    for task in run.tasks(None):
        fixture = task / "tests" / "3.in"
        if fixture.is_file():
            stdin = fixture.read_bytes()
        else:
            gen = gen_inputs.GENERATORS["g" + task.name[:2]]
            stdin = gen(random.Random(f"{task.name}/large"), "large").encode()
        want = fixture.with_suffix(".out")
        sol = task / "sol.th"
        if rc:
            builds = {b: (thorn, sol, False, variant) for b, variant in RC_BUILDS}
        else:
            builds = {"v0": (thorn, sol, False, None), "v1": (thorn, sol, True, None)}
            if baseline and task.name not in no_baseline:
                builds = {"base": (baseline, sol, False, None),
                          **({"base1": (baseline, sol, True, None)} if baseline_v1 else {}), **builds}
        out.append((task.name, stdin, want.read_text(encoding="utf-8") if want.is_file() else None, builds))
    for v0 in [] if rc else sorted(FEATURES.glob("*.v0.th")):
        pair = v0.name.removesuffix(".v0.th")
        v1 = v0.with_name(pair + ".v1.th")
        builds = {"v0": (thorn, v0, False, None), "v1": (thorn, v1, True, None)}
        if baseline and pair not in no_baseline:
            builds = {"base": (baseline, v0, False, None),
                      **({"base1": (baseline, v1, True, None)} if baseline_v1 else {}), **builds}
        stdin, want = v0.with_name(pair + ".in"), v0.with_name(pair + ".out")
        out.append(("feature/" + pair, stdin.read_bytes() if stdin.is_file() else b"",
                    want.read_text(encoding="utf-8") if want.is_file() else None, builds))
    if selected:
        out = [p for p in out if any(p[0].startswith(s) or p[0] == "feature/" + s for s in selected)]
    return out


def commit(path: Path) -> str | None:
    """The git commit a compiler was built from, with -dirty for uncommitted changes."""
    r = subprocess.run(["git", "-C", str(path), "describe", "--always", "--dirty", "--abbrev=12"],
                       capture_output=True, text=True)
    return r.stdout.strip() if r.returncode == 0 else None


def cc_argv() -> list[str]:
    """The C compiler thorn build picks: THORN_CC, else the first of clang, gcc and cc."""
    for cc in (os.environ.get("THORN_CC"), "clang", "gcc", "cc"):
        if cc and shutil.which(cc.split()[0]):
            return cc.split()
    raise SystemExit("no C compiler found: install clang or gcc, or set THORN_CC")


def c_compiler() -> str | None:
    try:
        return measure.command_version(cc_argv())
    except SystemExit:
        return None


def geomean(xs: list[float]) -> float:
    return math.exp(sum(map(math.log, xs)) / len(xs))


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--baseline", help="another thorn binary to compile the v0 programs with")
    ap.add_argument("--baseline-v1", action="store_true", help="also compile the v1 programs with the baseline")
    ap.add_argument("--rounds", type=int, default=11)
    ap.add_argument("--seed", type=int, default=34501)
    ap.add_argument("--max-idle-busy", type=float, default=20,
                    help="maximum allowed median idle-probe busy percent; zero disables the guard")
    ap.add_argument("--no-baseline-for", action="append", default=[], metavar="PAIR",
                    help="a feature pair (or task) not to compile with the baseline (repeatable)")
    ap.add_argument("--rc-variants", action="store_true",
                    help="time each task's reference counting plain, plain again, atomic and Lean-style")
    ap.add_argument("--output", type=Path)
    ap.add_argument("-p", "--program", action="append", help="task prefix or feature name (repeatable)")
    args = ap.parse_args()
    if args.rounds < 3:
        ap.error("use at least three measured rounds")
    if args.baseline_v1 and not args.baseline:
        ap.error("--baseline-v1 needs --baseline")
    if args.rc_variants and args.baseline:
        ap.error("--rc-variants compares builds of this checkout only")
    with tempfile.TemporaryDirectory(prefix="thorn-compare-") as tmp:
        work = Path(tmp)
        progs = programs(args.baseline, args.baseline_v1, args.program, set(args.no_baseline_for),
                         args.rc_variants)
        if not progs:
            ap.error("no matching programs")
        exes = {}
        for i, (name, _, _, builds) in enumerate(progs):
            for b, (thorn, src, v1, variant) in builds.items():
                exes[name, b] = build(thorn, src, v1, variant, work, f"p{i}-{b}")
        idle = [measure.idle_reading() for _ in range(3)]
        samples = [n for n in idle if n is not None]
        if args.max_idle_busy and (not samples or statistics.median(samples) > args.max_idle_busy):
            raise SystemExit(f"no quiet timing window: idle busy % {idle}; retry on an idle machine")
        rng = random.Random(args.seed)
        results = {}
        start_utc = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
        names = list(dict.fromkeys(b for p in progs for b in p[3]))
        candidates = ((("plain2", "plain"), ("atomic", "plain"), ("lean", "plain")) if args.rc_variants
                      else (("v0", "base"), ("v1", "base"), ("v1", "base1"), ("v1", "v0")))
        ratios = [(a, b) for a, b in candidates if a in names and b in names]
        print(f"{'program':26} " + " ".join(f"{b + ' ms':>9}" for b in names) + " "
              + " ".join(f"{a + '/' + b:>8}" for a, b in ratios))
        for name, stdin, want, builds in progs:
            order = list(builds)
            outputs = {b: execute(exes[name, b], stdin)[1] for b in order}  # warmup and check
            first = outputs[order[0]]
            if any(o != first for o in outputs.values()):
                raise SystemExit(f"{name}: the builds print different outputs")
            if want is not None and run.normalise(first.decode()) != run.normalise(want):
                raise SystemExit(f"{name}: wrong output")
            rows = {b: [] for b in order}
            before = measure.system_ticks()
            for _ in range(args.rounds):
                rng.shuffle(order)
                for b in order:
                    rows[b].append(round(checked_sample(exes[name, b], stdin, first, f"{name}/{b}"), 4))
            med = {b: statistics.median(v) for b, v in rows.items()}
            results[name] = {"wall_ms": rows, "median_ms": med,
                             "system_busy_pct_during": measure.busy(before, measure.system_ticks())}
            print(f"{name:26} " + " ".join(f"{med[b]:9.2f}" if b in med else f"{'-':>9}" for b in names) + " "
                  + " ".join(f"{med[a] / med[b]:8.3f}" if a in med and b in med else f"{'-':>8}"
                             for a, b in ratios), flush=True)
        tasks = [r for n, r in results.items() if not n.startswith("feature/")]
        summary = {f"{a}/{b}": geomean([r["median_ms"][a] / r["median_ms"][b] for r in have])
                   for a, b in ratios
                   if (have := [r for r in tasks if a in r["median_ms"] and b in r["median_ms"]])}
        if summary:
            print("tasks, geometric mean of median ratios: "
                  + ", ".join(f"{k} {v:.3f}" for k, v in summary.items()))
        data = {"schema": 1, "mode": "rc-variants" if args.rc_variants else "compilers",
                "start_utc": start_utc, "seed": args.seed, "rounds": args.rounds,
                "idle_busy_pct_before": idle, "os": platform.platform(), "cpu": measure.cpu(),
                "tools": {"thorn_commit": commit(run.ROOT),
                          "baseline_commit": commit(Path(args.baseline).resolve().parent) if args.baseline else None,
                          "c_compiler": c_compiler(), "python": platform.python_version()},
                "task_geomean": summary, "programs": results}
        if args.output:
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(json.dumps(data, indent=2, allow_nan=False) + "\n", encoding="utf-8",
                                   newline="\n")


if __name__ == "__main__":
    sys.exit(main())
