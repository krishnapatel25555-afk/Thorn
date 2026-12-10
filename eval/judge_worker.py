"""Credential-free single-job mTLS worker for a private, dedicated disposable Linux VM only.
No user workstation, model key, private corpus, expected stdout, SSH shell or forwarded env."""

import argparse
import http.server
import json
import ssl
from judge import Judge, MAX
from experiment import LANGS


def dispatch(judge, envelope):
    if (
        not isinstance(envelope, dict)
        or set(envelope) != {"image", "job"}
        or envelope["image"] != judge.image
    ):
        raise ValueError("unknown image")
    job = envelope["job"]
    if job != {"probe": True} and (
        not isinstance(job, dict)
        or set(job) != {"language", "source", "stdin"}
        or job["language"] not in LANGS
        or any(
            not isinstance(job[k], str) or len(job[k].encode()) > 131072
            for k in ("source", "stdin")
        )
    ):
        raise ValueError("unknown job shape")
    return judge.job(job)


class Endpoint(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass  # Paths, inputs, identities and sources do not belong in user-facing logs.

    def do_POST(self):
        self.connection.settimeout(60)
        if self.path != "/v1/job" or not self.connection.getpeercert():
            self.send_error(403)
            return
        try:
            n = int(self.headers.get("Content-Length", "-1"))
            if not 1 <= n <= MAX or self.headers.get("Transfer-Encoding"):
                raise ValueError("invalid framing")
            raw = self.rfile.read(n)
            if len(raw) != n:
                raise ValueError("truncated")
            request = json.loads(raw)
            reply = dispatch(self.server.judge, request)
            data = json.dumps(reply, separators=(",", ":")).encode()
            if len(data) > MAX:
                raise ValueError("oversize")
        except (ValueError, KeyError, TypeError):
            self.send_error(400)
            return
        except Exception:
            self.send_error(503)
            return
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for k in ["bind", "ca-file", "server-cert", "server-key", "image"]:
        p.add_argument("--" + k, required=True)
    p.add_argument("--port", type=int, default=8443)
    args = p.parse_args()
    judge = Judge(args.image)
    # Sequential by design: bounded single coordinator/one cell in flight.
    with http.server.HTTPServer((args.bind, args.port), Endpoint) as server:
        server.judge = judge
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.minimum_version = ssl.TLSVersion.TLSv1_2
        ctx.verify_mode = ssl.CERT_REQUIRED
        ctx.load_verify_locations(cafile=args.ca_file)
        ctx.load_cert_chain(args.server_cert, args.server_key)
        server.socket = ctx.wrap_socket(server.socket, server_side=True)
        server.serve_forever()


if __name__ == "__main__":
    main()
