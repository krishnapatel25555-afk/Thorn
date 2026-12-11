#include <cstdint>
#include <cstdio>
#include <iostream>

// Deterministic Miller-Rabin: these bases decide every n below 3,215,031,751.
static const uint64_t BASES[4] = {2, 3, 5, 7};

static uint64_t pow_mod(uint64_t b, uint64_t e, uint64_t m) {
    // m < 3e9, so every product fits in 64 bits.
    uint64_t r = 1;
    b %= m;
    while (e > 0) {
        if (e & 1) r = r * b % m;
        b = b * b % m;
        e >>= 1;
    }
    return r;
}

static bool is_prime(uint64_t n) {
    if (n < 2) return false;
    for (uint64_t p : BASES)
        if (n % p == 0) return n == p;
    uint64_t d = n - 1;
    int s = 0;
    while (d % 2 == 0) {
        d /= 2;
        s++;
    }
    for (uint64_t a : BASES) {
        uint64_t x = pow_mod(a, d, n);
        if (x == 1 || x == n - 1) continue;
        bool ok = false;
        for (int i = 1; i < s; i++) {
            x = x * x % n;
            if (x == n - 1) {
                ok = true;
                break;
            }
        }
        if (!ok) return false;
    }
    return true;
}

int main() {
    std::ios::sync_with_stdio(false);
    std::cin.tie(nullptr);
    size_t k;
    std::cin >> k;
    uint64_t count = 0, sum = 0, max = 0;
    for (size_t i = 0; i < k; i++) {
        uint64_t n;
        std::cin >> n;
        if (is_prime(n)) {
            count++;
            sum += n;
            if (n > max) max = n;
        }
    }
    std::printf("primes %llu\nsum %llu\nmax %llu\n", (unsigned long long)count,
                (unsigned long long)sum, (unsigned long long)max);
}
