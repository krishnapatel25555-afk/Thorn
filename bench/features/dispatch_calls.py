# The expected output of the dispatch_calls pair, computed in Python.
import sys


def ap(k, x):
    return x + 1 if k == 0 else x * 2 % 1000003 if k == 1 else x + 7


s = 0
for i in range(int(sys.stdin.read())):
    s += ap(i % 3, i)
print(s)
