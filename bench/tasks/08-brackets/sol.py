import sys

PAIRS = {")": "(", "]": "[", "}": "{"}


def is_balanced(line):
    stack = []
    for char in line:
        if char in "([{":
            stack.append(char)
        elif char in PAIRS:
            if not stack or stack.pop() != PAIRS[char]:
                return False
    return not stack


def main():
    out = ["balanced" if is_balanced(line) else "unbalanced" for line in sys.stdin.read().splitlines()]
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
