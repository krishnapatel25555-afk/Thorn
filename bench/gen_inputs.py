"""Generate the test inputs for every benchmark task.

For each task directory under bench/tasks/:
  tests/1.in, tests/1.out  the hand-checked example from task.md
  tests/2.in               a medium input (correctness)
  tests/3.in               a large input (correctness and timing)

Generation is deterministic (fixed seeds), so the inputs are reproducible.
Expected outputs for 2.in and 3.in are not written here: `run.py consensus`
derives them from independent implementations that agree.
"""

from __future__ import annotations

import random
import re
import string
from fractions import Fraction
from pathlib import Path
from typing import Callable

TASKS = Path(__file__).resolve().parent / "tasks"
WORDS = ("time year people way day man thing woman life child world school state family student group "
         "country problem hand part place case week company system program question work government number "
         "night point home water room mother area money story fact month lot right study book eye job word "
         "business issue side kind head house service friend father power hour game line end member law car "
         "city community name president team minute idea kid body information back parent face others level "
         "office door health person art war history party result change morning reason research girl guy "
         "moment air teacher force education").split()


def example_blocks(task_md: str) -> tuple[str, str]:
    blocks = re.findall(r"### Example (input|output)\n```\n(.*?)```", task_md, re.S)
    found = dict(blocks)
    return found["input"], found["output"]


def lines(xs) -> str:
    return "".join(f"{x}\n" for x in xs)


# ---------------------------------------------------------------- generators
# Each generator takes (rng, size) with size in {"medium", "large"} and returns the input text.

def g01(r, s): return f"{100 if s == 'medium' else 100000}\n"
def g02(r, s): return f"{1000 if s == 'medium' else 5000000}\n"
def g04(r, s): return f"{1000 if s == 'medium' else 1000000}\n"


def g03(r, s):
    out = []
    for _ in range(200 if s == "medium" else 20000):
        ws = [r.choice(WORDS) + r.choice(["", "", "!", ",", "42"]) for _ in range(r.randint(0, 12))]
        seps = [r.choice([" ", " ", "  ", "\t", " \t "]) for _ in ws]
        out.append(r.choice(["", " ", "\t"]) + "".join(w + sp for w, sp in zip(ws, seps)).rstrip(" "))
    return lines(out)


def g05(r, s):
    out = []
    alnum = string.ascii_letters + string.digits
    for _ in range(300 if s == "medium" else 20000):
        core = "".join(r.choice(alnum + "  ,.'!-") for _ in range(r.randint(0, 40)))
        if r.random() < 0.5:  # build a palindrome with noisy punctuation and case
            half = "".join(r.choice(alnum) for _ in range(r.randint(0, 20)))
            mid = r.choice(["", r.choice(alnum)])
            raw = half + mid + half[::-1]
            core = "".join((c.swapcase() if r.random() < 0.3 else c) + r.choice(["", "", " ", ",", "'"]) for c in raw)
        out.append(core)
    return lines(out)


def g06(r, s):
    out = []
    for _ in range(200 if s == "medium" else 20000):
        out.append("".join(r.choice("aab c.Zz9") * r.randint(1, 12) for _ in range(r.randint(0, 15))))
    return lines(out)


def g07(r, s):
    n_groups = 120 if s == "medium" else 9000
    words: set[str] = set()
    for _ in range(n_groups):
        base = list("".join(r.choice(string.ascii_lowercase) for _ in range(r.randint(3, 9))))
        for _ in range(r.randint(1, 4)):
            r.shuffle(base)
            words.add("".join(base))
    ordered = sorted(words)
    r.shuffle(ordered)
    return lines(ordered)


def g08(r, s):
    pairs = {"(": ")", "[": "]", "{": "}"}

    def balanced(depth: int) -> str:
        if depth == 0 or r.random() < 0.3:
            return "".join(r.choice("ab x") for _ in range(r.randint(0, 3)))
        o = r.choice("([{")
        return o + balanced(depth - 1) + pairs[o] + balanced(depth - 1)

    out = []
    for _ in range(300 if s == "medium" else 20000):
        line = list(balanced(r.randint(1, 8)))
        if r.random() < 0.5 and line:
            i = r.randrange(len(line))
            line[i] = r.choice("()[]{}")
        out.append("".join(line))
    return lines(out)


