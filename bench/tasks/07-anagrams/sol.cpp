#include <algorithm>
#include <iostream>
#include <map>
#include <string>
#include <vector>

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  std::map<std::string, std::vector<std::string>> groups;
  std::string word;
  while (std::cin >> word) {
    std::string key = word;
    std::sort(key.begin(), key.end());
    groups[key].push_back(word);
  }
  std::vector<std::vector<std::string>> result;
  for (auto &entry : groups) {
    auto &words = entry.second;
    if (words.size() < 2)
      continue;
    std::sort(words.begin(), words.end());
    result.push_back(std::move(words));
  }
  std::sort(result.begin(), result.end());
  std::string out;
  for (const auto &words : result) {
    for (std::size_t i = 0; i < words.size(); ++i) {
      if (i > 0)
        out += ' ';
      out += words[i];
    }
    out += '\n';
  }
  std::cout << out;
}
