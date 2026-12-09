#include <algorithm>
#include <cstdio>
#include <iostream>
#include <map>
#include <string>
#include <utility>
#include <vector>

namespace {

struct Student {
  long long total = 0;
  long long count = 0;
  double average() const { return static_cast<double>(total) / count; }
};

struct Best {
  int score = -1;
  std::string name;
};

} // namespace

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  std::map<std::string, Student> students;
  std::map<std::string, Best> subjects;
  std::string line;
  while (std::getline(std::cin, line)) {
    std::size_t first = line.find(',');
    std::size_t second = line.find(',', first + 1);
    if (second == std::string::npos)
      continue;
    std::string name = line.substr(0, first);
    std::string subject = line.substr(first + 1, second - first - 1);
    int score = std::stoi(line.substr(second + 1));
    Student &student = students[name];
    student.total += score;
    ++student.count;
    Best &best = subjects[subject];
    if (score > best.score || (score == best.score && name < best.name))
      best = {score, name};
  }
  std::vector<std::pair<std::string, double>> averages;
  for (const auto &[name, student] : students)
    averages.emplace_back(name, student.average());
  std::stable_sort(averages.begin(), averages.end(),
                   [](const auto &a, const auto &b) { return a.second > b.second; });
  for (const auto &[name, average] : averages)
    std::printf("%s %.2f\n", name.c_str(), average);
  std::printf("---\n");
  for (const auto &[subject, best] : subjects)
    std::printf("%s %s %d\n", subject.c_str(), best.name.c_str(), best.score);
}
