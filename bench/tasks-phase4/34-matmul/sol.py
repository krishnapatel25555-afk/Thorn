import sys


def main():
    data = sys.stdin.read().split("\n")
    n = int(data[0])
    a = [list(map(int, row.split())) for row in data[1:n + 1]]
    b = [list(map(int, row.split())) for row in data[n + 1:2 * n + 1]]
    c = []
    for i in range(n):
        r = [0] * n
        for k, x in enumerate(a[i]):
            if x:
                r = [rj + x * bj for rj, bj in zip(r, b[k])]
        c.append(r)
    print(f"trace {sum(c[i][i] for i in range(n))}")
    print(f"sum {sum(map(sum, c))}")
    print("row " + " ".join(map(str, c[0][:10])))


main()
