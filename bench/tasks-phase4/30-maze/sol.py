import sys
from collections import deque


def main():
    data = sys.stdin.buffer.read().split(b"\n")
    h, w = map(int, data[0].split())
    g = b"".join(data[1:h + 1])
    dist = [-1] * (h * w)
    s = g.index(b"S")
    dist[s] = 0
    q = deque([s])
    wall = ord("#")
    reach = 0
    while q:
        v = q.popleft()
        reach += 1
        y, x = divmod(v, w)
        d = dist[v] + 1
        for n, ok in ((v - w, y > 0), (v + w, y < h - 1), (v - 1, x > 0), (v + 1, x < w - 1)):
            if ok and dist[n] < 0 and g[n] != wall:
                dist[n] = d
                q.append(n)
    out = [str(dist[i]) for i, c in enumerate(g) if c == ord("T")]
    out.append(f"reachable {reach}")
    print("\n".join(out))


main()
