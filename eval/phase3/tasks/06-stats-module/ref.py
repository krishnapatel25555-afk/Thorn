import sys
from collections import Counter

for line in sys.stdin.read().split("\n")[:-1]:
    xs = [int(t) for t in line.split(" ")]
    s = sorted(xs)
    n = len(s)
    med = s[n // 2] if n % 2 else (s[n // 2 - 1] + s[n // 2]) / 2
    c = Counter(xs)
    top = max(c.values())
    mode = min(v for v in c if c[v] == top)
    print(f"n={n} mean={sum(xs) / n:.2f} median={med:.2f} mode={mode}")
