#include <algorithm>
#include <iostream>
#include <sstream>
#include <string>
#include <vector>

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  std::string line, out;
  while (std::getline(std::cin, line)) {
    std::istringstream words(line);
    std::vector<std::string> list;
    std::string word;
    while (words >> word)
      list.push_back(word);
    std::reverse(list.begin(), list.end());
    for (std::size_t i = 0; i < list.size(); ++i) {
      if (i > 0)
        out += ' ';
      out += list[i];
    }
    out += '\n';
  }
  std::cout << out;
}
