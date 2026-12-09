import re
import sys
from collections import Counter


def main():
    words = re.findall(r"[a-z]+", sys.stdin.read().lower())
    ranked = sorted(Counter(words).items(), key=lambda item: (-item[1], item[0]))
    sys.stdout.write("".join(f"{word} {count}\n" for word, count in ranked[:10]))


if __name__ == "__main__":
    main()
