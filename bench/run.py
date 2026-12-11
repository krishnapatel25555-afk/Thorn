"""Build, run, verify and time the benchmark solutions.

Every task lives in bench/tasks/NN-name/ with task.md, tests/*.in (+ *.out) and
one solution per language: sol.py, sol.js, sol.rs, sol.cpp, sol.jelly, sol.th. The larger
Phase 4 tasks live in bench/tasks-phase4/NN-name/ the same way, with Python, Rust, C++ and Thorn.

Usage:
    python bench/run.py check     [-l LANG ...] [-t TASK ...]   verify against tests/*.out
    python bench/run.py consensus [-t TASK ...]                 derive missing *.out from agreeing languages
    python bench/run.py time      [-l LANG ...] [-t TASK ...]   time the large input (tests/3.in)

TASK matches by prefix (e.g. `-t 07` or `-t 07-anagrams`).
"""

from __future__ import annotations

import argparse
import atexit
import os
import shutil
import subprocess
import sys
import tempfile
import time
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TASKS = ROOT / "bench" / "tasks"
PHASE4_TASKS = ROOT / "bench" / "tasks-phase4"
PY = sys.executable
EXE = ".exe" if os.name == "nt" else ""
TIMEOUT_S = 180


@dataclass(frozen=True)
class Lang:
    key: str
    file: str
    build: tuple[str, ...] | None  # "{src}" and "{out}" are substituted
    run: tuple[str, ...]           # "{src}" and "{out}" are substituted


def thorn_bin() -> str:
    return str(ROOT / "target" / "release" / f"thorn{EXE}")


# `thorn build` looks for a C compiler on PATH and falls back to `python -m ziglang cc`; put this
# interpreter first on PATH so the fallback finds the ziglang installed next to it.
os.environ["PATH"] = os.path.dirname(PY) + os.pathsep + os.environ.get("PATH", "")


def cxx() -> tuple[str, ...]:
    """C++ compiler: $CXX, else clang++/g++ on PATH, else Zig's bundled clang (pip install ziglang)."""
    if os.environ.get("CXX"):
        return (os.environ["CXX"],)
    for candidate in ("clang++", "g++"):
        if shutil.which(candidate):
            return (candidate,)
    return (PY, "-m", "ziglang", "c++")


LANGS: dict[str, Lang] = {
    "py": Lang("py", "sol.py", None, (PY, "{src}")),
    "js": Lang("js", "sol.js", None, ("node", "{src}")),
    "rs": Lang("rs", "sol.rs", ("rustc", "--edition", "2021", "-C", "opt-level=3", "-o", "{out}", "{src}"), ("{out}",)),
    "cpp": Lang("cpp", "sol.cpp", (*cxx(), "-O2", "-std=c++17", "-o", "{out}", "{src}"), ("{out}",)),
    "jelly": Lang("jelly", "sol.jelly", None, (PY, str(ROOT / "bench" / "jelly_utf8.py"), "--fixture", "{src}")),
    "th": Lang("th", "sol.th", (thorn_bin(), "build", "{src}", "-o", "{out}"), ("{out}",)),
}
CONSENSUS_LANGS = ("py", "js", "rs", "cpp")


@dataclass
class Outcome:
    ok: bool
    stdout: str
    detail: str
    seconds: float


def tasks(selected: list[str] | None) -> list[Path]:
    all_tasks = sorted(p for d in (TASKS, PHASE4_TASKS) if d.is_dir() for p in d.iterdir() if p.is_dir())
    if not selected:
        return all_tasks
    return [t for t in all_tasks if any(t.name.startswith(s) for s in selected)]


def fmt(args: tuple[str, ...], src: Path, out: Path) -> list[str]:
    return [a.replace("{src}", str(src)).replace("{out}", str(out)) for a in args]


_build_root: tempfile.TemporaryDirectory | None = None


def build(lang: Lang, task: Path) -> tuple[Path | None, str]:
    src = task / lang.file
    if lang.build is None:
        return src, ""
    # Never time an old binary under the current toolchain's name. Keep fresh builds
    # in private directories so concurrent benchmark processes cannot replace them.
    global _build_root
    if _build_root is None:
        _build_root = tempfile.TemporaryDirectory(prefix="thorn-bench-")
        atexit.register(_build_root.cleanup)
    work = Path(tempfile.mkdtemp(prefix=f"{task.name}-", dir=_build_root.name))
    out = work / f"{lang.key}{EXE}"
    cmd = fmt(lang.build, src, out)
    env = None
    if lang.key == "th":
        # thorn build has its own C cache. A fresh per-build cache ensures that the
        # selected C compiler actually runs, even when its command line is unchanged.
        env = {**os.environ, "THORN_CACHE": str(work / "thorn-cache")}
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, errors="replace", cwd=work, env=env)
    except OSError as e:
        return None, f"cannot run {cmd[0]}: {e}"
    if proc.returncode != 0:
        return None, (proc.stderr or proc.stdout)[-2000:]
    if not out.is_file():
        return None, f"{cmd[0]} did not produce {out.name}"
    return out, ""


def execute(lang: Lang, task: Path, binary: Path, stdin_text: str) -> Outcome:
    cmd = fmt(lang.run, task / lang.file, binary)
    start = time.perf_counter()
    try:
        proc = subprocess.run(cmd, input=stdin_text.encode(), capture_output=True, timeout=TIMEOUT_S)
    except subprocess.TimeoutExpired:
        return Outcome(False, "", f"timeout after {TIMEOUT_S}s", float(TIMEOUT_S))
    elapsed = time.perf_counter() - start
    stdout = proc.stdout.decode("utf-8", "replace").replace("\r\n", "\n")
    if proc.returncode != 0:
        return Outcome(False, stdout, f"exit {proc.returncode}: {proc.stderr.decode('utf-8', 'replace')[-500:]}", elapsed)
    return Outcome(True, stdout, "", elapsed)


