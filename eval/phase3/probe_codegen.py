"""Manual bounded probes for #21: COW element copies and first checked arithmetic error.

Use trusted compiler builds: python eval/phase3/probe_codegen.py OLD_THORN NEW_THORN
--cc gcc --cc "zig cc". For the pre-fix OLD_THORN, build #22 at 9eb9c76. This
counts a specific COW copy loop, not allocations or elapsed time. A changed C
helper stops the probe rather than silently returning zero. No inference or network.
"""
import argparse
import shlex
import subprocess
import tempfile
from pathlib import Path


def command(args):
    return subprocess.run(args, check=True, timeout=120, capture_output=True, text=True)


def compile_case(thorn, source, work):
    path = work / "case.th"
    emitted = work / "case.c"
    path.write_text(source, encoding="utf-8")
    command([thorn, "emit-c", "--v1", path, "-o", emitted])
    return emitted


def build(cc, opt, c, exe):
    command([*cc, "-std=gnu11", opt, c, "-lm", "-o", exe])


def copy_counts(thorn, cc, work, expect_copy):
    loop = "for (int64_t i = 0; i < n; i++) r->data[i] = retain_int(l->data[i]);"
    finish = "    rt_finish();"
    exe = work / "prog"
    for mode in ("fold", "loop"):
        counts = []
        for n in (32, 64, 128):
            body = (f"xs=range({n}).fold([]){{a,x->add(a,x)}}" if mode == "fold"
                    else f"xs=[]\nfor x in range({n}):xs=add(xs,x)")
            c = compile_case(thorn, f"add(a,x)=\n a.push(x)\n a\n{body}\nprint(xs.len,xs[-1])\n", work)
            raw = c.read_text(encoding="utf-8")
            if raw.count(loop) != 1 or raw.count(finish) != 1:
                raise ValueError("cannot locate exactly one integer-list COW loop and exit")
            probe = raw.replace(loop, "copied += (unsigned long long)n; " + loop)
            probe = probe.replace(finish, '    fprintf(stderr, "%llu\\n", copied);\n' + finish)
            c.write_text("static unsigned long long copied;\n" + probe, encoding="utf-8")
            build(cc, "-O2", c, exe)
            p = command([exe])
            expected = n * (n - 1) // 2 if expect_copy and mode == "fold" else 0
            if p.stdout != f"{n} {n-1}\n" or int(p.stderr) != expected:
                raise ValueError((mode, n, p.stdout, p.stderr, expected))
            counts.append(expected)
        print(f"{'before' if expect_copy else 'after'} {mode}: {counts}")


def first_error(thorn, cc, work):
    exe = work / "prog"
    passed = 0
    for args in ("pair(L,R)", "[L,R]"):
        for left, right in (("//", "%"), ("%", "//")):
            args_th = args.replace("L", f"\n  12{left}z").replace("R", f"\n  7{right}z")
            c = compile_case(thorn, f'pair(a,b)=a+b\nz=int("0")\nprint({args_th})\n', work)
            for opt in ("-O0", "-O2"):
                build(cc, opt, c, exe)
                p = subprocess.run([exe], timeout=30, capture_output=True, text=True)
                if p.returncode != 101 or not (":4:" in p.stderr or "line 4" in p.stderr):
                    raise ValueError((args_th, opt, p.returncode, p.stderr))
                passed += 1
    print(f"{' '.join(cc)}: left source line in {passed}/{passed} cases")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--cc", action="append", help="one or more GCC-compatible C compilers")
    args = parser.parse_args()
    compilers = [shlex.split(cc) for cc in (args.cc or ["cc"])]
    with tempfile.TemporaryDirectory(prefix="thorn-codegen-review-") as temp:
        work = Path(temp)
        copy_counts(args.baseline.resolve(), compilers[0], work, expect_copy=True)
        copy_counts(args.candidate.resolve(), compilers[0], work, expect_copy=False)
        for cc in compilers:
            first_error(args.candidate.resolve(), cc, work)
