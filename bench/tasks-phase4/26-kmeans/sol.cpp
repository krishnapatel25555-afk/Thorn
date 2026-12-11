#include <cstdio>
#include <cstdlib>
#include <iostream>
#include <iterator>
#include <limits>
#include <string>
#include <vector>

int main() {
    std::ios::sync_with_stdio(false);
    std::string input((std::istreambuf_iterator<char>(std::cin)), std::istreambuf_iterator<char>());
    char *p = input.data();
    size_t n = std::strtoull(p, &p, 10), k = std::strtoull(p, &p, 10), t = std::strtoull(p, &p, 10);
    std::vector<double> xs(n), ys(n);
    for (size_t i = 0; i < n; i++) {
        xs[i] = std::strtod(p, &p);
        ys[i] = std::strtod(p, &p);
    }
    std::vector<double> cx(xs.begin(), xs.begin() + k), cy(ys.begin(), ys.begin() + k), sx(k), sy(k);
    std::vector<size_t> cnt(k);
    double sse = 0;
    for (size_t r = 0; r < t; r++) {
        std::fill(sx.begin(), sx.end(), 0.0);
        std::fill(sy.begin(), sy.end(), 0.0);
        std::fill(cnt.begin(), cnt.end(), 0);
        sse = 0;
        for (size_t i = 0; i < n; i++) {
            double x = xs[i], y = ys[i];
            size_t best = 0;
            double bd = std::numeric_limits<double>::infinity();
            for (size_t c = 0; c < k; c++) {
                double d = (x - cx[c]) * (x - cx[c]) + (y - cy[c]) * (y - cy[c]);
                if (d < bd) {
                    best = c;
                    bd = d;
                }
            }
            sx[best] += x;
            sy[best] += y;
            cnt[best]++;
            sse += bd;
        }
        for (size_t c = 0; c < k; c++)
            if (cnt[c]) {
                cx[c] = sx[c] / (double)cnt[c];
                cy[c] = sy[c] / (double)cnt[c];
            }
    }
    std::string out;
    char buf[128];
    for (size_t c = 0; c < k; c++) {
        std::snprintf(buf, sizeof buf, "%.3f %.3f %zu\n", cx[c], cy[c], cnt[c]);
        out += buf;
    }
    std::snprintf(buf, sizeof buf, "sse %.3f\n", sse);
    out += buf;
    std::cout << out;
}
