"""Small regressions for the benchmark itself (run after installing bench/requirements.txt)."""
import os
import sys
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path
from unittest.mock import patch

import run

sys.path.insert(0, str(Path(__file__).resolve().parent / "tokens"))
import report


class BenchmarkTests(unittest.TestCase):
    def jelly(self, task, data):
        path, = run.tasks([task])
        result = run.execute(run.LANGS["jelly"], path, path, data)
        self.assertTrue(result.ok, result.detail)
        return run.normalise(result.stdout)

    def test_jelly_text_over_windows_command_line_limit(self):
        self.assertEqual(self.jelly("03", "red blue\n" * 4000), ("blue red\n" * 4000).rstrip())

    def test_jelly_numeric_fixture(self):
        self.assertEqual(self.jelly("01", "5\n"), "1\n2\nFizz\n4\nBuzz")

    def test_jelly_exact_rank_before_decimal_display(self):
        # Both averages display 63.00, but b's is slightly larger (1/201 vs 1/251).
        data = "a,z,63\n" * 250 + "a,z,64\n" + "b,z,63\n" * 200 + "b,z,64\n"
        self.assertEqual(self.jelly("17", data), "b 63.00\na 63.00\n---\nz a 64")

    def test_native_build_never_reuses_binaries_after_toolchain_changes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            task = root / "example"
            task.mkdir()
            source = task / "sol.cpp"
            source.write_text("fixture", encoding="utf-8")
            compiler = root / "compiler.py"
            compiler_code = (
                "from pathlib import Path; import sys; "
                "Path(sys.argv[1]).write_text(sys.argv[2] + %r, encoding='utf-8')"
            )
            compiler.write_text(compiler_code % "-one", encoding="utf-8")
            lang = run.Lang("cpp", source.name, (sys.executable, str(compiler), "{out}", "-O2"), ("{out}",))
            binary, err = run.build(lang, task)
            self.assertIsNotNone(binary, err)
            self.assertEqual(binary.read_text(encoding="utf-8"), "-O2-one")
            lang = replace(lang, build=(*lang.build[:-1], "-O0"))
            binary, err = run.build(lang, task)
            self.assertIsNotNone(binary, err)
            with self.subTest(change="optimization flags"):
                self.assertEqual(binary.read_text(encoding="utf-8"), "-O0-one")
            compiler.write_text(compiler_code % "-two", encoding="utf-8")
            binary, err = run.build(lang, task)
            self.assertIsNotNone(binary, err)
            with self.subTest(change="compiler replaced at the same path"):
                self.assertEqual(binary.read_text(encoding="utf-8"), "-O0-two")
            missing = replace(lang, build=(str(root / "missing-compiler"), *lang.build[1:]))
            with self.subTest(change="missing compiler"):
                binary, err = run.build(missing, task)
                self.assertIsNone(binary)
                self.assertIn("missing-compiler", err)

    def test_thorn_benchmark_ignores_preexisting_backend_cache(self):
        with tempfile.TemporaryDirectory() as tmp:
            task = Path(tmp)
            (task / "sol.th").touch()
            cache = task / "old-cache"
            cache.mkdir()
            (cache / "observation").write_text("old-toolchain", encoding="utf-8")
            # Stand in for `thorn build`: use the C artifact in THORN_CACHE if present.
            script = (
                "import os, sys; from pathlib import Path; "
                "obs = Path(os.environ['THORN_CACHE']) / 'observation'; "
                "Path(sys.argv[1]).write_text("
                "obs.read_text(encoding='utf-8') if obs.exists() else 'current-toolchain', encoding='utf-8')"
            )
            lang = run.Lang("th", "sol.th", (sys.executable, "-c", script, "{out}"), ("{out}",))
            with patch.dict(os.environ, {"THORN_CACHE": str(cache)}):
                binary, err = run.build(lang, task)
            self.assertIsNotNone(binary, err)
            self.assertEqual(binary.read_text(encoding="utf-8"), "current-toolchain")

    def test_token_source_normalization(self):
        self.assertEqual(report.source_text("a\r\n b\r\n\r\n"), "a\n b\n")
        self.assertNotEqual(report.source_text("a "), report.source_text("a"))
        self.assertEqual(report.source_text("a\r\n"), report.source_text("a"))

    def test_minified_control_uses_benchmark_output_rule(self):
        for text in ("a \t\r\nb \r\n\r\n", "a\n\n b\n", "", "a\x0bb\n"):
            self.assertEqual(report.compare_output(text.encode()), run.normalise(text.replace("\r\n", "\n")))


if __name__ == "__main__":
    unittest.main()
