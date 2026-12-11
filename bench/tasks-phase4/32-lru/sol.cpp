#include <cstdint>
#include <cstdio>
#include <iostream>
#include <iterator>
#include <string>
#include <unordered_map>
#include <vector>

// A doubly linked list in vectors; node 0 is the sentinel: next[0] is the most recently used
// entry and prev[0] the least.
int main() {
    std::ios::sync_with_stdio(false);
    std::string input((std::istreambuf_iterator<char>(std::cin)), std::istreambuf_iterator<char>());
    const char *p = input.c_str();
    auto skip = [&] { while (*p == ' ' || *p == '\n' || *p == '\r') p++; };
    auto num = [&] {
        skip();
        uint64_t v = 0;
        while (*p >= '0' && *p <= '9') v = v * 10 + (*p++ - '0');
        return v;
    };
    size_t cap = num(), n = num();
    std::unordered_map<uint64_t, size_t> index;
    index.reserve(cap + 1);
    std::vector<uint64_t> key(cap + 1), val(cap + 1);
    std::vector<size_t> prev(cap + 1), next(cap + 1);
    size_t used = 0;
    uint64_t hits = 0, misses = 0, total = 0, evictions = 0;
    auto unlink = [&](size_t i) {
        next[prev[i]] = next[i];
        prev[next[i]] = prev[i];
    };
    auto push_front = [&](size_t i) {
        size_t first = next[0];
        next[i] = first;
        prev[i] = 0;
        prev[first] = i;
        next[0] = i;
    };
    for (size_t q = 0; q < n; q++) {
        skip();
        bool get = p[0] == 'g';
        p += 3;
        uint64_t k = num();
        if (get) {
            auto it = index.find(k);
            if (it == index.end()) {
                misses++;
            } else {
                hits++;
                total += val[it->second];
                unlink(it->second);
                push_front(it->second);
            }
            continue;
        }
        uint64_t v = num();
        auto it = index.find(k);
        if (it != index.end()) {
            val[it->second] = v;
            unlink(it->second);
            push_front(it->second);
            continue;
        }
        size_t i;
        if (used < cap) {
            i = ++used;
        } else {
            i = prev[0];
            unlink(i);
            index.erase(key[i]);
            evictions++;
        }
        key[i] = k;
        val[i] = v;
        index.emplace(k, i);
        push_front(i);
    }
    std::string out = "hits " + std::to_string(hits) + "\nmisses " + std::to_string(misses) + "\nsum " +
                      std::to_string(total) + "\nevictions " + std::to_string(evictions) + "\nrecent";
    size_t i = next[0];
    for (int c = 0; i != 0 && c < 10; c++, i = next[i]) out += " " + std::to_string(key[i]);
    std::cout << out << "\n";
}
