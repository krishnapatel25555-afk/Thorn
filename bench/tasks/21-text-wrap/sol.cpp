#include <iostream>
#include <sstream>
#include <string>
#include <vector>

namespace {

void wrap(const std::vector<std::string> &words, std::size_t width,
          std::string &out) {
  std::size_t length = 0;
  for (std::size_t i = 0; i < words.size(); ++i) {
    if (i == 0) {
      length = words[i].size();
    } else if (length + 1 + words[i].size() <= width) {
      out += ' ';
      length += 1 + words[i].size();
    } else {
      out += '\n';
      length = words[i].size();
    }
    out += words[i];
  }
  out += '\n';
}

} // namespace

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  std::size_t width;
  std::cin >> width;
  std::string line, out;
  std::getline(std::cin, line);
  std::vector<std::string> words;
  bool first = true;
  auto flush = [&] {
    if (words.empty())
      return;
    if (!first)
      out += '\n';
    wrap(words, width, out);
    first = false;
    words.clear();
  };
  while (std::getline(std::cin, line)) {
    std::istringstream in(line);
    std::string word;
    bool blank = true;
    while (in >> word) {
      words.push_back(word);
      blank = false;
    }
    if (blank)
      flush();
  }
  flush();
  std::cout << out;
}
