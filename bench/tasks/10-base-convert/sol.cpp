#include <algorithm>
#include <cstdint>
#include <iostream>
#include <string>

namespace {

const std::string kDigits = "0123456789abcdefghijklmnopqrstuvwxyz";

}

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  std::string text, out;
  int from, to;
  while (std::cin >> text >> from >> to) {
    std::uint64_t value = 0;
    for (char c : text)
      value = value * from + kDigits.find(c);
    std::string digits;
    do {
      digits += kDigits[value % to];
      value /= to;
    } while (value > 0);
    std::reverse(digits.begin(), digits.end());
    out += digits;
    out += '\n';
  }
  std::cout << out;
}
