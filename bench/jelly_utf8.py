"""Run the pinned Jelly interpreter with UTF-8 output on every platform.

Normal mode takes the same arguments as python -m jelly. The benchmark's
--fixture mode takes a UTF-8 Jelly file and fixture bytes on stdin. This avoids
OS command-line limits and never evaluates fixture text as Python.
"""
from __future__ import annotations

import io
import locale
import re
import runpy
import sys


def main() -> None:
    # Upstream selects the output code page when the module is first imported.
    locale.getdefaultlocale = lambda *args, **kwargs: ("en_US", "UTF-8")
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    argv = sys.argv[1:]
    if argv[:1] == ["--fixture"]:
        if len(argv) != 2:
            raise SystemExit("usage: jelly_utf8.py --fixture PROGRAM < INPUT")
        import jelly

        data = sys.stdin.buffer.read()
        source = data.decode("utf-8")
        # All benchmark task signatures are either a single decimal integer
        # or raw text. Preserve whitespace in text and expose the same bytes on
        # stdin for programs that use Jelly's read primitive instead of argv.
        value = int(source) if re.fullmatch(r"\s*[+-]?[0-9]+\s*", source) else jelly.jellify(source, True)
        sys.stdin = io.TextIOWrapper(io.BytesIO(data), encoding="utf-8")
        # Entrust file decoding, character aliases and execution to upstream;
        # replace only its conversion of the single placeholder argument.
        jelly.try_eval = lambda _: value
        argv = ["fu", argv[1], "fixture"]
    sys.argv = ["jelly", *argv]
    runpy.run_module("jelly", run_name="__main__", alter_sys=True)


if __name__ == "__main__":
    main()
