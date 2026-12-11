#include <functional>
#include <iostream>
#include <iterator>
#include <queue>
#include <string>
#include <string_view>
#include <unordered_map>
#include <utility>
#include <vector>

int main() {
    std::ios::sync_with_stdio(false);
    std::string input((std::istreambuf_iterator<char>(std::cin)), std::istreambuf_iterator<char>());
    std::unordered_map<std::string_view, size_t> ids;
    std::vector<std::string_view> names;
    std::vector<std::vector<size_t>> users;
    std::vector<size_t> need;
    auto id = [&](std::string_view name) {
        auto [it, fresh] = ids.emplace(name, names.size());
        if (fresh) {
            names.push_back(name);
            users.emplace_back();
            need.push_back(0);
        }
        return it->second;
    };
    std::string_view rest(input);
    while (!rest.empty()) {
        size_t end = rest.find('\n');
        std::string_view line = rest.substr(0, end);
        rest = end == std::string_view::npos ? std::string_view() : rest.substr(end + 1);
        size_t colon = line.find(':');
        if (colon == std::string_view::npos) continue;
        size_t p = id(line.substr(0, colon));
        size_t i = colon + 1;
        while (i < line.size()) {
            while (i < line.size() && line[i] == ' ') i++;
            size_t j = i;
            while (j < line.size() && line[j] != ' ') j++;
            if (j > i) {
                size_t q = id(line.substr(i, j - i));
                users[q].push_back(p);
                need[p]++;
            }
            i = j;
        }
    }
    using Item = std::pair<std::string_view, size_t>;
    std::priority_queue<Item, std::vector<Item>, std::greater<Item>> heap;
    for (size_t i = 0; i < names.size(); i++)
        if (need[i] == 0) heap.push({names[i], i});
    std::vector<std::string_view> order;
    order.reserve(names.size());
    while (!heap.empty()) {
        auto [name, i] = heap.top();
        heap.pop();
        order.push_back(name);
        for (size_t u : users[i])
            if (--need[u] == 0) heap.push({names[u], u});
    }
    std::string out = "installed " + std::to_string(order.size()) + "\n";
    size_t step = std::max<size_t>(1, order.size() / 20);
    for (size_t i = 0; i < order.size(); i += step) {
        out += order[i];
        out += '\n';
    }
    if (order.size() < names.size()) out += "stuck " + std::to_string(names.size() - order.size()) + "\n";
    std::cout << out;
}
