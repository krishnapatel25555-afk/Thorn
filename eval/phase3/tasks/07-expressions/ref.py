import sys


class Fail(Exception):
    pass


def evaluate(s):
    pos = 0

    def peek():
        nonlocal pos
        while pos < len(s) and s[pos] == " ":
            pos += 1
        return s[pos] if pos < len(s) else None

    def bad():
        c = peek()
        raise Fail("unexpected end" if c is None else f"unexpected '{c}' at {pos + 1}")

    def factor():
        nonlocal pos
        c = peek()
        if c is not None and c.isdigit():
            start = pos
            while pos < len(s) and s[pos].isdigit():
                pos += 1
            return int(s[start:pos])
        if c == "-":
            pos += 1
            return -factor()
        if c == "(":
            pos += 1
            v = expr()
            if peek() != ")":
                bad()
            pos += 1
            return v
        bad()

    def term():
        nonlocal pos
        v = factor()
        while peek() in ("*", "/"):
            op = s[pos]
            pos += 1
            r = factor()
            if op == "*":
                v *= r
            elif r == 0:
                raise Fail("division by zero")
            else:
                v //= r
        return v

    def expr():
        nonlocal pos
        v = term()
        while peek() in ("+", "-"):
            op = s[pos]
            pos += 1
            v = v + term() if op == "+" else v - term()
        return v

    try:
        v = expr()
        if peek() is not None:
            bad()
        return str(v)
    except Fail as e:
        return f"error: {e}"


for line in sys.stdin.read().split("\n")[:-1]:
    print(evaluate(line))
