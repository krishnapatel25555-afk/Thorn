#include <cstdint>
#include <iostream>
#include <sstream>
#include <string>
#include <utility>
#include <vector>

static const uint64_t BASE = 1000000000;

// Little-endian limbs in base 10^9.
static void mul_small(std::vector<uint64_t> &a, uint64_t m) {
    uint64_t carry = 0;
    for (auto &x : a) {
        uint64_t v = x * m + carry;
        x = v % BASE;
        carry = v / BASE;
    }
    while (carry) {
        a.push_back(carry % BASE);
        carry /= BASE;
    }
}

// a += b
static void add_into(std::vector<uint64_t> &a, const std::vector<uint64_t> &b) {
    if (a.size() < b.size()) a.resize(b.size(), 0);
    uint64_t carry = 0;
    for (size_t i = 0; i < a.size(); i++) {
        uint64_t v = a[i] + (i < b.size() ? b[i] : 0) + carry;
        a[i] = v % BASE;
        carry = v / BASE;
        if (!carry && i >= b.size()) break;
    }
    if (carry) a.push_back(carry);
}

int main() {
    std::ios::sync_with_stdio(false);
    int k;
    std::cin >> k;
    std::string out;
    for (int q = 0; q < k; q++) {
        std::string op;
        std::cin >> op;
        std::vector<uint64_t> v{1};
        if (op == "fact") {
            uint64_t n;
            std::cin >> n;
            for (uint64_t i = 2; i <= n; i++) mul_small(v, i);
        } else if (op == "fib") {
            uint64_t n;
            std::cin >> n;
            std::vector<uint64_t> a{0}, b{1};
            for (uint64_t i = 0; i < n; i++) {
                add_into(a, b);
                std::swap(a, b);
            }
            v = a;
        } else {
            uint64_t base, e;
            std::cin >> base >> e;
            for (uint64_t i = 0; i < e; i++) mul_small(v, base);
        }
        std::string top = std::to_string(v.back());
        uint64_t sum = 0;
        for (char c : top) sum += c - '0';
        for (size_t i = 0; i + 1 < v.size(); i++) {
            uint64_t x = v[i];
            for (int j = 0; j < 9; j++) {
                sum += x % 10;
                x /= 10;
            }
        }
        out += "digits " + std::to_string(top.size() + 9 * (v.size() - 1)) + " sum " + std::to_string(sum) + "\n";
    }
    std::cout << out;
}
