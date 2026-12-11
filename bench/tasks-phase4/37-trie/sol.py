import sys


def main():
    data = sys.stdin.buffer.read().split()
    n, q = int(data[0]), int(data[1])
    # A trie in flat lists: nx[v * 26 + c] is the child of node v for letter c (0: none).
    nx = [0] * 26
    ct = [0]
    for w in data[2:2 + n]:
        v = 0
        for c in w:
            i = v * 26 + c - 97
            u = nx[i]
            if u == 0:
                u = len(ct)
                nx[i] = u
                ct.append(0)
                nx.extend([0] * 26)
            v = u
            ct[v] += 1
    total = top = none = 0
    for p in data[2 + n:2 + n + q]:
        v = 0
        for c in p:
            v = nx[v * 26 + c - 97]
            if v == 0:
                break
        r = ct[v] if v else 0
        total += r
        top = max(top, r)
        none += r == 0
    print(f"total {total}\nmax {top}\nnone {none}")


main()
