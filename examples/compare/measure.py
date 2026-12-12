"""Reproduce the app comparison. No downloaded inputs or external HTTP."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import platform
import random
import shutil
import statistics
import subprocess as sp
import sys
import tempfile
from time import perf_counter_ns as now

HERE = Path(__file__).resolve().parent
LANGS = {"laps": ["Thorn", "Python", "Node", "Rust"],
         "pitwall": ["Thorn", "Python", "Node"]}
LAP = '{"car":"Vega 🏁","ms":71102}'.encode()
CASES = [
    ("GET", "/health", b"", 200, "text/plain", b"ready"),
    ("POST", "/laps", LAP, 201, "application/json", LAP),
    ("GET", "/unknown", b"", 404, "text/plain", b"not found"),
    ("POST", "/laps", b'{"ms":0}', 400, "text/plain", b"invalid lap"),
    ("POST", "/laps", b"not JSON", 400, "text/plain", b"invalid lap"),
]


def fixture(dest):
    # Group-by oracle generated column-wise, independent of the row parsers.
    names = [f"C{i:03}" for i in range(128)]
    values = {car: [70000 + (13*i + lap*73) % 4931 for lap in range(500)]
              for i, car in enumerate(names)}
    with dest.open("w", encoding="utf-8", newline="\n") as f:
        print("car,lap,ms", file=f)
        for lap in range(500):
            for car, times in values.items():
                print(car, lap+1, times[lap], sep=",", file=f)
    rows = [dict(car=car, laps=len(ts), best_ms=min(ts), mean_ms=sum(ts)//len(ts))
            for car, ts in values.items()]
    rows.sort(key=lambda r: (r["best_ms"], r["car"]))
    return json.dumps(dict(file=dest.name, results=rows), separators=(",", ":")).encode()+b"\n"


def rss(stderr):
    if not stderr:
        return None
    if not stderr.startswith(b"rss_kib="):
        raise RuntimeError(stderr)
    return int(stderr.split(b"=")[1])


def request(port, case):
    method, path, body, code, kind, expected = case
    conn = HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        conn.request(method, path, body, {"Content-Type": "application/json", "Connection": "close"})
        res = conn.getresponse()
        actual = (res.status, res.getheader("Content-Type"), res.getheader("Content-Length"), res.read())
        target = (code, kind, str(len(expected)), expected)
        if actual != target:
            raise ValueError((actual, target))
    finally:
        conn.close()


def service(command):
    warm, count = 20, 250
    pool = ThreadPoolExecutor(max_workers=1)
    pool.submit(lambda: None).result()
    start = now()
    with sp.Popen([*command, str(warm+count)], stdout=sp.PIPE, stderr=sp.PIPE) as child:
        try:
            line = pool.submit(child.stdout.readline).result(timeout=15)
            port = int(line)
            startup = now()-start
            for i in range(warm):
                request(port, CASES[i % len(CASES)])
            start = now()
            for i in range(count):
                request(port, CASES[i % len(CASES)])
            elapsed = now()-start
            stdout, stderr = child.communicate(timeout=5)
            if stdout or child.returncode:
                raise RuntimeError((stdout, stderr))
            return dict(ms=elapsed/1e6, startup_ms=startup/1e6, rss_kib=rss(stderr))
        finally:
            if child.poll() is None:
                child.kill()
            pool.shutdown(wait=False)


def measure(tmp, thorn, repeats):
    inp = tmp / "laps.csv"
    expected = fixture(inp)
    meter = []
    if sys.platform == "linux":
        sp.run(["cc", "-O2", HERE/"meter.c", "-o", tmp/"meter"], check=True)
        meter = [str(tmp/"meter")]
        small = rss(sp.run([*meter, "true"], capture_output=True, check=True).stderr)
        big = rss(sp.run([*meter, sys.executable, "-c", "x=bytearray(64*1024**2)"],
                         capture_output=True, check=True).stderr)
        if small >= 4096 or big < 65536:
            raise RuntimeError(f"RSS calibration {small}, {big}")
    node = shutil.which("node")
    if not node:
        raise RuntimeError("need Node on PATH")
    meta = dict(platform=platform.platform(), python=platform.python_version(),
                node=sp.check_output([node, "--version"], text=True).strip(),
                compiler=sp.check_output([thorn, "version"], text=True).strip(),
                cc=os.environ.get("THORN_CC", "auto"), count=repeats, seed=545,
                input_sha256=hashlib.sha256(inp.read_bytes()).hexdigest(),
                output_sha256=hashlib.sha256(expected).hexdigest())
    if meter:
        meta["rss_control_kib"] = [small, big]
    rust = tmp/("laps-rust.exe" if os.name == "nt" else "laps-rust")
    sp.run(["rustc", "-O", "--edition=2021", HERE/"laps.rs", "-o", rust], check=True)
    meta["rustc"] = sp.check_output(["rustc", "--version"], text=True).strip()
    results = []
    rng = random.Random(meta["seed"])
    for app in ["laps", "pitwall"]:
        root = tmp/app
        shutil.copytree(HERE.parent/app, root, ignore=shutil.ignore_patterns("target"))
        sp.run([thorn, "build"], cwd=root, check=True)
        commands = {
            "Thorn": [root/"target"/(app+(".exe" if os.name=="nt" else ""))],
            "Python": [sys.executable, HERE/"reference.py", app],
            "Node": [node, HERE/"reference.mjs", app],
        }
        if app == "pitwall":
            commands["Thorn"].append("0")
        else:
            commands["Rust"] = [rust]
            bad = tmp/"bad.csv"
            bad.write_bytes(b"car,lap,ms\nVega,1,73\nVega,1,70\n")
            for cmd in commands.values():
                if sp.run([*cmd, bad.as_posix()], capture_output=True, timeout=10).returncode == 0:
                    raise ValueError("accepted repeated lap")
        for trial in range(repeats+1):
            for name in rng.sample(LANGS[app], len(LANGS[app])):
                cmd = [*meter, *commands[name]]
                if app == "laps":
                    start = now()
                    # std.path uses slash paths on all hosts, including Windows.
                    run = sp.run([*cmd, inp.as_posix()], capture_output=True, check=True, timeout=30)
                    elapsed = now()-start
                    if run.stdout.replace(b"\r\n", b"\n") != expected:
                        raise ValueError(f"{name}: CLI output mismatch")
                    record = dict(ms=elapsed/1e6, rss_kib=rss(run.stderr))
                else:
                    record = service(cmd)
                if trial:
                    results.append(dict(app=app, trial=trial, lang=name, **record))
    summary = {}
    for app in ["laps", "pitwall"]:
        summary[app] = {}
        for lang in LANGS[app]:
            rows = [r for r in results if r["app"]==app and r["lang"]==lang]
            summary[app][lang] = {
                field: statistics.median(r[field] for r in rows)
                for field in ["ms", "startup_ms", "rss_kib"] if rows[0].get(field) is not None
            }
    print(json.dumps(dict(meta=meta, medians=summary, runs=results), indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("thorn", type=Path)
    parser.add_argument("--repeats", type=int, default=9)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("need at least one repeat")
    with tempfile.TemporaryDirectory() as temp:
        measure(Path(temp), args.thorn.resolve(strict=True), args.repeats)
