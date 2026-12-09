#include <iostream>
#include <string>
#include <vector>

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  int generations;
  std::cin >> generations;
  std::vector<std::string> rows;
  std::string line;
  std::getline(std::cin, line);
  while (std::getline(std::cin, line))
    if (!line.empty())
      rows.push_back(line);
  const int h = rows.size();
  const int w = h > 0 ? rows[0].size() : 0;
  std::vector<std::vector<char>> grid(h + 2, std::vector<char>(w + 2, 0));
  for (int r = 0; r < h; ++r)
    for (int c = 0; c < w; ++c)
      grid[r + 1][c + 1] = rows[r][c] == '#';
  auto next = grid;
  for (int g = 0; g < generations; ++g) {
    for (int r = 1; r <= h; ++r)
      for (int c = 1; c <= w; ++c) {
        int neighbours = grid[r - 1][c - 1] + grid[r - 1][c] +
                         grid[r - 1][c + 1] + grid[r][c - 1] + grid[r][c + 1] +
                         grid[r + 1][c - 1] + grid[r + 1][c] +
                         grid[r + 1][c + 1];
        next[r][c] = neighbours == 3 || (grid[r][c] && neighbours == 2);
      }
    grid.swap(next);
  }
  std::string out;
  for (int r = 1; r <= h; ++r) {
    for (int c = 1; c <= w; ++c)
      out += grid[r][c] ? '#' : '.';
    out += '\n';
  }
  std::cout << out;
}
