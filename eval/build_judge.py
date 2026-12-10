"""Build an immutable offline judge image from an allowlisted git export, not your worktree."""

import argparse
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path
from judge import Judge, docker_env

ROOT = Path(__file__).resolve().parents[1]
PINS = {
    "RUST_BASE": "rust@sha256:e90e846de4124376164ddfbaab4b0774c7bdeef5e738866295e5a90a34a307a2",
    "NODE_BASE": "node@sha256:115c0283a4266dd3efe6c0cd3841738842d8fd66fb8b4fd2eebbaee2ff7d27b8",
    "PYTHON_BASE": "python@sha256:f0fa218d5b06f9b9235024fa061cde2cb141f726de52134471053d2d9b5324a3",
}
BASE = "5e314468b35cb3e51d96510554c45de4dddf127f"


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--revision", default=BASE)
    p.add_argument("--output", type=Path, required=True)
    a = p.parse_args()
    if os.environ.get("THORN_DISPOSABLE_JUDGE") != "1" or sys.platform != "linux":
        p.error("use a disposable Linux host only")
    if not re.fullmatch("[0-9a-f]{40}", a.revision):
        p.error("exact language commit required")
    if a.output.exists():
        p.error("refusing to overwrite an existing image record")
    git = ["git", "-C", str(ROOT)]
    verified = subprocess.check_output(
        [*git, "rev-parse", "--verify", a.revision + "^{commit}"], text=True
    ).strip()
    if verified != a.revision:
        p.error("commit verification failed")
    blob = subprocess.check_output(
        [*git, "archive", "--format=tar", a.revision, "Cargo.toml", "Cargo.lock", "compiler"]
    )
    with tempfile.TemporaryDirectory() as t:
        dest = Path(t)
        with tarfile.open(fileobj=io.BytesIO(blob)) as tf:
            for member in tf:
                if member.isdir():
                    continue
                if not member.isfile():
                    raise ValueError("unexpected git archive member")
                path = (dest / member.name).resolve()
                if not path.is_relative_to(dest):
                    raise ValueError("invalid archive member")
                path.parent.mkdir(parents=True, exist_ok=True)
                with path.open("xb") as file:
                    shutil.copyfileobj(tf.extractfile(member), file)
        # No .git, model credentials, task data, starter files, answers or complete checkout in image.
        for x in ("child.py", "Dockerfile"):
            shutil.copyfile(ROOT / "eval" / "sandbox" / x, dest / x)
        (dest / "REVISION").write_text(a.revision)
        argv = [
            "docker",
            "build",
            "--platform",
            "linux/amd64",
            "--iidfile",
            str(dest / "image.id"),
        ]
        for k, v in PINS.items():
            argv += ["--build-arg", k + "=" + v]
        subprocess.run([*argv, str(dest)], check=True, timeout=1200, env=docker_env())
        image = (dest / "image.id").read_text().strip()
    info = Judge(image).preflight(a.revision)
    with a.output.open("x") as f:
        json.dump({"image": image, "inputs": PINS, **info}, f, indent=2)
        f.write("\n")
    print(json.dumps({"image": image, **info}, indent=2))


if __name__ == "__main__":
    main()
