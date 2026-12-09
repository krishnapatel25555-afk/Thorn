#include <iostream>
#include <string>

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  static const struct {
    int value;
    const char *symbol;
  } kNumerals[] = {{1000, "M"}, {900, "CM"}, {500, "D"}, {400, "CD"},
                   {100, "C"},  {90, "XC"},  {50, "L"},  {40, "XL"},
                   {10, "X"},   {9, "IX"},   {5, "V"},   {4, "IV"},
                   {1, "I"}};
  int n;
  std::string out;
  while (std::cin >> n) {
    for (const auto &numeral : kNumerals)
      while (n >= numeral.value) {
        out += numeral.symbol;
        n -= numeral.value;
      }
    out += '\n';
  }
  std::cout << out;
}
