# The expected output of the wrapping pair: 32-bit FNV-1a, computed in Python.
import sys

n = int(sys.stdin.read())
bs = [i * 7919 % 251 for i in range(100000)]
h = 2166136261
for _ in range(n):
    for b in bs:
        h = ((h ^ b) * 16777619) & 0xFFFFFFFF
print(h)
