#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <iostream>
#include <iterator>
#include <numeric>
#include <string>
#include <tuple>
#include <vector>

static uint32_t find(std::vector<uint32_t> &parent, uint32_t x) {
    while (parent[x] != x) {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    return x;
}

int main() {
    std::ios::sync_with_stdio(false);
    std::string input((std::istreambuf_iterator<char>(std::cin)), std::istreambuf_iterator<char>());
    char *p = input.data();
    size_t n = std::strtoull(p, &p, 10), m = std::strtoull(p, &p, 10);
    std::vector<std::tuple<uint64_t, uint32_t, uint32_t>> edges(m);
    for (auto &[w, u, v] : edges) {
        u = (uint32_t)std::strtoul(p, &p, 10);
        v = (uint32_t)std::strtoul(p, &p, 10);
        w = std::strtoull(p, &p, 10);
    }
    std::sort(edges.begin(), edges.end());
    std::vector<uint32_t> parent(n + 1), size(n + 1, 1);
    std::iota(parent.begin(), parent.end(), 0);
    uint64_t total = 0, top = 0;
    size_t used = 0;
    for (auto &[w, u, v] : edges) {
        uint32_t a = find(parent, u), b = find(parent, v);
        if (a == b) continue;
        if (size[a] < size[b]) std::swap(a, b);
        parent[b] = a;
        size[a] += size[b];
        total += w;
        used++;
        top = w;
    }
    std::printf("weight %llu\nedges %zu\ncomponents %zu\nmax %llu\n", (unsigned long long)total, used, n - used, (unsigned long long)top);
}
