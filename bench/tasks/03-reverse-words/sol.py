import sys


def main():
    out = [" ".join(reversed(line.split())) for line in sys.stdin.read().split("\n")]
    if out and out[-1] == "":
        out.pop()
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
