#include <algorithm>
#include <iostream>
#include <string>
#include <vector>

static size_t dist(const std::string &a, const std::string &b, std::vector<size_t> &prev, std::vector<size_t> &cur) {
    prev.resize(b.size() + 1);
    cur.assign(b.size() + 1, 0);
    for (size_t j = 0; j <= b.size(); j++) prev[j] = j;
    for (size_t i = 0; i < a.size(); i++) {
        cur[0] = i + 1;
        for (size_t j = 0; j < b.size(); j++) {
            size_t sub = prev[j] + (a[i] != b[j]);
            cur[j + 1] = std::min({sub, prev[j + 1] + 1, cur[j] + 1});
        }
        std::swap(prev, cur);
    }
    return prev[b.size()];
}

int main() {
    std::ios::sync_with_stdio(false);
    size_t n;
    std::cin >> n;
    std::vector<size_t> prev, cur;
    std::string a, b, out;
    size_t total = 0;
    for (size_t k = 0; k < n; k++) {
        std::cin >> a >> b;
        if (a == "-") a.clear();
        if (b == "-") b.clear();
        size_t d = dist(a, b, prev, cur);
        total += d;
        out += std::to_string(d) + "\n";
    }
    out += "total " + std::to_string(total) + "\n";
    std::cout << out;
}
