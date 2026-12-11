#include <cstdint>
#include <iostream>
#include <string>
#include <vector>

int main() {
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);
    int k;
    std::string t;
    std::cin >> k >> t;
    std::string out;
    uint64_t total = 0;
    for (int q = 0; q < k; q++) {
        std::string p;
        std::cin >> p;
        size_t m = p.size();
        // KMP: f[i] is the length of the longest proper border of p[0..i].
        std::vector<size_t> f(m, 0);
        size_t j = 0;
        for (size_t i = 1; i < m; i++) {
            while (j > 0 && p[i] != p[j]) j = f[j - 1];
            if (p[i] == p[j]) j++;
            f[i] = j;
        }
        uint64_t c = 0;
        j = 0;
        for (char ch : t) {
            while (j > 0 && ch != p[j]) j = f[j - 1];
            if (ch == p[j]) {
                j++;
                if (j == m) {
                    c++;
                    j = f[j - 1];
                }
            }
        }
        total += c;
        out += std::to_string(c);
        out += '\n';
    }
    out += "total " + std::to_string(total) + "\n";
    std::cout << out;
}
