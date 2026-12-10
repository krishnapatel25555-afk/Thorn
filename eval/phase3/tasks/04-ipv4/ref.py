import sys


def dotted(v):
    return ".".join(str(v >> s & 255) for s in (24, 16, 8, 0))


def run(line):
    if "/" not in line:
        return "error: missing prefix"
    addr, pre = line.split("/", 1)
    parts = addr.split(".")
    ok = len(parts) == 4 and all(p.isascii() and p.isdigit() and int(p) <= 255 for p in parts)
    if not ok:
        return f"error: bad address '{addr}'"
    if not (pre.isascii() and pre.isdigit() and int(pre) <= 32):
        return f"error: bad prefix '{pre}'"
    p = int(pre)
    v = 0
    for x in parts:
        v = v * 256 + int(x)
    mask = (0xFFFFFFFF << (32 - p)) & 0xFFFFFFFF
    net = v & mask
    return f"{dotted(net)} {dotted(net | (~mask & 0xFFFFFFFF))} {2 ** (32 - p)}"


for line in sys.stdin.read().split("\n")[:-1]:
    print(run(line))
