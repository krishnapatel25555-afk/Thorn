#include <algorithm>
#include <iostream>
#include <iterator>
#include <string>
#include <unordered_map>
#include <utility>
#include <vector>

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  std::string text((std::istreambuf_iterator<char>(std::cin)),
                   std::istreambuf_iterator<char>());
  std::unordered_map<std::string, int> counts;
  std::string word;
  for (char c : text) {
    if (c >= 'A' && c <= 'Z')
      c += 'a' - 'A';
    if (c >= 'a' && c <= 'z') {
      word += c;
    } else if (!word.empty()) {
      ++counts[word];
      word.clear();
    }
  }
  if (!word.empty())
    ++counts[word];
  std::vector<std::pair<std::string, int>> entries(counts.begin(),
                                                   counts.end());
  auto byFrequency = [](const auto &a, const auto &b) {
    return a.second != b.second ? a.second > b.second : a.first < b.first;
  };
  std::size_t top = std::min<std::size_t>(10, entries.size());
  std::partial_sort(entries.begin(), entries.begin() + top, entries.end(),
                    byFrequency);
  for (std::size_t i = 0; i < top; ++i)
    std::cout << entries[i].first << ' ' << entries[i].second << '\n';
}
