import sys

acc = {}
out = []
for n, line in enumerate(sys.stdin.read().split("\n")[:-1], 1):
    if line == "":
        continue
    f = line.split(" ")
    arity = {"open": 2, "deposit": 3, "withdraw": 3, "transfer": 4}
    if f[0] not in arity:
        out.append(f"line {n}: unknown command '{f[0]}'")
        continue
    if len(f) != arity[f[0]]:
        out.append(f"line {n}: wrong number of fields")
        continue
    if f[0] != "open":
        amt = f[-1]
        if not (amt.isascii() and amt.isdigit() and int(amt) > 0):
            out.append(f"line {n}: bad amount '{amt}'")
            continue
        amt = int(amt)
    if f[0] == "open":
        if f[1] in acc:
            out.append(f"line {n}: account {f[1]} exists")
        else:
            acc[f[1]] = 0
        continue
    names = f[1:-1]
    missing = [x for x in names if x not in acc]
    if missing:
        out.append(f"line {n}: no account {missing[0]}")
        continue
    if f[0] == "deposit":
        acc[f[1]] += amt
        continue
    if acc[f[1]] < amt:
        out.append(f"line {n}: {f[1]} has only {acc[f[1]]}")
        continue
    acc[f[1]] -= amt
    if f[0] == "transfer":
        acc[f[2]] += amt
for name in sorted(acc):
    out.append(f"{name} {acc[name]}")
print("\n".join(out))
