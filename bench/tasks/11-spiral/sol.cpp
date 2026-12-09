#include <iostream>
#include <vector>

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  int rows, cols;
  std::cin >> rows >> cols;
  std::vector<std::vector<long long>> grid(rows, std::vector<long long>(cols));
  for (auto &row : grid)
    for (auto &cell : row)
      std::cin >> cell;
  std::vector<long long> order;
  int top = 0, bottom = rows - 1, left = 0, right = cols - 1;
  while (top <= bottom && left <= right) {
    for (int c = left; c <= right; ++c)
      order.push_back(grid[top][c]);
    for (int r = top + 1; r <= bottom; ++r)
      order.push_back(grid[r][right]);
    if (top < bottom)
      for (int c = right - 1; c >= left; --c)
        order.push_back(grid[bottom][c]);
    if (left < right)
      for (int r = bottom - 1; r > top; --r)
        order.push_back(grid[r][left]);
    ++top;
    --bottom;
    ++left;
    --right;
  }
  for (std::size_t i = 0; i < order.size(); ++i)
    std::cout << (i > 0 ? " " : "") << order[i];
  std::cout << '\n';
}
