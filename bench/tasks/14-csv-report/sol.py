import sys
from collections import defaultdict


def parse_cents(price):
    whole, _, frac = price.partition(".")
    return int(whole) * 100 + int(frac.ljust(2, "0"))


def format_cents(cents):
    return f"{cents // 100}.{cents % 100:02d}"


def main():
    lines = sys.stdin.read().splitlines()[1:]
    revenue = defaultdict(int)
    units = defaultdict(int)
    products = defaultdict(lambda: defaultdict(int))
    for line in lines:
        region, product, count, price = line.split(",")
        count = int(count)
        amount = count * parse_cents(price)
        revenue[region] += amount
        units[region] += count
        products[region][product] += amount
    out = []
    for region in sorted(revenue, key=lambda r: (-revenue[r], r)):
        top = min(products[region].items(), key=lambda item: (-item[1], item[0]))[0]
        out.append(f"{region} {format_cents(revenue[region])} {units[region]} {top}")
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
