import sys


def main():
    lines = sys.stdin.read().split("\n")
    k = int(lines[0])
    t = lines[1]
    out = []
    total = 0
    for p in lines[2:k + 2]:
        c = 0
        i = t.find(p)
        while i >= 0:
            c += 1
            i = t.find(p, i + 1)
        total += c
        out.append(str(c))
    out.append(f"total {total}")
    print("\n".join(out))


main()