def g09(r, s):
    k = 13 if s == "medium" else -997
    printable = string.ascii_letters + string.digits + " .,;:!?-'"
    body = ["".join(r.choice(printable) for _ in range(r.randint(0, 60))) for _ in range(100 if s == "medium" else 20000)]
    return lines([k, *body])


def to_base(n: int, b: int) -> str:
    digits = string.digits + string.ascii_lowercase
    out = ""
    while True:
        n, d = divmod(n, b)
        out = digits[d] + out
        if n == 0:
            return out


def g10(r, s):
    out = []
    for _ in range(300 if s == "medium" else 20000):
        v = r.choice([0, r.randint(0, 100), r.randint(0, 2**32), r.randint(0, 2**63 - 1)])
        f, t = r.randint(2, 36), r.randint(2, 36)
        out.append(f"{to_base(v, f)} {f} {t}")
    return lines(out)


def g11(r, s):
    rows, cols = (7, 5) if s == "medium" else (300, 300)
    grid = [" ".join(str(r.randint(-999, 999)) for _ in range(cols)) for _ in range(rows)]
    return lines([f"{rows} {cols}", *grid])


def g12(r, s):
    return lines(r.randint(1, 3999) for _ in range(100 if s == "medium" else 20000))


def text(r, n_words: int) -> str:
    out, line = [], []
    for _ in range(n_words):
        w = r.choice(WORDS[:40]) if r.random() < 0.7 else "".join(r.choice(string.ascii_letters) for _ in range(r.randint(1, 8)))
        w = w.capitalize() if r.random() < 0.1 else w
        line.append(w + r.choice(["", "", "", ",", ".", "'s", "-", "!", " 1999"]))
        if len(line) > r.randint(6, 14):
            out.append(" ".join(line))
            line = []
    out.append(" ".join(line))
    return lines(out)


def g13(r, s): return text(r, 2000 if s == "medium" else 500000)


def g14(r, s):
    regions = ["north", "south", "east", "west", "central", "coast", "valley", "metro"]
    products = ["apple", "pear", "kiwi", "plum", "fig", "date", "lime", "mango", "grape", "melon", "berry", "peach"]
    rows = ["region,product,units,price"]
    for _ in range(200 if s == "medium" else 200000):
        rows.append(f"{r.choice(regions)},{r.choice(products)},{r.randint(0, 500)},{r.randint(1, 99999) / 100:.2f}")
    return lines(rows)


def g15(r, s):
    levels = ["ERROR"] * 2 + ["WARN"] * 3 + ["INFO"] * 6 + ["DEBUG"] * 4
    errors = ["disk full", "timeout", "connection reset", "out of memory", "bad request", "permission denied",
              "checksum mismatch", "null pointer"]
    other = ["started", "stopped", "slow response", "cache miss", "user login", "user logout", "retrying"]
    out = []
    for _ in range(300 if s == "medium" else 200000):
        lvl = r.choice(levels)
        msg = r.choice(errors) if lvl == "ERROR" else r.choice(other)
        out.append(f"2024-{r.randint(1, 12):02d}-{r.randint(1, 28):02d}T{r.randint(0, 23):02d}:"
                   f"{r.randint(0, 59):02d}:{r.randint(0, 59):02d} {lvl} {msg}")
    return lines(out)


def g16(r, s):
    names = ["".join(r.choice(string.ascii_lowercase) for _ in range(r.randint(3, 7))) for _ in range(30 if s == "medium" else 200)]
    out = []
    n = 300 if s == "medium" else 100000
    for i in range(n):
        a, b = r.choice(names), r.choice(names)
        amt = r.choice([r.randint(1, 500), r.randint(-20, 0), r.randint(1, 5000)])
        op = r.choices(["open", "deposit", "withdraw", "transfer", "history", "report"], [3, 5, 5, 5, 2, 0.05])[0]
        if op == "report" or (s == "large" and i % 5000 == 4999):
            out.append("report")
        elif op == "transfer":
            out.append(f"transfer {a} {b} {amt}")
        elif op == "history":
            out.append(f"history {a}")
        else:
            out.append(f"{op} {a} {amt}")
    out.append("report")
    return lines(out)


