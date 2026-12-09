import sys


def is_palindrome(line):
    cleaned = [c.lower() for c in line if c.isascii() and c.isalnum()]
    return cleaned == cleaned[::-1]


def main():
    out = ["yes" if is_palindrome(line) else "no" for line in sys.stdin.read().splitlines()]
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
