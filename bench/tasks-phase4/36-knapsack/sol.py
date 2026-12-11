import sys


def main():
    data = sys.stdin.buffer.read().split()
    n, cap = int(data[0]), int(data[1])
    d = [0] * (cap + 1)
    for i in range(n):
        w, v = int(data[2 + 2 * i]), int(data[3 + 2 * i])
        # Every d[c - w] on the right is read before the assignment: each item is used once.
        d[w:] = map(max, d[w:], [x + v for x in d[:cap - w + 1]])
    print(f"best {d[cap]}\nsum {sum(d)}")


main()
