import sys

DIGITS = "0123456789abcdefghijklmnopqrstuvwxyz"


def to_base(value, base):
    if value == 0:
        return "0"
    digits = []
    while value:
        value, remainder = divmod(value, base)
        digits.append(DIGITS[remainder])
    return "".join(reversed(digits))


def main():
    out = []
    for line in sys.stdin.read().splitlines():
        value, source, target = line.split()
        out.append(to_base(int(value, int(source)), int(target)))
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
