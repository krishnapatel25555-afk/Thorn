import sys
from collections import OrderedDict


def main():
    data = sys.stdin.buffer.read().split(b"\n")
    cap, n = map(int, data[0].split())
    cache = OrderedDict()
    hits = misses = total = evictions = 0
    for line in data[1:n + 1]:
        p = line.split()
        k = int(p[1])
        if p[0] == b"get":
            v = cache.get(k)
            if v is None:
                misses += 1
            else:
                hits += 1
                total += v
                cache.move_to_end(k)
        else:
            if k in cache:
                cache.move_to_end(k)
            elif len(cache) == cap:
                cache.popitem(last=False)
                evictions += 1
            cache[k] = int(p[2])
    recent = []
    for k in reversed(cache):
        if len(recent) == 10:
            break
        recent.append(str(k))
    print(f"hits {hits}\nmisses {misses}\nsum {total}\nevictions {evictions}\nrecent {' '.join(recent)}")


main()
