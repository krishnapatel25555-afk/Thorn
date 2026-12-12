"""Check the shipped nginx block, a certificate-verified loopback client,
and the compiled service. Create and discard a self-signed test certificate.
"""
import argparse
import socket
import ssl
import subprocess
from pathlib import Path
import tempfile
import time

from support import APP, HOST, EXE, call, finish, server


def smoke(nginx, binary):
    with tempfile.TemporaryDirectory(prefix="thorn-tls-") as tmp, \
            server(binary, 2, 2, 8, 2000) as (child, upstream):
        here = Path(tmp)
        subprocess.run(["openssl", "req", "-newkey", "rsa:2048", "-x509", "-nodes",
                        "-days", "1", "-subj", "/CN=localhost", "-addext",
                        "subjectAltName=IP:127.0.0.1", "-keyout", "pitwall.key",
                        "-out", "pitwall.crt"], cwd=tmp, capture_output=True,
                       check=True, timeout=15)
        context = ssl.create_default_context(cafile=str(here/"pitwall.crt"))
        with socket.socket() as sock:
            sock.bind((HOST, 0))
            port = sock.getsockname()[1]
        block = (APP/"nginx.conf").read_text().replace(":9443", f":{port}").replace(
            ":8080", f":{upstream}")
        config = """daemon off;
pid nginx.pid;
error_log stderr warn;
events { worker_connections 64; }
http {
    access_log off;
    client_body_temp_path body;
    proxy_temp_path proxy;
    fastcgi_temp_path fastcgi;
    uwsgi_temp_path uwsgi;
    scgi_temp_path scgi;
""" + block + "\n}\n"
        (here/"test.conf").write_text(config)
        command = [nginx, "-p", tmp + "/", "-c", "test.conf", "-e", "stderr"]
        subprocess.run([*command, "-t"], check=True, timeout=10)
        with subprocess.Popen(command) as proxy:
            try:
                for _ in range(100):
                    if proxy.poll() is not None:
                        raise RuntimeError("nginx stopped during startup")
                    try:
                        health = call(port, context=context)
                        break
                    except ConnectionRefusedError:
                        time.sleep(.03)
                else:
                    raise TimeoutError("nginx did not listen")
                assert health == (200, b"ready"), health
                body = b'{"car":"Vega","ms":71042}'
                lap = call(port, "/laps", body, context)
                assert lap == (201, body), lap
                stats = finish(child)
                assert stats["completed"] == 2, stats
                print("verified HTTPS through nginx: GET /health 200, POST /laps 201", stats)
            finally:
                proxy.terminate()
                proxy.wait(timeout=5)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--nginx", default="nginx")
    parser.add_argument("--binary", type=Path, default=APP/"target"/("pitwall_pool"+EXE))
    args = parser.parse_args()
    smoke(args.nginx, args.binary.resolve())
