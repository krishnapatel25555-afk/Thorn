"""Only invented dev prompts. Verify split capture and grade; no network, real model or execution."""

import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
import local_pilot as pilot
import run
from adapters import Model
from experiment import canonical, sha
from test_eval import config, fake_transport
from test_pipeline import InventedCorpus, InventedJudge


class LocalPilotTests(unittest.TestCase):
    def test_cli_capture_and_independent_grade(self):
        def execute(*argv):
            with patch.object(sys, "argv", ["local_pilot.py", *map(str, argv)]):
                pilot.main()

        with tempfile.TemporaryDirectory() as d, contextlib.ExitStack() as ctx:
            root = Path(d)
            pack = InventedCorpus()
            pack.root = root / "invented"
            pack.root.mkdir()
            ctx.enter_context(patch.object(pilot, "Corpus", return_value=pack))
            ctx.enter_context(
                patch.object(
                    run,
                    "git",
                    side_effect=lambda *a: (
                        b"toy spec"
                        if a[0] == "show"
                        else b""
                        if a[0] == "status"
                        else b"toy harness"
                    ),
                )
            )
            ctx.enter_context(patch("os.fsync"))
            ctx.enter_context(
                patch.object(
                    pilot,
                    "owned_server",
                    side_effect=lambda *_: contextlib.nullcontext({"test_fixture": True}),
                )
            )
            ctx.enter_context(contextlib.redirect_stdout(io.StringIO()))
            ctx.enter_context(patch.object(pilot, "RemoteJudge", return_value=InventedJudge()))
            ctx.enter_context(patch("headroom.check", return_value=[]))
            calls = []

            def transport(path, body):
                raw = fake_transport(path, body)
                if path == "/chat/completions":
                    calls.append(path)
                    raw["id"] = "pilot-toy-" + str(len(calls))
                return raw

            ctx.enter_context(
                patch.object(
                    pilot,
                    "Model",
                    side_effect=lambda c, p, **kw: Model(c, p, transport=transport, **kw),
                )
            )
            b = root / "bundle"
            execute("export", "--corpus", pack.root, "--out", b)
            self.assertNotIn(b"independent hidden sentinel", b.read_bytes())
            weights = root / "toy.gguf"
            weights.write_bytes(b"toy weights")
            engine = root / "toy.exe-archive"
            engine.write_bytes(b"fixture")
            cfg = config()["models"][2]
            cfg.update(
                sampling={"temperature": 0.4, "top_p": 0.95, "top_k": 40},
                engine_sha256=pilot.file_sha(engine),
                weight_manifest_sha256=sha(canonical({weights.name: pilot.file_sha(weights)})),
            )
            model = root / "model"
            model.write_bytes(canonical(cfg))
            en = sha(canonical(cfg))
            args = [
                "capture",
                "--bundle",
                b,
                "--bundle-sha256",
                sha(canonical(json.loads(b.read_bytes()))),
                "--model",
                model,
                "--enrollment-sha256",
                en,
                "--server-binary",
                "test-only",
                "--engine-archive",
                engine,
                "--weights",
                weights,
                "--out",
                root / "capture",
            ]
            execute(*args)
            self.assertEqual(len(calls), 5)
            with self.assertRaises(FileExistsError):
                execute(*args)
            execute(
                "grade",
                "--corpus",
                pack.root,
                "--capture",
                root / "capture",
                "--judge-connection",
                "synthetic",
                "--image",
                "fake",
                "--enrollment-sha256",
                en,
                "--out",
                root / "grades",
            )
            self.assertEqual(len(calls), 5)
            self.assertTrue(
                all(r["ok"] for r in json.loads((root / "grades").read_bytes())["grades"].values())
            )
            last = root / "capture" / "cpp.answer.json"
            raw = json.loads(last.read_bytes())
            raw["text"] = "mismatched public test object"
            last.write_bytes(canonical(raw))
            with patch.object(pilot, "RemoteJudge") as judge:
                with self.assertRaisesRegex(ValueError, "native evidence"):
                    execute(
                        "grade",
                        "--corpus",
                        pack.root,
                        "--capture",
                        root / "capture",
                        "--judge-connection",
                        "synthetic",
                        "--image",
                        "fake",
                        "--enrollment-sha256",
                        en,
                        "--out",
                        root / "rejected",
                    )
                judge.assert_not_called()


if __name__ == "__main__":
    unittest.main()
