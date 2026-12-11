#include <cstdint>
#include <iostream>
#include <string>

static uint64_t solve(uint32_t full, uint32_t cols, uint32_t d1, uint32_t d2) {
    if (cols == full) return 1;
    uint32_t free = full & ~(cols | d1 | d2);
    uint64_t count = 0;
    while (free) {
        uint32_t bit = free & (0u - free);
        free ^= bit;
        count += solve(full, cols | bit, ((d1 | bit) << 1) & full, (d2 | bit) >> 1);
    }
    return count;
}

int main() {
    std::ios::sync_with_stdio(false);
    int k;
    std::cin >> k;
    std::string out;
    uint64_t total = 0;
    for (int i = 0; i < k; i++) {
        int n;
        std::cin >> n;
        uint64_t c = solve((1u << n) - 1, 0, 0, 0);
        total += c;
        out += std::to_string(c);
        out += '\n';
    }
    out += "total " + std::to_string(total) + "\n";
    std::cout << out;
}
