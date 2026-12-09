import sys
from itertools import groupby


def encode(line):
    return "".join(f"{char}{len(list(run))}" for char, run in groupby(line))


def main():
    out = [encode(line) for line in sys.stdin.read().split("\n")]
    if out and out[-1] == "":
        out.pop()
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
