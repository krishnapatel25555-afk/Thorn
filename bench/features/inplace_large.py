# The expected output of the inplace_large pair, computed in Python.
import sys


def add(xs, v):
    xs.append(v)
    return xs


t = 0
for r in range(int(sys.stdin.read())):
    xs = []
    for i in range(1000):
        xs = add(xs, i)
    t += xs[r % 1000]
print(t)
