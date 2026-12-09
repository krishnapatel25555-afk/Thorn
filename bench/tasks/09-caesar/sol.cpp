#include <iostream>
#include <string>

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  int k;
  std::cin >> k;
  k = (k % 26 + 26) % 26;
  std::string line, out;
  std::getline(std::cin, line);
  while (std::getline(std::cin, line)) {
    for (char &c : line) {
      if (c >= 'a' && c <= 'z')
        c = 'a' + (c - 'a' + k) % 26;
      else if (c >= 'A' && c <= 'Z')
        c = 'A' + (c - 'A' + k) % 26;
    }
    out += line;
    out += '\n';
  }
  std::cout << out;
}
