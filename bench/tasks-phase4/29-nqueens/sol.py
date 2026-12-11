import sys


def solve(full, cols, d1, d2):
    if cols == full:
        return 1
    count = 0
    free = full & ~(cols | d1 | d2)
    while free:
        bit = free & -free
        free ^= bit
        count += solve(full, cols | bit, ((d1 | bit) << 1) & full, (d2 | bit) >> 1)
    return count


def main():
    data = sys.stdin.read().split()
    k = int(data[0])
    out = []
    total = 0
    for x in data[1:k + 1]:
        c = solve((1 << int(x)) - 1, 0, 0, 0)
        total += c
        out.append(str(c))
    out.append(f"total {total}")
    print("\n".join(out))


main()
