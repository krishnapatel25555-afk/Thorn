#include <algorithm>
#include <array>
#include <iostream>
#include <map>
#include <string>
#include <vector>

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  const std::array<std::string, 4> levels = {"ERROR", "WARN", "INFO", "DEBUG"};
  std::array<long long, 4> levelCounts{};
  std::array<long long, 24> hourCounts{};
  std::map<std::string, long long> errors;
  std::string line;
  while (std::getline(std::cin, line)) {
    if (line.size() < 20)
      continue;
    int hour = (line[11] - '0') * 10 + (line[12] - '0');
    std::size_t levelEnd = line.find(' ', 20);
    std::string level = line.substr(20, levelEnd - 20);
    std::size_t index =
        std::find(levels.begin(), levels.end(), level) - levels.begin();
    ++levelCounts[index];
    ++hourCounts[hour];
    if (index == 0)
      ++errors[line.substr(levelEnd + 1)];
  }
  for (std::size_t i = 0; i < levels.size(); ++i)
    std::cout << levels[i] << ' ' << levelCounts[i] << '\n';
  int busiest = std::max_element(hourCounts.begin(), hourCounts.end()) -
                hourCounts.begin();
  std::cout << "busiest " << (busiest < 10 ? "0" : "") << busiest << ' '
            << hourCounts[busiest] << '\n';
  std::vector<std::pair<std::string, long long>> ranked(errors.begin(),
                                                        errors.end());
  std::stable_sort(ranked.begin(), ranked.end(),
                   [](const auto &a, const auto &b) { return a.second > b.second; });
  for (std::size_t i = 0; i < ranked.size() && i < 3; ++i)
    std::cout << ranked[i].second << ' ' << ranked[i].first << '\n';
}
