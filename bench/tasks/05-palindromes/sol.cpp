#include <cctype>
#include <iostream>
#include <string>

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  std::string line, out;
  while (std::getline(std::cin, line)) {
    std::string clean;
    for (unsigned char c : line)
      if (std::isalnum(c))
        clean += static_cast<char>(std::tolower(c));
    bool palindrome = true;
    for (std::size_t i = 0, j = clean.size(); i + 1 < j; ++i, --j)
      if (clean[i] != clean[j - 1]) {
        palindrome = false;
        break;
      }
    out += palindrome ? "yes\n" : "no\n";
  }
  std::cout << out;
}
