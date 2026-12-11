#include <cstdint>
#include <cstdio>
#include <iostream>
#include <vector>

int main() {
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);
    size_t n, cap;
    std::cin >> n >> cap;
    std::vector<uint64_t> d(cap + 1, 0);
    for (size_t i = 0; i < n; i++) {
        size_t w;
        uint64_t v;
        std::cin >> w >> v;
        // Downwards, so that d[c - w] still holds the value without this item.
        for (size_t c = cap; c >= w; c--) {
            uint64_t q = d[c - w] + v;
            if (q > d[c]) d[c] = q;
            if (c == w) break;
        }
    }
    uint64_t sum = 0;
    for (uint64_t x : d) sum += x;
    std::printf("best %llu\nsum %llu\n", (unsigned long long)d[cap], (unsigned long long)sum);
}
