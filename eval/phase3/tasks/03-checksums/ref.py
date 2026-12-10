import sys

for line in sys.stdin.buffer.read().split(b"\n")[:-1]:
    h = 2166136261
    a, b = 1, 0
    c = 0xFFFFFFFF
    for byte in line:
        h = ((h ^ byte) * 16777619) % 2**32
        a = (a + byte) % 65521
        b = (b + a) % 65521
        c ^= byte
        for _ in range(8):
            c = (c >> 1) ^ 0xEDB88320 if c & 1 else c >> 1
    print(f"{h:08x} {b * 65536 + a:08x} {c ^ 0xFFFFFFFF:08x}")
