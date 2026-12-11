import sys
from collections import defaultdict


def money(c):
    return f"{c // 100}.{c % 100:02d}"


def main():
    lines = sys.stdin.read().split("\n")
    i = 2
    products = {}
    while lines[i] != "orders":
        pid, name, cat, price = lines[i].split(",")
        products[pid] = (name, cat, int(price))
        i += 1
    cat_rev, cat_units = defaultdict(int), defaultdict(int)
    month_rev, month_lines = defaultdict(int), defaultdict(int)
    cust_rev, cust_lines = defaultdict(int), defaultdict(int)
    prod_units = defaultdict(int)
    for line in lines[i + 2 :]:
        if not line:
            continue
        _, cust, pid, qty, date = line.split(",")
        name, cat, price = products[pid]
        q = int(qty)
        rev = q * price
        cat_rev[cat] += rev
        cat_units[cat] += q
        month = date[:7]
        month_rev[month] += rev
        month_lines[month] += 1
        cust_rev[cust] += rev
        cust_lines[cust] += 1
        prod_units[pid] += q
    out = ["categories"]
    for c in sorted(cat_rev, key=lambda c: (-cat_rev[c], c)):
        out.append(f"{c} {money(cat_rev[c])} {cat_units[c]}")
    out.append("months")
    for m in sorted(month_rev):
        out.append(f"{m} {money(month_rev[m])} {month_lines[m]}")
    out.append("top customers")
    for c in sorted(cust_rev, key=lambda c: (-cust_rev[c], c))[:5]:
        out.append(f"{c} {money(cust_rev[c])} {cust_lines[c]}")
    out.append("top products")
    for p in sorted(prod_units, key=lambda p: (-prod_units[p], p))[:5]:
        out.append(f"{p} {prod_units[p]} {products[p][0]}")
    print("\n".join(out))


main()
