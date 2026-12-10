import sys


def run(line):
    st = []
    for t in line.split(" "):
        if t in ("+", "-", "*", "/", "%", "max", "min"):
            if len(st) < 2:
                return "error: stack underflow"
            b, a = st.pop(), st.pop()
            if t in "/%" and b == 0:
                return "error: division by zero"
            st.append({"+": a + b, "-": a - b, "*": a * b, "/": a // b if b else 0, "%": a % b if b else 0,
                       "max": max(a, b), "min": min(a, b)}[t])
        elif t in ("neg", "dup"):
            if not st:
                return "error: stack underflow"
            st.append(-st.pop() if t == "neg" else st[-1])
        elif t == "swap":
            if len(st) < 2:
                return "error: stack underflow"
            st[-1], st[-2] = st[-2], st[-1]
        else:
            d = t[1:] if t.startswith("-") else t
            if not (d.isascii() and d.isdigit()):
                return f"error: unknown token '{t}'"
            st.append(int(t))
    return str(st[0]) if len(st) == 1 else f"error: {len(st)} values left"


for line in sys.stdin.read().split("\n")[:-1]:
    if line:
        print(run(line))
