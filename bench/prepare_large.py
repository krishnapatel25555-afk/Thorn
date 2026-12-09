"""Restore the pinned Phase 1 large benchmark fixtures."""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import random
import urllib.request
import zipfile
from pathlib import Path

from gen_inputs import GENERATORS, TASKS

ROOT = TASKS.parent.parent
MANIFEST = ROOT / "bench" / "large-fixtures.json"
URL = ("https://github.com/skylarryan212-maker/Thorn/releases/download/"
       "phase-1-fixtures-v1/thorn-phase1-large-outputs.zip")


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def prepare(archive: bytes) -> int:
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    if manifest["schema"] != 1 or sha256(archive) != manifest["archive_sha256"]:
        raise ValueError("large output archive does not match the pinned checksum")
    tasks = sorted(p for p in TASKS.iterdir() if p.is_dir())
    paths = {p.name: f"bench/tasks/{p.name}/tests/3" for p in tasks}
    outputs = {p + ".out" for p in paths.values()}
    inputs = {p + ".in" for p in paths.values()}
    if set(manifest["files"]) != inputs | outputs:
        raise ValueError("large fixture manifest does not match the task list")
    with zipfile.ZipFile(io.BytesIO(archive)) as z:
        if sorted(z.namelist()) != sorted(outputs):
            raise ValueError("unexpected archive contents")
        files = {p: z.read(p) for p in outputs}
    for task, path in paths.items():
        files[path + ".in"] = GENERATORS["g" + task[:2]](
            random.Random(f"{task}/large"), "large"
        ).encode("utf-8")
    # Validate the entire set before writing anything.
    for path, data in files.items():
        if sha256(data) != manifest["files"][path]:
            raise ValueError(f"{path} does not match the pinned checksum")
    for path, data in sorted(files.items()):
        dest = ROOT / path
        if dest.exists() and dest.read_bytes() != data:
            raise ValueError(f"refusing to overwrite a different local fixture: {path}")
    for path, data in sorted(files.items()):
        dest = ROOT / path
        if not dest.exists():
            dest.write_bytes(data)
    return len(files)


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--archive", type=Path, help="use an already downloaded output archive")
    args = p.parse_args()
    try:
        if args.archive:
            raw = args.archive.read_bytes()
        else:
            with urllib.request.urlopen(URL, timeout=60) as result:
                raw = result.read(4 * 1024 * 1024 + 1)
            if len(raw) > 4 * 1024 * 1024:
                raise ValueError("large output archive exceeds expected size")
        print(f"Verified {prepare(raw)} large benchmark files.")
    except (OSError, ValueError, zipfile.BadZipFile) as exc:
        p.exit(1, f"Cannot prepare large fixtures: {exc}\n")


if __name__ == "__main__":
    main()
