#include <iostream>
#include <iterator>
#include <sstream>
#include <string>
#include <vector>

int main() {
    std::ios::sync_with_stdio(false);
    std::string input((std::istreambuf_iterator<char>(std::cin)), std::istreambuf_iterator<char>());
    std::istringstream in(input);
    size_t h, w;
    in >> h >> w;
    std::string line;
    std::getline(in, line);
    std::string g;
    g.reserve(h * w);
    for (size_t i = 0; i < h; i++) {
        std::getline(in, line);
        g += line;
    }
    std::vector<int> dist(h * w, -1);
    size_t s = g.find('S');
    dist[s] = 0;
    std::vector<size_t> queue;
    queue.reserve(h * w);
    queue.push_back(s);
    for (size_t head = 0; head < queue.size(); head++) {
        size_t v = queue[head], y = v / w, x = v % w;
        int d = dist[v] + 1;
        auto visit = [&](size_t n) {
            if (dist[n] < 0 && g[n] != '#') {
                dist[n] = d;
                queue.push_back(n);
            }
        };
        if (y > 0) visit(v - w);
        if (y + 1 < h) visit(v + w);
        if (x > 0) visit(v - 1);
        if (x + 1 < w) visit(v + 1);
    }
    std::string out;
    for (size_t i = 0; i < g.size(); i++)
        if (g[i] == 'T') out += std::to_string(dist[i]) + "\n";
    out += "reachable " + std::to_string(queue.size()) + "\n";
    std::cout << out;
}
