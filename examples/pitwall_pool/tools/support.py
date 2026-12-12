"""Run the actual project executable; no build cache or in-process mock server."""
from contextlib import contextmanager
from pathlib import Path
import http.client
import os
import queue
import socket
import subprocess
import threading

APP = Path(__file__).resolve().parents[1]
HOST = "127.0.0.1"
EXE = ".exe" if os.name == "nt" else ""


def build(thorn, project=APP):
    for args in (["check", "--library"], ["fmt", "--check"], ["test"], ["build"]):
        subprocess.run([thorn, *args], cwd=project, check=True, timeout=180)
    return project / "target" / ("pitwall_pool" + EXE)


@contextmanager
def server(binary, limit, workers, capacity, deadline):
    command = [str(binary), "0", *map(str, [limit, workers, capacity, deadline])]
    with subprocess.Popen(command, stdout=subprocess.PIPE, text=True) as child:
        port_line = queue.Queue()
        thread = threading.Thread(target=lambda: port_line.put(child.stdout.readline()))
        thread.start()
        try:
            port = int(port_line.get(timeout=10))
            thread.join()
            yield child, port
        finally:
            if child.poll() is None:
                child.kill()
            child.wait(timeout=10)
            thread.join(timeout=10)


def finish(child):
    child.wait(timeout=10)
    line = child.stdout.read().strip()
    assert child.returncode == 0, (child.returncode, line)
    stats = {k: int(v) for k, v in (field.split("=") for field in line.split())}
    assert stats["accepted"] == sum(stats[k] for k in
        ["completed", "expired", "cancelled", "invalid", "failed", "rejected"]), stats
    return stats


def call(port, target="/health", body=None, context=None):
    connect = http.client.HTTPConnection if context is None else http.client.HTTPSConnection
    args = {} if context is None else {"context": context}
    conn = connect(HOST, port, timeout=10, **args)
    try:
        conn.request("GET" if body is None else "POST", target, body,
                     {"Content-Type": "application/json", "Connection": "close"})
        reply = conn.getresponse()
        return reply.status, reply.read()
    finally:
        conn.close()


def send(port, data):
    sock = socket.create_connection((HOST, port), timeout=8)
    sock.sendall(data)
    return sock


def receive(sock):
    with sock, http.client.HTTPResponse(sock) as response:
        response.begin()
        return response.status, response.read()
