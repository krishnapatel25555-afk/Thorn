import heapq
import sys


def dijkstra(graph, source):
    dist = [-1] * len(graph)
    heap = [(0, source)]
    while heap:
        d, node = heapq.heappop(heap)
        if dist[node] != -1:
            continue
        dist[node] = d
        for neighbour, weight in graph[node]:
            if dist[neighbour] == -1:
                heapq.heappush(heap, (d + weight, neighbour))
    return dist


def main():
    data = sys.stdin.read().split()
    n, m = int(data[0]), int(data[1])
    graph = [[] for _ in range(n + 1)]
    pos = 2
    for _ in range(m):
        u, v, w = int(data[pos]), int(data[pos + 1]), int(data[pos + 2])
        graph[u].append((v, w))
        graph[v].append((u, w))
        pos += 3
    q = int(data[pos])
    pos += 1
    cache = {}
    out = []
    for _ in range(q):
        s, t = int(data[pos]), int(data[pos + 1])
        pos += 2
        if s not in cache:
            cache[s] = dijkstra(graph, s)
        out.append(cache[s][t])
    sys.stdout.write("\n".join(map(str, out)) + "\n")


if __name__ == "__main__":
    main()