def normalise(text: str) -> str:
    """Compare outputs modulo trailing whitespace at line ends and at the end of the output."""
    return "\n".join(line.rstrip() for line in text.rstrip().split("\n"))


def first_difference(got: str, want: str) -> str:
    g, w = normalise(got).split("\n"), normalise(want).split("\n")
    for i, (a, b) in enumerate(zip(g, w)):
        if a != b:
            return f"line {i + 1}: got {a[:80]!r}, want {b[:80]!r}"
    return f"got {len(g)} lines, want {len(w)}"


def require_large(selected: list[Path]) -> None:
    missing = [t.name for t in selected if any(
        not (t / "tests" / f"3.{ext}").is_file() for ext in ("in", "out")
    )]
    if missing:
        raise SystemExit("Missing large fixtures for " + ", ".join(missing)
                         + "; run python bench/prepare_large.py first, and for bench/tasks-phase4"
                         + " cargo run --release -p thorn-scorecard --bin gen-inputs.")


def cmd_check(args) -> int:
    failures = 0
    for task in tasks(args.task):
        for key in args.lang or LANGS:
            lang = LANGS[key]
            if not (task / lang.file).exists():
                continue
            binary, err = build(lang, task)
            if binary is None:
                print(f"BUILD-FAIL {task.name} {key}: {err.strip()[:400]}")
                failures += 1
                continue
            for test_in in sorted((task / "tests").glob("*.in")):
                test_out = test_in.with_suffix(".out")
                if not test_out.exists() and not args.all:
                    continue
                res = execute(lang, task, binary, test_in.read_text(encoding="utf-8"))
                if not test_out.exists():
                    print(f"{'ran ' if res.ok else 'CRASH'} {task.name} {key} {test_in.name} "
                          f"(no expected output yet, {res.seconds:.2f}s) {res.detail[:200]}")
                    failures += 0 if res.ok else 1
                    continue
                want = test_out.read_text(encoding="utf-8")
                if res.ok and normalise(res.stdout) == normalise(want):
                    print(f"pass {task.name} {key} {test_in.name} ({res.seconds:.2f}s)")
                else:
                    failures += 1
                    why = res.detail or first_difference(res.stdout, want)
                    print(f"FAIL {task.name} {key} {test_in.name}: {why}")
    print(f"\n{failures} failure(s)")
    return 1 if failures else 0


def cmd_consensus(args) -> int:
    unresolved = 0
    for task in tasks(args.task):
        for test_in in sorted((task / "tests").glob("*.in")):
            test_out = test_in.with_suffix(".out")
            if test_out.exists():
                continue
            outputs: dict[str, str] = {}
            for key in CONSENSUS_LANGS:
                lang = LANGS[key]
                if not (task / lang.file).exists():
                    continue
                binary, err = build(lang, task)
                if binary is None:
                    print(f"BUILD-FAIL {task.name} {key}: {err.strip()[:300]}")
                    continue
                res = execute(lang, task, binary, test_in.read_text(encoding="utf-8"))
                if res.ok:
                    outputs[key] = normalise(res.stdout) + "\n"
                else:
                    print(f"run-fail {task.name} {key} {test_in.name}: {res.detail[:200]}")
            votes = Counter(outputs.values())
            if votes and votes.most_common(1)[0][1] >= 3:
                winner, n = votes.most_common(1)[0]
                test_out.write_text(winner, encoding="utf-8", newline="\n")
                dissent = [k for k, v in outputs.items() if v != winner]
                print(f"agreed {task.name} {test_in.name}: {n}/{len(outputs)}" + (f" (dissent: {dissent})" if dissent else ""))
            else:
                unresolved += 1
                groups = {}
                for k, v in outputs.items():
                    groups.setdefault(v, []).append(k)
                print(f"UNRESOLVED {task.name} {test_in.name}: groups {list(groups.values())}")
    return 1 if unresolved else 0


def cmd_time(args) -> int:
    failures = 0
    for task in tasks(args.task):
        test_in = task / "tests" / "3.in"
        want = test_in.with_suffix(".out")
        for key in args.lang or LANGS:
            lang = LANGS[key]
            if not (task / lang.file).exists():
                continue
            binary, err = build(lang, task)
            if binary is None:
                print(f"{task.name:20} {key:6} BUILD-FAIL: {err.strip()[:400]}")
                failures += 1
                continue
            best = None
            for _ in range(args.repeat):
                res = execute(lang, task, binary, test_in.read_text(encoding="utf-8"))
                if not res.ok or (want.exists() and normalise(res.stdout) != normalise(want.read_text(encoding="utf-8"))):
                    best = None
                    failures += 1
                    print(f"{task.name:20} {key:6} {'FAIL':>9} {res.detail[:80]}")
                    break
                best = res.seconds if best is None else min(best, res.seconds)
            if best is not None:
                print(f"{task.name:20} {key:6} {best:9.3f}s")
    return 1 if failures else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    for name in ("check", "consensus", "time"):
        p = sub.add_parser(name)
        p.add_argument("-t", "--task", action="append")
        if name != "consensus":
            p.add_argument("-l", "--lang", action="append", choices=list(LANGS))
        if name == "check":
            p.add_argument("--large", action="store_true", help="require the large fixtures too")
            p.add_argument("-a", "--all", action="store_true", help="also run tests that have no expected output yet")
        if name == "time":
            p.add_argument("-n", "--repeat", type=int, default=3)
    args = ap.parse_args()
    if args.cmd == "time" or (args.cmd == "check" and args.large):
        require_large(tasks(args.task))
    return {"check": cmd_check, "consensus": cmd_consensus, "time": cmd_time}[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
