# The expected output of the results pair, computed in Python.
import sys


def f(x):
    return -1 if x % 5 == 4 else x * 2


def g(x):
    v = f(x)
    return -1 if v < 0 else v + 1


s = 0
for i in range(int(sys.stdin.read())):
    r = g(i)
    s += 0 if r < 0 else r
print(s)
