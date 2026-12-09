import re
import sys

TOKEN = re.compile(r"\d+|[-+*/()]")


def divide(a, b):
    quotient = abs(a) // abs(b)
    return quotient if (a < 0) == (b < 0) else -quotient


def combine(op, left, right):
    text = f"({op} {left[0]} {right[0]})"
    a, b = left[1], right[1]
    if a is None or b is None:
        return text, None
    if op == "+":
        return text, a + b
    if op == "-":
        return text, a - b
    if op == "*":
        return text, a * b
    return text, (None if b == 0 else divide(a, b))


class Parser:
    def __init__(self, line):
        self.tokens = TOKEN.findall(line)
        self.pos = 0

    def peek(self):
        return self.tokens[self.pos] if self.pos < len(self.tokens) else None

    def next(self):
        token = self.tokens[self.pos]
        self.pos += 1
        return token

    def binary(self, operators, operand):
        left = operand()
        while self.peek() in operators:
            op = self.next()
            left = combine(op, left, operand())
        return left

    def expression(self):
        return self.binary(("+", "-"), self.term)

    def term(self):
        return self.binary(("*", "/"), self.unary)

    def unary(self):
        if self.peek() == "-":
            self.next()
            text, value = self.unary()
            return f"(neg {text})", None if value is None else -value
        return self.primary()

    def primary(self):
        token = self.next()
        if token == "(":
            result = self.expression()
            self.next()
            return result
        return token, int(token)


def main():
    out = []
    for line in sys.stdin.read().splitlines():
        text, value = Parser(line).expression()
        out.append(f"{text} = {'error' if value is None else value}")
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
