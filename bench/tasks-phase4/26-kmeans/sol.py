import sys


def main():
    data = sys.stdin.read().split()
    n, k, t = int(data[0]), int(data[1]), int(data[2])
    xs = [float(v) for v in data[3 : 3 + 2 * n : 2]]
    ys = [float(v) for v in data[4 : 4 + 2 * n : 2]]
    cx, cy = xs[:k], ys[:k]
    for _ in range(t):
        sx, sy, cnt = [0.0] * k, [0.0] * k, [0] * k
        sse = 0.0
        for x, y in zip(xs, ys):
            best, bd = 0, (x - cx[0]) * (x - cx[0]) + (y - cy[0]) * (y - cy[0])
            for c in range(1, k):
                d = (x - cx[c]) * (x - cx[c]) + (y - cy[c]) * (y - cy[c])
                if d < bd:
                    best, bd = c, d
            sx[best] += x
            sy[best] += y
            cnt[best] += 1
            sse += bd
        for c in range(k):
            if cnt[c]:
                cx[c] = sx[c] / cnt[c]
                cy[c] = sy[c] / cnt[c]
    out = [f"{cx[c]:.3f} {cy[c]:.3f} {cnt[c]}" for c in range(k)]
    out.append(f"sse {sse:.3f}")
    print("\n".join(out))


main()
