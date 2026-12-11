import sys


def dist(a, b):
    prev = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        cur = [i] + [0] * len(b)
        for j, cb in enumerate(b, 1):
            cur[j] = min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (ca != cb))
        prev = cur
    return prev[-1]


def main():
    lines = sys.stdin.read().split("\n")
    out = []
    total = 0
    for line in lines[1 : int(lines[0]) + 1]:
        a, b = (w if w != "-" else "" for w in line.split())
        d = dist(a, b)
        total += d
        out.append(str(d))
    out.append(f"total {total}")
    print("\n".join(out))


main()
