# The expected output of the results_deep pair, computed in Python.
import sys


def f(x, d):
    if d == 0:
        return -1 if x % 5 == 4 else x * 2
    v = f(x + 1, d - 1)
    return -1 if v < 0 else v + 1


n, d = map(int, sys.stdin.read().split())
s = 0
for i in range(n):
    r = f(i, d)
    s += 0 if r < 0 else r
print(s)
