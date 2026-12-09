#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <iostream>
#include <map>
#include <sstream>
#include <string>
#include <vector>

namespace {

struct Region {
  std::string name;
  std::int64_t revenue = 0;
  std::int64_t units = 0;
  std::map<std::string, std::int64_t> productRevenue;
};

std::int64_t parseCents(const std::string &price) {
  std::size_t dot = price.find('.');
  std::int64_t whole = std::stoll(price.substr(0, dot));
  std::int64_t cents = 0;
  if (dot != std::string::npos) {
    std::string fraction = price.substr(dot + 1);
    fraction.resize(2, '0');
    cents = std::stoll(fraction);
  }
  return whole * 100 + cents;
}

} // namespace

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  std::map<std::string, Region> regions;
  std::string line;
  std::getline(std::cin, line);
  while (std::getline(std::cin, line)) {
    if (line.empty())
      continue;
    std::istringstream fields(line);
    std::string name, product, units, price;
    std::getline(fields, name, ',');
    std::getline(fields, product, ',');
    std::getline(fields, units, ',');
    std::getline(fields, price, ',');
    std::int64_t count = std::stoll(units);
    std::int64_t revenue = count * parseCents(price);
    Region &region = regions[name];
    region.name = name;
    region.revenue += revenue;
    region.units += count;
    region.productRevenue[product] += revenue;
  }
  std::vector<const Region *> sorted;
  for (const auto &entry : regions)
    sorted.push_back(&entry.second);
  std::sort(sorted.begin(), sorted.end(), [](const Region *a, const Region *b) {
    return a->revenue != b->revenue ? a->revenue > b->revenue
                                    : a->name < b->name;
  });
  for (const Region *region : sorted) {
    auto top = std::max_element(
        region->productRevenue.begin(), region->productRevenue.end(),
        [](const auto &a, const auto &b) { return a.second < b.second; });
    std::printf("%s %lld.%02lld %lld %s\n", region->name.c_str(),
                static_cast<long long>(region->revenue / 100),
                static_cast<long long>(region->revenue % 100),
                static_cast<long long>(region->units), top->first.c_str());
  }
}
