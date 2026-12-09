#include <cstdint>
#include <functional>
#include <iostream>
#include <limits>
#include <queue>
#include <utility>
#include <vector>

namespace {

using Edge = std::pair<int, std::int64_t>;
using State = std::pair<std::int64_t, int>;

constexpr std::int64_t kInfinity = std::numeric_limits<std::int64_t>::max();

std::vector<std::int64_t> dijkstra(const std::vector<std::vector<Edge>> &graph,
                                   int source) {
  std::vector<std::int64_t> dist(graph.size(), kInfinity);
  std::priority_queue<State, std::vector<State>, std::greater<State>> queue;
  dist[source] = 0;
  queue.emplace(0, source);
  while (!queue.empty()) {
    auto [d, u] = queue.top();
    queue.pop();
    if (d > dist[u])
      continue;
    for (const auto &[v, w] : graph[u])
      if (d + w < dist[v]) {
        dist[v] = d + w;
        queue.emplace(dist[v], v);
      }
  }
  return dist;
}

} // namespace

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  int n, m;
  std::cin >> n >> m;
  std::vector<std::vector<Edge>> graph(n + 1);
  for (int i = 0; i < m; ++i) {
    int u, v;
    std::int64_t w;
    std::cin >> u >> v >> w;
    graph[u].emplace_back(v, w);
    graph[v].emplace_back(u, w);
  }
  int q;
  std::cin >> q;
  while (q-- > 0) {
    int s, t;
    std::cin >> s >> t;
    std::int64_t d = dijkstra(graph, s)[t];
    std::cout << (d == kInfinity ? -1 : d) << '\n';
  }
}
