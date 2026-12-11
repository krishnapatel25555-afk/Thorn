#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <iostream>
#include <string>
#include <vector>

int main() {
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);
    size_t n, q;
    std::cin >> n >> q;
    // A trie in flat vectors: nx[v * 26 + c] is the child of node v for letter c (0: none).
    std::vector<uint32_t> nx(26, 0);
    std::vector<uint64_t> ct(1, 0);
    std::string w;
    for (size_t k = 0; k < n; k++) {
        std::cin >> w;
        size_t v = 0;
        for (char b : w) {
            size_t i = v * 26 + (size_t)(b - 'a');
            if (nx[i] == 0) {
                nx[i] = (uint32_t)ct.size();
                ct.push_back(0);
                nx.resize(nx.size() + 26, 0);
            }
            v = nx[i];
            ct[v]++;
        }
    }
    uint64_t total = 0, top = 0, none = 0;
    for (size_t k = 0; k < q; k++) {
        std::cin >> w;
        size_t v = 0;
        for (char b : w) {
            v = nx[v * 26 + (size_t)(b - 'a')];
            if (v == 0) break;
        }
        uint64_t r = v > 0 ? ct[v] : 0;
        total += r;
        top = std::max(top, r);
        none += r == 0;
    }
    std::printf("total %llu\nmax %llu\nnone %llu\n", (unsigned long long)total,
                (unsigned long long)top, (unsigned long long)none);
}
