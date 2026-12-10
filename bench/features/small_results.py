# The expected output of the small_results pair, computed in Python.
import sys


def f(x):
    return -1 if x % 5 == 4 else x * 2


def g(x):
    v = f(x)
    return -1 if v < 0 else v + 1


def h(x):
    return -1 if x % 5 == 4 else x + 1


def k(x):
    v = h(x)
    return -1 if v < 0 else v * 3 % 256


s = 0
for i in range(int(sys.stdin.read())):
    r = g(i % 1000)
    s += 0 if r < 0 else r
    q = k(i % 200)
    s += 0 if q < 0 else q
print(s)
