"""Local regressions for ordinary Phase 3 harness errors; no external models or tokenizers."""
import contextlib
import io
import sys
import tempfile
import unittest
from pathlib import Path
from subprocess import TimeoutExpired
from unittest.mock import patch

import grade
import summarize

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "bench"))
import compare


class ReviewToolTests(unittest.TestCase):
    def test_no_jointly_solved_task_has_no_percentage(self):
        load = summarize.load
        def no_shared_success(directory, filename):
            result = load(directory, filename)
            if filename == "grades-b.json":
                # The data is complete; all v1 attempts simply failed.
                return [dict(row, passed=False) if row["spec"] == "v1" else row for row in result]
            return result
        output = io.StringIO()
        with patch.object(summarize, "load", side_effect=no_shared_success), contextlib.redirect_stdout(output):
            summarize.tokens(summarize.HERE / "results")
        self.assertEqual(output.getvalue().count("| 0 | 0.0 | 0.0 | undefined |"), 2)

    def test_timed_round_must_match_warmup(self):
        with patch.object(compare, "execute", side_effect=[(1.75, b"7\n"), (0.2, b"8\n")]):
            self.assertEqual(compare.checked_sample(Path("prog"), b"x", b"7\n", "a/v1"), 1.75)
            with self.assertRaisesRegex(SystemExit, "a/v1: output changed after warmup"):
                compare.checked_sample(Path("prog"), b"x", b"7\n", "a/v1")

    def test_expired_build_records_an_attempt_without_running_the_program(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "main.th").write_text("print(1)", encoding="utf-8")
            tests = root / "task" / "tests"
            tests.mkdir(parents=True)
            for n in (1, 2):
                (tests / f"{n}.in").touch()
            with (patch.object(grade, "TASKS", root),
                  patch.object(grade.subprocess, "run", side_effect=TimeoutExpired("build", 600)) as run,
                  patch("registry.count", return_value={"mean": 5.0})):
                result = grade.grade(root, "v1", "task")
            self.assertEqual(run.call_count, 1)
            self.assertEqual(result["tests"], [False, False])
            self.assertFalse(result["passed"])
            self.assertEqual(result["failure"], "build: over 600 seconds")
            self.assertEqual(result["tokens"], 5.0)


if __name__ == "__main__":
    unittest.main()
