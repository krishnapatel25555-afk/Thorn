"""Measure complete processes, after warmup, in randomized paired blocks.

Example: python bench/measure.py --output bench/report/timings.json
Requires release thorn in target/release, rustc, Node, Python and a C++ compiler.
No optional Python packages unless using the ziglang compiler fallback.
"""
from __future__ import annotations

import argparse
import datetime
import json
import os
import platform
import random
import statistics
import subprocess
import sys
import time
from pathlib import Path

import run

LANGUAGES = ("th", "rs", "cpp", "py", "js")


def system_ticks() -> tuple[int, int] | None:
    """Whole-machine busy/total ticks. Used for idle checks, not process CPU time."""
    if sys.platform.startswith("linux"):
        fields = list(map(int, Path("/proc/stat").read_text().splitlines()[0].split()[1:9]))
        idle = fields[3] + fields[4]
        return sum(fields) - idle, sum(fields)
    if sys.platform == "darwin":
        import ctypes
        lib = ctypes.CDLL("/usr/lib/libSystem.B.dylib")
        ticks = (ctypes.c_uint32 * 4)()
        count = ctypes.c_uint32(4)
        # HOST_CPU_LOAD_INFO: ticks in user, system, idle and nice states.
        if lib.host_statistics(lib.mach_host_self(), 3, ticks, ctypes.byref(count)) != 0:
            raise OSError("host_statistics failed")
        return sum(ticks) - ticks[2], sum(ticks)
    if os.name == "nt":
        import ctypes
        from ctypes import wintypes
        files = [wintypes.FILETIME() for _ in range(3)]
        if not ctypes.windll.kernel32.GetSystemTimes(*(ctypes.byref(f) for f in files)):
            raise OSError("GetSystemTimes failed")
        idle, kernel, user = [(f.dwHighDateTime << 32) | f.dwLowDateTime for f in files]
        return kernel + user - idle, kernel + user
    return None


def busy(a, b):
    if a is None or b is None or b[1] <= a[1]:
        return None
    return 100 * (b[0] - a[0]) / (b[1] - a[1])


def idle_reading():
    a = system_ticks()
    time.sleep(1)
    return busy(a, system_ticks())


def command_version(command):
    result = subprocess.run([*command, "--version"], capture_output=True, text=True, errors="replace")
    if result.returncode:
        raise RuntimeError(f"cannot identify {command[0]}")
    return (result.stdout or result.stderr).splitlines()[0]


def cpu():
    if sys.platform.startswith("linux"):
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.startswith("model name"):
                return line.partition(":")[2].strip()
    if sys.platform == "darwin":
        result = subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True)
        if result.returncode == 0:
            return result.stdout.strip()
    return platform.processor() or "not reported"


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--output", type=Path, required=True)
    ap.add_argument("--rounds", type=int, default=7)
    ap.add_argument("--seed", type=int, default=34501)
    ap.add_argument("--max-idle-busy", type=float, default=20,
                    help="maximum allowed median idle-probe busy percent; zero disables the guard")
    ap.add_argument("-t", "--task", action="append", help="optional task prefix (repeatable)")
    args = ap.parse_args()
    if args.rounds < 3:
        ap.error("use at least three measured rounds")
    tasks = run.tasks(args.task)
    if not tasks:
        ap.error("no matching tasks")
    run.require_large(tasks)
    build = {}
    for task in tasks:
        for key in LANGUAGES:
            binary, error = run.build(run.LANGS[key], task)
            if not binary:
                raise RuntimeError(f"{task.name}/{key}: {error}")
            build[task.name, key] = binary
    # External builds, file indexing, etc. must not silently become a performance claim.
    idle = [idle_reading() for _ in range(5)]
    samples = [n for n in idle if n is not None]
    if args.max_idle_busy and (not samples or statistics.median(samples) > args.max_idle_busy):
        raise SystemExit(f"no quiet timing window: initial idle busy % {idle}; "
                         "leave other jobs alone and retry on an idle machine")
    seed = random.Random(args.seed)
    results = {}
    start_utc = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
    for task in tasks:
        fixture = task / "tests" / "3.in"
        stdin = fixture.read_text(encoding="utf-8")
        expected = run.normalise(fixture.with_suffix(".out").read_text(encoding="utf-8"))
        def sample(key):
            res = run.execute(run.LANGS[key], task, build[task.name, key], stdin)
            if not res.ok or run.normalise(res.stdout) != expected:
                raise RuntimeError(f"{task.name}/{key}: {res.detail or 'wrong output'}")
            return res.seconds * 1000
        order = list(LANGUAGES)
        seed.shuffle(order)
        for key in order:
            sample(key)
        rows = {k: [] for k in LANGUAGES}
        orders = []
        before = system_ticks()
        for _ in range(args.rounds):
            seed.shuffle(order)
            orders.append(order[:])
            for key in order:
                rows[key].append(round(sample(key), 5))
        results[task.name] = {"order": orders, "wall_ms": rows,
                              "system_busy_pct_during": busy(before, system_ticks())}
        print(task.name + ": " + ", ".join(f"{key} {statistics.median(m):.2f} ms" for key,m in rows.items()),
              flush=True)
    data = {"schema": 1, "start_utc": start_utc, "seed": args.seed, "rounds": args.rounds,
            "idle_busy_pct_before": idle, "idle_busy_pct_after": [idle_reading() for _ in range(3)],
            "max_idle_busy": args.max_idle_busy, "os": platform.platform(), "cpu": cpu(),
            "logical_cpus": os.cpu_count(),
            "tools": {"thorn": command_version([run.thorn_bin()]), "rustc": command_version(["rustc"]),
                      "cpp": command_version(list(run.cxx())), "node": command_version(["node"]),
                      "python": platform.python_version(), "THORN_CC": os.environ.get("THORN_CC", "auto")},
            "tasks": results}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(data, indent=2, allow_nan=False) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
