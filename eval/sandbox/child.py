"""OCI image entrypoint only: not a security boundary by itself. No host fallback."""

import base64
import json
import os
import resource
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

CAP = 65536


def launch(argv, data, compile=False):
    cpu = 15 if compile else 2

    def limits():
        # The supervisor, protected output FDs and verdict boundary use UID 0. The compiler
        # and application never retain any capability or share the supervisor's UID.
        os.setgroups([])
        os.setgid(65534)
        os.setuid(65534)
        if os.getuid() != 65534 or os.geteuid() != 65534 or os.getgid() != 65534:
            raise RuntimeError("cannot drop judge supervisor credentials")
        resource.setrlimit(resource.RLIMIT_CPU, (cpu, cpu + 1))
        resource.setrlimit(
            resource.RLIMIT_FSIZE, ((32 * 1024 * 1024,) * 2) if compile else ((CAP + 1,) * 2)
        )
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))

    with tempfile.TemporaryFile(dir="/work") as out, tempfile.TemporaryFile(dir="/work") as err:
        start = time.monotonic()
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        proc = subprocess.Popen(
            argv,
            stdin=subprocess.PIPE,
            stdout=out,
            stderr=err,
            start_new_session=True,
            preexec_fn=limits,
        )
        try:
            try:
                proc.communicate(data, timeout=20 if compile else 4)
            except subprocess.TimeoutExpired:
                return {
                    "status": "timeout",
                    "detail": "Compilation timed out." if compile else "Program timed out.",
                }
            if out.tell() > CAP or err.tell() > CAP or proc.returncode == -signal.SIGXFSZ:
                return {"status": "output_limit", "detail": "Output exceeded the byte limit."}
            err.seek(0)
            out.seek(0)
            if proc.returncode in (-signal.SIGXCPU,):
                return {"status": "timeout", "detail": "CPU allowance exhausted."}
            if proc.returncode:
                return {
                    "status": "compile" if compile else "runtime",
                    "detail": "exit "
                    + str(proc.returncode)
                    + ": "
                    + err.read(3000).decode("utf-8", "replace"),
                }
            after = resource.getrusage(resource.RUSAGE_CHILDREN)
            return {
                "status": "ok",
                "out": base64.b64encode(out.read(CAP)).decode("ascii"),
                "wall_s": time.monotonic() - start,
                "cpu_s": after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime,
            }
        finally:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.wait()


def main():
    if os.getuid() != 0 or os.getcwd() != "/work" or not Path("/opt/THORN_REVISION").exists():
        raise SystemExit("use the disposable OCI runner")
    raw = sys.stdin.buffer.read(512 * 1024 + 1)
    if len(raw) > 512 * 1024:
        raise SystemExit("overlong job framing")
    doc = json.loads(raw)
    if doc == {"probe": True}:
        tools = {
            "py": ["python3", "--version"],
            "js": ["node", "--version"],
            "rs": ["rustc", "--version"],
            "cpp": ["g++", "--version"],
            "c": ["gcc", "--version"],
            "th": ["thorn", "version"],
        }
        return {
            "profile": "separate-uid-opt2-v2",
            "language_revision": Path("/opt/THORN_REVISION").read_text().strip(),
            "tools": {
                k: subprocess.check_output(v, timeout=4, text=True).splitlines()[0]
                for k, v in tools.items()
            },
        }
    lang = doc["language"]
    source = doc["source"]
    inp = doc["stdin"]
    if (
        lang not in ("th", "py", "js", "rs", "cpp")
        or len(source.encode()) > 131072
        or len(inp.encode()) > 131072
    ):
        raise SystemExit("invalid payload")
    src = "main." + lang
    Path(src).write_text(source, encoding="utf-8")
    os.chmod(src, 0o444)
    compile = {
        "th": ["thorn", "build", src, "-o", "/work/prog"],
        "rs": ["rustc", "--edition=2021", "-C", "opt-level=2", src, "-o", "/work/prog"],
        "cpp": ["g++", "-std=c++17", "-O2", src, "-o", "/work/prog"],
        "js": ["node", "--check", src],
        "py": ["python3", "-I", "-m", "py_compile", src],
    }[lang]
    compiled = launch(compile, b"", compile=True)
    if compiled["status"] != "ok":
        return compiled
    argv = {"py": ["python3", "-I", src], "js": ["node", src]}.get(lang, ["/work/prog"])
    result = launch(argv, inp.encode())
    result.update({"compile_wall_s": compiled["wall_s"], "compile_cpu_s": compiled["cpu_s"]})
    return result


if __name__ == "__main__":
    print(json.dumps(main()))
