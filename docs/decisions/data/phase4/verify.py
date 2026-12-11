"""Compare separate controls to the frozen outputs. Count work, never time it."""
import hashlib
import heapq
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
TASKS = HERE.parents[3] / "bench" / "tasks"


def heap_profile(data, relax):
    tokens = iter(map(int, data.split()))
    graph = [[] for _ in range(next(tokens) + 1)]
    for _ in range(next(tokens)):
        a, b, cost = next(tokens), next(tokens), next(tokens)
        graph[a].append((b, cost))
        graph[b].append((a, cost))
    cache, answers = {}, []
    searches = pushes = 0
    for _ in range(next(tokens)):
        src, dst = next(tokens), next(tokens)
        if relax or src not in cache:
            searches += 1
            dist = [-1] * len(graph)
            if relax:
                dist[src] = 0
            q = [(0, src)]
            pushes += 1
            while q:
                d, u = heapq.heappop(q)
                if relax:
                    if dist[u] != d:
                        continue
                elif dist[u] >= 0:
                    continue
                dist[u] = d
                for v, cost in graph[u]:
                    y = d + cost
                    if dist[v] < 0 or (relax and y < dist[v]):
                        if relax:
                            dist[v] = y
                        pushes += 1
                        heapq.heappush(q, (y, v))
            cache[src] = dist
        answers.append(cache[src][dst])
    print("relax" if relax else "frozen", searches, "searches,", pushes, "heap entries")
    return answers


def profile(name, data, expected):
    if name == "spiral":
        r, c = map(int, data.splitlines()[0].split())
        cells = r * c
        moved = 0
        while r and c:
            moved += (r - 1) * c
            r, c = c, r - 1
        print(cells, "output cells,", moved, "cells across transposes")
    elif name == "log-analyzer":
        lines = data.splitlines()
        print(len(lines), "lines,", sum(l.count(b" ") + 1 for l in lines), "split fields,",
              sum(l[20:].startswith(b"ERROR ") for l in lines), "message joins")
    else:
        for relax in (False, True):
            assert heap_profile(data, relax) == list(map(int, expected.split()))


def main(compiler):
    for number, name in [(11, "spiral"), (15, "log-analyzer"), (20, "shortest-path")]:
        folder = TASKS / f"{number}-{name}"
        for i in (1, 2, 3):
            data = (folder / "tests" / f"{i}.in").read_bytes()
            expected = (folder / "tests" / f"{i}.out").read_bytes()
            for source in (folder / "sol.th", HERE / f"{name}.th"):
                output = subprocess.check_output([compiler, "run", source], input=data)
                assert output == expected, (source, i)
            print(name, i, "ok", hashlib.sha256(data).hexdigest())
            if i == 3:
                profile(name, data, expected)


if __name__ == "__main__":
    main(sys.argv[1])
