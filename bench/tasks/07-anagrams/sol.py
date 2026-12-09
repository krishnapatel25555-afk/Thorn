import sys
from collections import defaultdict


def main():
    groups = defaultdict(list)
    for word in sys.stdin.read().split():
        groups[tuple(sorted(word))].append(word)
    lines = sorted(sorted(words) for words in groups.values() if len(words) > 1)
    sys.stdout.write("".join(" ".join(words) + "\n" for words in lines))


if __name__ == "__main__":
    main()
