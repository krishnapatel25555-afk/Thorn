"""Real loopback mTLS transport with throwaway certificates and a benign stub; no source executes."""

import http.client
import http.server
import json
from pathlib import Path
import shutil
import ssl
import subprocess
import tempfile
import threading
import unittest
from judge import RemoteJudge
from judge_worker import Endpoint


class TransportTests(unittest.TestCase):
    def test_mutual_tls_bound_profile_one_input(self):
        openssl = shutil.which("openssl")
        if openssl is None:
            self.skipTest("OpenSSL CLI is required on the hosted Linux preflight")
        with tempfile.TemporaryDirectory() as root:
            root = Path(root)

            def cmd(*args):
                subprocess.run(
                    [openssl, *args],
                    check=True,
                    cwd=root,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    timeout=15,
                )

            cmd(
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-days",
                "1",
                "-subj",
                "/CN=thorn-test-ca",
                "-addext",
                "basicConstraints=critical,CA:TRUE",
                "-addext",
                "keyUsage=critical,keyCertSign,cRLSign",
                "-addext",
                "subjectKeyIdentifier=hash",
                "-keyout",
                "ca.key",
                "-out",
                "ca.pem",
            )
            for name, usage in (("server", "serverAuth"), ("client", "clientAuth")):
                cmd(
                    "req",
                    "-new",
                    "-newkey",
                    "rsa:2048",
                    "-nodes",
                    "-subj",
                    "/CN=localhost",
                    "-keyout",
                    name + ".key",
                    "-out",
                    name + ".csr",
                )
                (root / "extensions").write_text(
                    "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nauthorityKeyIdentifier=keyid\nsubjectKeyIdentifier=hash\nsubjectAltName=DNS:localhost\nextendedKeyUsage="
                    + usage
                    + "\n",
                    "ascii",
                )
                cmd(
                    "x509",
                    "-req",
                    "-days",
                    "1",
                    "-in",
                    name + ".csr",
                    "-CA",
                    "ca.pem",
                    "-CAkey",
                    "ca.key",
                    "-CAcreateserial",
                    "-extfile",
                    "extensions",
                    "-out",
                    name + ".pem",
                )
            image = "sha256:" + "b" * 64

            class Benign:
                def job(self, x):
                    return {"accepted": x}

            stub = Benign()
            stub.image = image
            with http.server.HTTPServer(("127.0.0.1", 0), Endpoint) as server:
                server.judge = stub
                ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
                ctx.verify_mode = ssl.CERT_REQUIRED
                ctx.load_cert_chain(root / "server.pem", root / "server.key")
                ctx.load_verify_locations(cafile=root / "ca.pem")
                server.socket = ctx.wrap_socket(server.socket, server_side=True)
                thread = threading.Thread(target=server.serve_forever, daemon=True)
                thread.start()
                try:
                    doc = {
                        "url": "https://localhost:" + str(server.server_port) + "/v1/job",
                        "ca_file": str(root / "ca.pem"),
                        "client_cert": str(root / "client.pem"),
                        "client_key": str(root / "client.key"),
                        "dedicated_disposable_vm": True,
                    }
                    profile = root / "profile.json"
                    profile.write_text(json.dumps(doc), "ascii")
                    remote = RemoteJudge(image, profile)
                    # The stub accepts and echoes only the protocol payload and never launches it.
                    payload = {"language": "py", "source": "public stub only", "stdin": "x"}
                    self.assertEqual(remote.job(payload), {"accepted": payload})
                    from experiment import InfraError

                    with self.assertRaisesRegex(InfraError, "400"):
                        remote.job({**payload, "expected": "must not reach a worker"})
                    c = http.client.HTTPSConnection(
                        "localhost",
                        server.server_port,
                        context=ssl.create_default_context(cafile=doc["ca_file"]),
                        timeout=4,
                    )
                    try:
                        with self.assertRaises((ssl.SSLError, OSError, http.client.HTTPException)):
                            c.request("POST", "/v1/job", b"{}")
                            c.getresponse()
                    finally:
                        c.close()
                finally:
                    server.shutdown()
                    thread.join(timeout=3)


if __name__ == "__main__":
    unittest.main()
