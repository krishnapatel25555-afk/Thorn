import sys

hs = {}
for line in sys.stdin.read().split("\n")[:-1]:
    f = line.split(" ")
    if f[0] == "on":
        ev, kind, arg = f[1], f[2], (f[3] if len(f) > 3 else None)
        hs.setdefault(ev, []).append((kind, arg))
    elif f[0] == "emit":
        ev, p = f[1], f[2]
        if not hs.get(ev):
            print(f"no handlers for {ev}")
        for kind, arg in hs.get(ev, []):
            print({"print": lambda: f"{ev}: {p}", "upper": lambda: p.upper(), "len": lambda: str(len(p)),
                   "prefix": lambda: f"{arg}{p}", "repeat": lambda: p * int(arg or 0)}[kind]())
    elif f[0] == "off":
        hs.pop(f[1], None)
    elif f[0] == "count":
        print(sum(len(v) for v in hs.values()))
