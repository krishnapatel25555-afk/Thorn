import heapq
import sys


def main():
    ids = {}
    names = []
    users = []
    need = []

    def node(name):
        i = ids.get(name)
        if i is None:
            i = ids[name] = len(names)
            names.append(name)
            users.append([])
            need.append(0)
        return i

    for line in sys.stdin.read().split("\n"):
        if not line:
            continue
        name, deps = line.split(":")
        p = node(name)
        for d in deps.split():
            users[node(d)].append(p)
            need[p] += 1
    heap = [names[i] for i in range(len(names)) if need[i] == 0]
    heapq.heapify(heap)
    order = []
    while heap:
        name = heapq.heappop(heap)
        order.append(name)
        for u in users[ids[name]]:
            need[u] -= 1
            if need[u] == 0:
                heapq.heappush(heap, names[u])
    out = [f"installed {len(order)}"]
    out.extend(order[::max(1, len(order) // 20)])
    if len(order) < len(names):
        out.append(f"stuck {len(names) - len(order)}")
    print("\n".join(out))


main()
