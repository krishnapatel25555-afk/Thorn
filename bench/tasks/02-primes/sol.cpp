#include <cstdint>
#include <iostream>
#include <vector>

int main() {
  int n;
  std::cin >> n;
  std::vector<bool> composite(n + 1);
  std::uint64_t count = 0, sum = 0;
  for (std::int64_t i = 2; i <= n; ++i) {
    if (composite[i])
      continue;
    ++count;
    sum += i;
    for (std::int64_t j = i * i; j <= n; j += i)
      composite[j] = true;
  }
  std::cout << count << ' ' << sum << '\n';
}
