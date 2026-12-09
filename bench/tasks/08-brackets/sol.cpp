#include <iostream>
#include <string>
#include <vector>

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  std::string line, out;
  while (std::getline(std::cin, line)) {
    std::vector<char> stack;
    bool balanced = true;
    for (char c : line) {
      char open;
      switch (c) {
      case '(':
      case '[':
      case '{':
        stack.push_back(c);
        continue;
      case ')':
        open = '(';
        break;
      case ']':
        open = '[';
        break;
      case '}':
        open = '{';
        break;
      default:
        continue;
      }
      if (stack.empty() || stack.back() != open) {
        balanced = false;
        break;
      }
      stack.pop_back();
    }
    out += balanced && stack.empty() ? "balanced\n" : "unbalanced\n";
  }
  std::cout << out;
}
