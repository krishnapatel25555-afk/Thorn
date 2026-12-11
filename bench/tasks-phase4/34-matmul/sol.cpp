#include <algorithm>
#include <cstdint>
#include <iostream>
#include <string>
#include <vector>

int main() {
    std::ios::sync_with_stdio(false);
    size_t n;
    std::cin >> n;
    std::vector<int64_t> a(n * n), b(n * n), c(n * n, 0);
    for (auto &x : a) std::cin >> x;
    for (auto &x : b) std::cin >> x;
    for (size_t i = 0; i < n; i++) {
        int64_t *row = &c[i * n];
        for (size_t k = 0; k < n; k++) {
            int64_t x = a[i * n + k];
            const int64_t *bk = &b[k * n];
            for (size_t j = 0; j < n; j++) row[j] += x * bk[j];
        }
    }
    int64_t trace = 0, sum = 0;
    for (size_t i = 0; i < n; i++) trace += c[i * n + i];
    for (int64_t v : c) sum += v;
    std::string out = "trace " + std::to_string(trace) + "\nsum " + std::to_string(sum) + "\nrow";
    for (size_t j = 0; j < std::min<size_t>(n, 10); j++) out += " " + std::to_string(c[j]);
    std::cout << out << "\n";
}
