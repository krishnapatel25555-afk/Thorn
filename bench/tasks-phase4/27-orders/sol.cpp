#include <algorithm>
#include <cstdint>
#include <iostream>
#include <iterator>
#include <string>
#include <string_view>
#include <tuple>
#include <unordered_map>
#include <vector>

struct Product {
    std::string_view name, cat;
    int64_t price;
};

static std::string money(int64_t c) {
    std::string cents = std::to_string(c % 100);
    return std::to_string(c / 100) + "." + (cents.size() < 2 ? "0" : "") + cents;
}

static std::vector<std::string_view> fields(std::string_view line) {
    std::vector<std::string_view> f;
    size_t a = 0;
    for (;;) {
        size_t b = line.find(',', a);
        f.push_back(line.substr(a, b == std::string_view::npos ? std::string_view::npos : b - a));
        if (b == std::string_view::npos) return f;
        a = b + 1;
    }
}

int main() {
    std::ios::sync_with_stdio(false);
    std::string input((std::istreambuf_iterator<char>(std::cin)), std::istreambuf_iterator<char>());
    std::string_view all(input);
    size_t pos = 0;
    auto next_line = [&](std::string_view &line) {
        if (pos >= all.size()) return false;
        size_t e = all.find('\n', pos);
        if (e == std::string_view::npos) e = all.size();
        line = all.substr(pos, e - pos);
        pos = e + 1;
        return true;
    };
    std::string_view line;
    next_line(line);
    next_line(line);
    std::unordered_map<std::string_view, Product> products;
    while (next_line(line) && line != "orders") {
        auto f = fields(line);
        products[f[0]] = {f[1], f[2], std::stoll(std::string(f[3]))};
    }
    next_line(line);
    std::unordered_map<std::string_view, std::pair<int64_t, int64_t>> cats, months, custs;
    std::unordered_map<std::string_view, int64_t> units;
    while (next_line(line)) {
        if (line.empty()) continue;
        auto f = fields(line);
        const Product &p = products.at(f[2]);
        int64_t q = std::stoll(std::string(f[3]));
        int64_t rev = q * p.price;
        auto &c = cats[p.cat];
        c.first += rev;
        c.second += q;
        auto &m = months[f[4].substr(0, 7)];
        m.first += rev;
        m.second += 1;
        auto &u = custs[f[1]];
        u.first += rev;
        u.second += 1;
        units[f[2]] += q;
    }
    using Row = std::pair<std::string_view, std::pair<int64_t, int64_t>>;
    auto by_rev = [](const Row &a, const Row &b) {
        return a.second.first != b.second.first ? a.second.first > b.second.first : a.first < b.first;
    };
    std::string out = "categories\n";
    std::vector<Row> v(cats.begin(), cats.end());
    std::sort(v.begin(), v.end(), by_rev);
    for (auto &[c, r] : v) out += std::string(c) + " " + money(r.first) + " " + std::to_string(r.second) + "\n";
    out += "months\n";
    v.assign(months.begin(), months.end());
    std::sort(v.begin(), v.end());
    for (auto &[m, r] : v) out += std::string(m) + " " + money(r.first) + " " + std::to_string(r.second) + "\n";
    out += "top customers\n";
    v.assign(custs.begin(), custs.end());
    size_t top = std::min<size_t>(5, v.size());
    std::partial_sort(v.begin(), v.begin() + top, v.end(), by_rev);
    for (size_t i = 0; i < top; i++)
        out += std::string(v[i].first) + " " + money(v[i].second.first) + " " + std::to_string(v[i].second.second) + "\n";
    out += "top products\n";
    std::vector<std::pair<std::string_view, int64_t>> u(units.begin(), units.end());
    top = std::min<size_t>(5, u.size());
    std::partial_sort(u.begin(), u.begin() + top, u.end(), [](const auto &a, const auto &b) {
        return a.second != b.second ? a.second > b.second : a.first < b.first;
    });
    for (size_t i = 0; i < top; i++)
        out += std::string(u[i].first) + " " + std::to_string(u[i].second) + " " + std::string(products.at(u[i].first).name) + "\n";
    std::cout << out;
}
