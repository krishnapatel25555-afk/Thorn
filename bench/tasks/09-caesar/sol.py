import sys
from string import ascii_lowercase, ascii_uppercase


def main():
    first, _, rest = sys.stdin.read().partition("\n")
    k = int(first) % 26
    table = str.maketrans(
        ascii_lowercase + ascii_uppercase,
        ascii_lowercase[k:] + ascii_lowercase[:k] + ascii_uppercase[k:] + ascii_uppercase[:k],
    )
    sys.stdout.write(rest.translate(table))


if __name__ == "__main__":
    main()
