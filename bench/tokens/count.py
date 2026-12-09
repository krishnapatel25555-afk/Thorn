"""Count LLM tokens in source files across all registered tokenizers.

Usage:
    python bench/tokens/count.py FILE_OR_DIR [...] [--json]

Directories are walked recursively. Output is one row per file plus a total.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from registry import KEYS, count  # noqa: E402


def read_source(path: Path) -> str:
    # Normalise line endings so Windows checkouts measure the same as Linux ones.
    return path.read_text(encoding="utf-8").replace("\r\n", "\n")


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("paths", nargs="+", type=Path)
    ap.add_argument("--json", action="store_true", help="emit JSON instead of a table")
    args = ap.parse_args()

    files = sorted(f for p in args.paths for f in ([p] if p.is_file() else p.rglob("*")) if f.is_file())
    rows = {str(f): count(read_source(f)) | {"chars": len(read_source(f))} for f in files}
    cols = ["chars", *KEYS, "mean"]
    total = {c: round(sum(r[c] for r in rows.values()), 2) for c in cols}

    if args.json:
        print(json.dumps({"files": rows, "total": total}, indent=2))
        return
    width = max([len(f) for f in rows] + [5])
    print(f"{'file':<{width}} " + " ".join(f"{c:>10}" for c in cols))
    for f, r in rows.items():
        print(f"{f:<{width}} " + " ".join(f"{r[c]:>10}" for c in cols))
    print(f"{'TOTAL':<{width}} " + " ".join(f"{total[c]:>10}" for c in cols))


if __name__ == "__main__":
    main()
