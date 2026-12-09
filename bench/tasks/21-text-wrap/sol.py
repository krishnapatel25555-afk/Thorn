import sys


def wrap(words, width):
    lines = []
    current = ""
    for word in words:
        if not current:
            current = word
        elif len(current) + 1 + len(word) <= width:
            current += " " + word
        else:
            lines.append(current)
            current = word
    if current:
        lines.append(current)
    return lines


def main():
    first, _, rest = sys.stdin.read().partition("\n")
    width = int(first)
    paragraphs = []
    words = []
    for line in rest.split("\n"):
        if line.strip():
            words.extend(line.split())
        elif words:
            paragraphs.append("\n".join(wrap(words, width)))
            words = []
    if words:
        paragraphs.append("\n".join(wrap(words, width)))
    sys.stdout.write("\n\n".join(paragraphs) + "\n")


if __name__ == "__main__":
    main()
