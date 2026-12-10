# The expected output of the parse pair, computed in Python.
import sys

ws = [f"x{i}" if i % 7 == 0 else str(i) for i in range(1000)]
s = 0
for _ in range(int(sys.stdin.read())):
    for w in ws:
        s += int(w) if w.isdigit() else 0
print(s)
