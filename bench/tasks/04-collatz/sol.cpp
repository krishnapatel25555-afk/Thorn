#include <cstdint>
#include <iostream>
#include <vector>

int main() {
  int n;
  std::cin >> n;
  std::vector<std::uint32_t> length(n, 0);
  length[1] = 1;
  int best = 1;
  for (int s = 2; s < n; ++s) {
    std::int64_t x = s;
    std::uint32_t steps = 0;
    while (x >= s) {
      x = (x & 1) ? 3 * x + 1 : x / 2;
      ++steps;
    }
    length[s] = steps + length[x];
    if (length[s] > length[best])
      best = s;
  }
  std::cout << best << ' ' << length[best] << '\n';
}
