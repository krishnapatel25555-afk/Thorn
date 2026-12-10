"""Build the pilot's trial prompts: a fixed preamble, one spec and one task.

Usage:
    python eval/phase3/prompt.py OUT_DIR

Writes OUT_DIR/{v0,v1}-TASK.md. The specs are the ones the trials saw, checked by hash: v0 as `main`
had it when Phase 3 began, and v1 as it stood when the trials ran, frozen in specs/v1.md because
spec/thorn.md keeps changing.
"""

from __future__ import annotations

import hashlib
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
TASKS = HERE / "tasks"
V0_COMMIT = "9be90f7752a509adb08cc1a2fb8413eec9567590"
SPEC_SHA256 = {
    "v0": "639394d63e77dc5acabfe092d4205974fe046a17fd12c93a36f072a9b54ed378",
    "v1": "57dfedd6bb4496825117a39b5bda54690a8237414b3d8fc838c1ce0242139558",
}

PREAMBLE = """You are taking part in a test of how well a model learns a new programming language from its
specification alone. Below are the complete specification of the programming language Thorn and a
programming task. Write a Thorn program that solves the task.

Rules:
- Use only the specification below. You cannot compile or run your program.
- The program reads standard input and writes standard output exactly as the task says.
"""


def spec(version: str) -> str:
    if version == "v1":
        data = (HERE / "specs" / "v1.md").read_bytes()
    else:
        data = subprocess.run(["git", "-C", str(ROOT), "show", f"{V0_COMMIT}:spec/thorn.md"], check=True,
                              capture_output=True).stdout
    if hashlib.sha256(data).hexdigest() != SPEC_SHA256[version]:
        sys.exit(f"spec {version} is not the one the trials saw")
    return data.decode("utf-8")


def build(version: str, task: Path) -> str:
    return (f"{PREAMBLE}\n<specification>\n{spec(version)}</specification>\n\n"
            f"<task>\n{(task / 'task.md').read_text(encoding='utf-8')}</task>\n")


def main() -> None:
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    for task in sorted(p for p in TASKS.iterdir() if p.is_dir()):
        for version in ("v0", "v1"):
            (out / f"{version}-{task.name}.md").write_text(build(version, task), encoding="utf-8")


if __name__ == "__main__":
    main()
