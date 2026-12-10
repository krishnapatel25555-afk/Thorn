"""Replay bounded Phase 3 follow-up checks. No external packages, network, or model submissions.

Usage: cargo build --release --locked && python eval/phase3/check_followup.py target/release/thorn
Only short, ordinary programs whose expected results are computed here are executed.
"""
import argparse
import json
import os
import random
import subprocess
import tempfile
from pathlib import Path


def check_examples(thorn: Path, work: Path, env: dict[str, str]) -> None:
    source = [
        "readnum(s):int!str=int(s)?",
        "times(x)=x*3",
        "add(x,y)=x+y",
        "twice_read(s):int!str=2*readnum(s)?",
        "apply(f:int->int,x)=f(x)",
        "ops:[int->int]=[{_*2},{_+3}]",
        "one(x:u8)=x",
    ]
    expected = []

    def example(expr: str, answer: str) -> None:
        source.append(f"print({expr})")
        expected.append(answer)

    for n in [-8, -4, -1, 0, 1, 4, 9, 23, 99, 127, 320, 678]:
        for fmt in ["04d", ">6d", "+d", "x", "X", "o", "b"]:
            example(f'"{{int("{n}")??3:{fmt}}}"', format(n, fmt))
    for n in [-11, 0, 9, 13, 27]:
        for d in [1, 2, 3, 5]:
            example(f"{n}//{d},{n}%{d}", f"{n // d} {n % d}")
    for t in ["-3", "0", "11", "foo", "none", "25"]:
        for default in [3, 17]:
            example(f'readnum("{t}")??{default}', str(int(t) if t.lstrip("-").isdigit() else default))
    rng = random.Random(2103)
    for _ in range(30):
        vals = [rng.randrange(-12, 18) for _ in range(rng.randrange(1, 10))]
        example(f"{vals}.map(times).fold(0,add)", str(sum(vals) * 3))
    for n in [0, 1, 2, 83, 125, 255]:
        example(f"u8({n})+%u8(3),u8({n})*%u8(2)", f"{(n + 3) % 256} {(n * 2) % 256}")
    for n in [1.0, 1.25, -0.25, 2.5, 12.375]:
        for fmt in [".0f", ".2f", "8.3f", "+.3e"]:
            example(f'"{{{n}:{fmt}}}"', format(n, fmt))

    # Use independently computed answers for successful/error results in a collection,
    # higher-order calls, and small signed/unsigned numeric conversions and bit patterns.
    for i in range(48):
        n, pick = rng.randrange(-30, 31), rng.randrange(2)
        word = str(n) if i % 3 else "not_a_number"
        as_number = i % 3 != 0
        example(f'twice_read("{word}")??-99', str(2 * n if as_number else -99))
        example(f'[readnum("{word}"),readnum("7")][{pick}]??-1',
                str(7 if pick else n if as_number else -1))
        example(f'apply(ops[{pick}],{n})', str(n + 3 if pick else 2 * n))
        byte, mask = rng.randrange(256), rng.randrange(32)
        example(f'one({byte})^u8({mask}),i16({n})*i16(3)', f"{byte ^ mask} {n * 3}")

    def invoke(cmd: str, *flags: str) -> subprocess.CompletedProcess:
        return subprocess.run([str(thorn), cmd, "--v1", *flags, "main.th"], cwd=work, env=env,
                              capture_output=True, encoding="utf-8", timeout=60)

    def run(text: str, expected_lines: list[str]) -> None:
        (work / "main.th").write_text(text, encoding="utf-8")
        result = invoke("run")
        result.check_returncode()
        if result.stdout.splitlines() != expected_lines:
            raise ValueError(f"native stdout differs; source:\n{text}\nstdout:\n{result.stdout}")

    run("\n".join(source) + "\n", expected)
    print(f"{len(expected)} native output lines matched independent expected values")

    lib = work / "lib"
    lib.mkdir()
    (lib / "core.th").write_text("type Box(v:int)\nvalue(b:Box)=b.v\nmake(i)=Box(i)\n", encoding="utf-8")
    for name, delta in [("left", "-1"), ("right", "+1")]:
        (work / f"{name}.th").write_text(f"use lib.core as c\nget(i)=c.make(i{delta})\n", encoding="utf-8")
    for first, second in [("left", "right"), ("right", "left")]:
        for alias in ["c", "cell"]:
            run(f"use {first}\nuse {second}\nuse lib.core as {alias}\n"
                f"print(left.get(5).value,right.get(5).value,{alias}.make(10).value)\n", ["4 6 10"])
    print("4 diamond-import/alias combinations passed")

    failures = {"THORN_PARSE": ["x=1+", "print(1 2)", "x=(4+3"],
                "THORN_TYPE": ["x:bool=3", "print(unknown_name)", "x:u8=300", "print(1.foo)", 'print("{3:q}")']}
    for code, programs in failures.items():
        for text in programs:
            (work / "main.th").write_text(text + "\n", encoding="utf-8")
            res = invoke("check", "--diagnostic-format", "json")
            diags = json.loads(res.stdout)["diagnostics"]
            if res.returncode != 1 or len(diags) != 1 or diags[0]["code"] != code or diags[0]["path"] != "main.th":
                raise ValueError(f"wrong diagnostic for {text!r}: {res.returncode}, {diags}")
    print("8 ordinary rejected programs gave the expected diagnostic class and source file")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("thorn", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="thorn-review-") as folder:
        work = Path(folder)
        check_examples(args.thorn.resolve(), work, {**os.environ, "THORN_CACHE": str(work / "cache")})
