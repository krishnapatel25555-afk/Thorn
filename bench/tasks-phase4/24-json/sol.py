import json
import sys
from collections import Counter


def main():
    doc = json.loads(sys.stdin.read())
    kinds = Counter()
    keys = Counter()
    total = 0
    longest = (0, 0)
    strings = 0

    def walk(v):
        nonlocal total, longest, strings
        if isinstance(v, dict):
            kinds["objects"] += 1
            depth = 0
            for k, x in v.items():
                keys[k] += 1
                depth = max(depth, walk(x))
            return depth + 1
        if isinstance(v, list):
            kinds["arrays"] += 1
            depth = 0
            for x in v:
                depth = max(depth, walk(x))
            return depth + 1
        if isinstance(v, str):
            kinds["strings"] += 1
            strings += 1
            if len(v) > longest[0]:
                longest = (len(v), strings)
        elif v is True:
            kinds["true"] += 1
        elif v is False:
            kinds["false"] += 1
        elif v is None:
            kinds["null"] += 1
        else:
            kinds["numbers"] += 1
            total += v
        return 0

    depth = walk(doc)
    out = [f"{k} {kinds[k]}" for k in ("objects", "arrays", "strings", "numbers", "true", "false", "null")]
    out.append(f"sum {total}")
    out.append(f"depth {depth}")
    out.append(f"keys {len(keys)}")
    for k, n in sorted(keys.items(), key=lambda kv: (-kv[1], kv[0]))[:5]:
        out.append(f"{k} {n}")
    out.append(f"longest {longest[0]} {longest[1]}")
    sys.stdout.write("\n".join(out) + "\n")


sys.setrecursionlimit(10000)
main()
