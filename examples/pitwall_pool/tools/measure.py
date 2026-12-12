"""Linux loopback load test. Validate each response; keep every measured latency.

Use a freshly built, optimized project executable. This is an end-to-end
closed-loop workload, not a promise of production capacity.
"""
import argparse
import concurrent.futures
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import statistics
import threading
import time

from support import APP, call, finish, server


def cpu_ticks(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return int(fields[11]) + int(fields[12])  # user + system across all server threads


def high_water(pid):
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith("VmHWM:"):
            return int(line.split()[1])
    raise RuntimeError("need Linux VmHWM for server memory")


def payload(i, laps):
    car = f"Vega-{i}"
    xs = [70000 + (j * 319 + 23 * i) % 3001 for j in range(laps)]
    expected = {"car": car, "count": laps, "best_ms": min(xs), "mean_ms": sum(xs)//laps,
                "p90_ms": sorted(xs)[(9*laps+9)//10-1]}
    wire = json.dumps({"car": car, "laps_ms": xs}, separators=(",", ":")).encode()
    return wire, expected


def run(cfg, workers):
    messages = [payload(i, cfg.laps) for i in range(cfg.clients)]
    measured = cfg.requests * cfg.clients
    connections = cfg.warmup + measured + 1
    with server(cfg.binary, connections, workers, cfg.queue, 5000) as (child, port):
        def post(index):
            body, expected = messages[index]
            start = time.perf_counter_ns()
            status, response = call(port, "/stints", body)
            elapsed = time.perf_counter_ns() - start
            if status != 200 or json.loads(response) != expected:
                raise AssertionError((index, status, response))
            return elapsed
        for i in range(cfg.warmup):
            post(i % cfg.clients)

        start_gate = threading.Barrier(cfg.clients + 1, timeout=20)
        def client(index):
            start_gate.wait()
            return [post(index) for _ in range(cfg.requests)]
        with concurrent.futures.ThreadPoolExecutor(max_workers=cfg.clients) as pool:
            jobs = [pool.submit(client, i) for i in range(cfg.clients)]
            before = cpu_ticks(child.pid)
            start = time.perf_counter_ns()
            start_gate.wait()
            arrays = [job.result() for job in jobs]
            duration = time.perf_counter_ns() - start
            ticks = cpu_ticks(child.pid) - before
        peak = high_water(child.pid)
        if call(port) != (200, b"ready"):
            raise AssertionError("final health check")
        counters = finish(child)
        if counters["completed"] != connections:
            raise AssertionError(counters)
    times = sorted(t for seq in arrays for t in seq)
    row = {"workers": workers, "measured": measured, "wall_ns": duration,
           "cpu_ticks": ticks, "cpu_per_wall": ticks * 1e9 / os.sysconf("SC_CLK_TCK") / duration,
           "requests_s": measured*1e9/duration, "peak_rss_kib": peak, "server": counters,
           **{f"p{p}_ms": times[(len(times)*p+99)//100-1]/1e6 for p in [50,95,99]}}
    print(json.dumps(row), flush=True)
    row["latency_ns_by_client"] = arrays
    return row


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=APP/"target"/"pitwall_pool")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--clients", type=int, default=8)
    parser.add_argument("--queue", type=int, default=32)
    parser.add_argument("--warmup", type=int, default=40)
    parser.add_argument("--requests", type=int, default=125, help="per client")
    parser.add_argument("--laps", type=int, default=1024)
    parser.add_argument("--rounds", type=int, default=4)
    parser.add_argument("--seed", type=int, default=71)
    cfg = parser.parse_args()
    rng = random.Random(cfg.seed)
    pairs = [[1,4] if i%2 else [4,1] for i in range(cfg.rounds)]
    rng.shuffle(pairs)
    raw = {"workload": {k:v for k,v in vars(cfg).items() if isinstance(v, int)},
           "binary_sha256": hashlib.sha256(cfg.binary.read_bytes()).hexdigest(),
           "machine": platform.machine(), "kernel": platform.release(),
           "python": platform.python_version(), "allowed_cpus": sorted(os.sched_getaffinity(0)),
           "clock_ticks_s": os.sysconf("SC_CLK_TCK"), "trials": []}
    for pair in pairs:
        for n in pair:
            raw["trials"].append(run(cfg, n))
            cfg.out.write_text(json.dumps(raw, separators=(",", ":"))+"\n")
    for n in [1,4]:
        rows = [r for r in raw["trials"] if r["workers"] == n]
        metrics = {key: statistics.median(r[key] for r in rows)
                   for key in ["requests_s","p50_ms","p95_ms","p99_ms","cpu_per_wall"]}
        print(n, "medians", metrics, "max RSS KiB", max(r["peak_rss_kib"] for r in rows))


if __name__ == "__main__":
    main()
