"""Python controls for the defined example workloads, not a general server."""
import json
import sys
from pathlib import Path


def compact(obj):
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":"))


def laps(file):
    lines = Path(file).read_text(encoding="utf-8").splitlines()
    if len(lines) < 2 or lines[0] != "car,lap,ms":
        raise ValueError("header")
    cars = {}
    for line in lines[1:]:
        name, n, t = line.split(",")
        n, t = int(n), int(t)
        last, count, best, total = cars.get(name, (0, 0, t, 0))
        if (not name or name != name.strip() or '"' in name or n <= last
                or not 0 < t <= 86400000):
            raise ValueError("invalid lap")
        cars[name] = n, count + 1, min(t, best), total + t
    rows = sorted(cars.items(), key=lambda row: (row[1][2], row[0]))
    results = [
        dict(car=name, laps=count, best_ms=best, mean_ms=total // count)
        for name, (_, count, best, total) in rows
    ]
    print(compact(dict(file=Path(file).name, results=results)))


def route(method, target, body):
    if method == "GET" and target == "/health":
        return 200, "text/plain", "ready"
    if method == "POST" and target == "/laps":
        try:
            data = json.loads(body)
            car, ms = data["car"], data["ms"]
            if isinstance(car, str) and car and type(ms) is int and ms > 0:
                return 201, "application/json", compact(dict(car=car, ms=ms))
        except (ValueError, KeyError, TypeError):
            pass
        return 400, "text/plain", "invalid lap"
    return 404, "text/plain", "not found"


def serve(limit):
    from http.server import BaseHTTPRequestHandler, HTTPServer

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            data = self.rfile.read(int(self.headers.get("Content-Length", 0)))
            status, kind, text = route(self.command, self.path, data)
            out = text.encode()
            self.send_response_only(status)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(out)))
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(out)

        do_POST = do_GET

    with HTTPServer(("127.0.0.1", 0), Handler) as server:
        print(server.server_port, flush=True)
        for _ in range(limit):
            server.handle_request()


if __name__ == "__main__":
    if sys.argv[1] == "laps":
        laps(sys.argv[2])
    else:
        serve(int(sys.argv[2]))