def g17(r, s):
    names = ["".join(r.choice(string.ascii_lowercase) for _ in range(r.randint(3, 6))) for _ in range(12 if s == "medium" else 3000)]
    subjects = ["math", "art", "physics", "history", "music", "biology", "chemistry", "english"]
    rows: list[tuple[str, str, int]] = [(r.choice(names), r.choice(subjects), r.randint(0, 100))
                                        for _ in range(100 if s == "medium" else 100000)]
    # Nudge scores so that no student's average lands exactly on a half-cent tie.
    while True:
        totals: dict[str, list[int]] = {}
        for i, (name, _, score) in enumerate(rows):
            totals.setdefault(name, []).append(i)
        bad = [idx for idx in totals.values() if (Fraction(sum(rows[i][2] for i in idx) * 100, len(idx)) % 1) == Fraction(1, 2)]
        if not bad:
            break
        for idx in bad:
            name, subj, score = rows[idx[-1]]
            rows[idx[-1]] = (name, subj, score - 1 if score > 0 else score + 1)
    return lines(f"{n},{sub},{sc}" for n, sub, sc in rows)


def g18(r, s):
    def build(depth: int) -> str:
        if depth == 0 or r.random() < 0.25:
            return str(r.choice([0, 1, 2, 3, r.randint(0, 9), r.randint(0, 99), r.randint(0, 999)]))
        kind = r.random()
        if kind < 0.12:
            return "-" + build(depth - 1)
        if kind < 0.25:
            return "(" + build(depth - 1) + ")"
        sp = r.choice(["", " ", "  "])
        return build(depth - 1) + sp + r.choice("+-*/") + sp + build(depth - 1)

    def ok(e: str) -> bool:
        # Reject expressions whose intermediate values could overflow 64-bit integers.
        try:
            v = eval(e.replace("/", "//"))  # noqa: S307 - trusted, generated input
        except ZeroDivisionError:
            return True
        return abs(v) < 2**40

    out = []
    while len(out) < (100 if s == "medium" else 5000):
        e = build(r.randint(1, 7 if s == "medium" else 9))
        if ok(e):
            out.append(e)
    return lines(out)


def g19(r, s):
    g, h, w = (10, 20, 20) if s == "medium" else (100, 100, 100)
    return lines([g, *("".join("#" if r.random() < 0.3 else "." for _ in range(w)) for _ in range(h))])


def g20(r, s):
    n, m, q = (50, 150, 10) if s == "medium" else (20000, 100000, 20)
    edges = [f"{r.randint(1, n)} {r.randint(1, n)} {r.randint(0, 1000)}" for _ in range(m)]
    queries = [f"{r.randint(1, n)} {r.randint(1, n)}" for _ in range(q)]
    return lines([f"{n} {m}", *edges, q, *queries])


def g21(r, s):
    width = 40 if s == "medium" else 72
    paras = []
    for _ in range(8 if s == "medium" else 3000):
        words = [r.choice(WORDS) if r.random() < 0.95 else "x" * r.randint(30, 90) for _ in range(r.randint(1, 80))]
        body, line = [], []
        for w in words:
            line.append(w)
            if r.random() < 0.15:
                body.append(r.choice(["", " ", "\t"]) + r.choice([" ", "  "]).join(line))
                line = []
        body.append(" ".join(line))
        paras.append("\n".join(body))
    return f"{width}\n" + "".join(p + "\n" + r.choice(["\n", "\n\n", " \n"]) for p in paras)


def g22(r, s): return f"{10000 if s == 'medium' else 200000}\n"


GENERATORS: dict[str, Callable[[random.Random, str], str]] = {
    name: fn for name, fn in globals().items() if re.fullmatch(r"g\d\d", name)
}


def main() -> None:
    for task in sorted(p for p in TASKS.iterdir() if p.is_dir()):
        tests = task / "tests"
        tests.mkdir(exist_ok=True)
        ex_in, ex_out = example_blocks((task / "task.md").read_text(encoding="utf-8"))
        (tests / "1.in").write_text(ex_in, encoding="utf-8", newline="\n")
        (tests / "1.out").write_text(ex_out, encoding="utf-8", newline="\n")
        gen = GENERATORS["g" + task.name[:2]]
        for k, size in ((2, "medium"), (3, "large")):
            rng = random.Random(f"{task.name}/{size}")
            (tests / f"{k}.in").write_text(gen(rng, size), encoding="utf-8", newline="\n")
        print(f"{task.name}: " + ", ".join(f"{p.name}={p.stat().st_size}" for p in sorted(tests.glob('*.in'))))


if __name__ == "__main__":
    main()
