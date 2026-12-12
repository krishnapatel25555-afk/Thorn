"""Repeatable loopback schedules, including two explicitly controlled test handlers.

No management/slow routes are added to the deployable example. All networking
uses a private test process listening on a kernel-selected loopback port.
"""
import argparse
import json
import os
from pathlib import Path
import select
import shutil
import signal
import subprocess
import tempfile
import time

from support import APP, build, call, finish, receive, send, server

PARTIAL = b"GET /health HTTP/1.0\r\n"
HEALTH = PARTIAL + b"\r\n"
CONTROL = """use std.tasks
use std.http
route(r:http.Request):http.Response=
 if r.target=="/drain":tasks.drain()
 if r.target=="/cancel":tasks.cancel()
 if r.target=="/wait":tasks.wait(8000)
 if r.target=="/invalid":return http.Response(0,"text/plain","bad status")
 http.Response(200,"text/plain","ready")
"""


def result(label, child, **expected):
    stats = finish(child)
    print(label, json.dumps(stats, sort_keys=True))
    for k, v in expected.items():
        assert stats[k] == v, (label, k, stats, expected)
    return stats


def live(binary):
    with server(binary, 8, 2, 8, 4000) as (child, port):
        # Deliberately hold a request open. A synchronous server cannot
        # complete the second one before receiving the rest of the first.
        with send(port, PARTIAL) as slow:
            assert call(port) == (200, b"ready")
            slow.sendall(b"\r\n")
            assert receive(slow) == (200, b"ready")
        body = '{"car":"Vega🏁","laps_ms":[74000,73000,72000]}'.encode()
        status, data = call(port, "/stints", body)
        assert status == 200 and json.loads(data) == {
            "car":"Vega🏁", "count":3, "best_ms":72000, "mean_ms":73000, "p90_ms":74000}
        assert call(port, "/laps", b'{"car":"Vega","ms":72111}') == (
            201, b'{"car":"Vega","ms":72111}')
        assert call(port, "/laps", b"{}")[0] == 400
        assert call(port, "/missing")[0] == 404
        assert receive(send(port, b"GET / HTTP/1.0\r\nBad header\r\n\r\n"))[0] == 400
        assert receive(send(port, b"POST /laps HTTP/1.0\r\nContent-Length: 1\r\n\r\n\xff"))[0] == 400
        result("multiple clients", child, accepted=8, completed=6, invalid=2, peak_active=2)

    with server(binary, 4, 1, 2, 6000) as (child, port):
        with send(port, PARTIAL) as slow:
            # Only two sockets fit behind one active worker. At least one
            # answer must arrive before we release it, irrespective of race.
            pending = [send(port, HEALTH) for _ in range(3)]
            ready, _, _ = select.select(pending, [], [], 3)
            assert ready, "no overload reply while all workers busy"
            replies = [receive(s)[0] for s in ready]
            assert all(n == 503 for n in replies), replies
            slow.sendall(b"\r\n")
            assert receive(slow) == (200, b"ready")
            replies.extend(receive(s)[0] for s in pending if s not in ready)
            assert set(replies) <= {200, 503}, replies
        result("bounded overload", child, peak_queue=2, peak_active=1, accepted=4,
               rejected=replies.count(503), completed=1+replies.count(200))

    for args, reason in [(["0","1","0"],"workers"), (["0","1","1","0"],"queue"),
                         (["0","1","1","1","0"],"timeout")]:
        p = subprocess.run([binary,*args], capture_output=True, text=True, timeout=10)
        assert p.returncode == 1 and reason in p.stderr, p
    print("invalid configuration: workers, capacity, timeout")


def controls(binary):
    with server(binary, 0, 2, 4, 6000) as (child, port):
        with send(port, PARTIAL) as slow:
            assert call(port, "/drain") == (200, b"ready")
            slow.sendall(b"\r\n")
            assert receive(slow) == (200, b"ready")
        result("handler drain", child, accepted=2, completed=2)

    with server(binary, 0, 2, 4, 6000) as (child, port):
        start = time.monotonic()
        with send(port, b"GET /wait HTTP/1.0\r\n\r\n") as busy:
            assert call(port, "/cancel")[0] == 503
            assert receive(busy)[0] == 503
        result("handler cancellation", child, accepted=2, cancelled=2)
        assert time.monotonic() - start < 4, "cancel didn't wake task"

    # A full queue and a partial control request establish the order
    # without timing sleeps: first observe shedding, then release cancel.
    with server(binary, 4, 1, 2, 6000) as (child, port):
        with send(port, b"GET /cancel HTTP/1.0\r\n") as control:
            pending = [send(port, HEALTH) for _ in range(3)]
            ready, _, _ = select.select(pending, [], [], 3)
            assert ready, "no overload before cancellation"
            control.sendall(b"\r\n")
            assert receive(control)[0] == 503
            assert all(receive(sock)[0] == 503 for sock in pending)
        stats = result("cancel queued work", child, accepted=4, peak_queue=2, completed=0)
        assert stats["cancelled"] >= 2 and stats["rejected"] >= 1

    with server(binary, 4, 1, 2, 300) as (child, port):
        assert receive(send(port, PARTIAL))[0] == 504
        assert call(port, "/wait")[0] == 504
        assert call(port, "/invalid")[0] == 500
        assert call(port) == (200, b"ready")
        result("I/O and callback deadlines", child, completed=1, failed=1, expired=2)

    if os.name == "posix":
        with server(binary, 0, 2, 4, 6000) as (child, port):
            with send(port, PARTIAL) as slow:
                assert call(port)[0] == 200
                child.send_signal(signal.SIGTERM)
                slow.sendall(b"\r\n")
                assert receive(slow) == (200, b"ready")
            result("SIGTERM drain", child, accepted=2, completed=2)
        with server(binary, 0, 2, 4, 6000) as (child, port):
            with send(port, PARTIAL) as slow:
                assert call(port)[0] == 200
                child.send_signal(signal.SIGTERM)
                time.sleep(.1)  # deliver distinct signals rather than one coalesced signal
                child.send_signal(signal.SIGINT)
                assert receive(slow)[0] == 503
            result("second signal cancels blocked I/O", child, completed=1, cancelled=1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--thorn", type=Path, required=True)
    parser.add_argument("--repeat", type=int, default=1)
    args = parser.parse_args()
    thorn = args.thorn.resolve()
    if os.name == "nt" and not thorn.suffix:
        thorn = thorn.with_suffix(".exe")
    app = build(thorn)
    with tempfile.TemporaryDirectory(prefix="thorn-service-") as temp:
        path = Path(temp)
        (path/"src").mkdir()
        (path/"tests").mkdir()
        for name in ["thorn.toml", "src/main.th"]:
            shutil.copy(APP/name, path/name)
        (path/"src/app.th").write_text(CONTROL, encoding="utf-8")
        (path/"tests/controls.th").write_text("use std.tasks\nif tasks.worker()!=0:panic(\"owner\")\n")
        probe = build(thorn, path)
        for n in range(args.repeat):
            live(app)
            controls(probe)
            print(f"iteration {n+1} passed")
