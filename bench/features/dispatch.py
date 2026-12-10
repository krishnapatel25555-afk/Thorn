# The expected output of the dispatch pair, computed in Python.
import sys


def ap(k, x):
    return x + 1 if k == 0 else x * 2 % 1000003 if k == 1 else x + 7


x = 1
for i in range(int(sys.stdin.read())):
    x = ap(i % 3, x)
print(x)
