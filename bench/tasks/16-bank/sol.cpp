#include <iostream>
#include <map>
#include <sstream>
#include <string>

namespace {

struct Account {
  long long balance = 0;
  int operations = 0;
};

} // namespace

int main() {
  std::ios::sync_with_stdio(false);
  std::cin.tie(nullptr);
  std::map<std::string, Account> accounts;
  std::string line, out;
  while (std::getline(std::cin, line)) {
    std::istringstream in(line);
    std::string command;
    in >> command;
    if (command == "open") {
      std::string name;
      long long amount;
      in >> name >> amount;
      if (amount < 0) {
        out += "error: invalid amount\n";
      } else if (accounts.count(name)) {
        out += "error: account " + name + " exists\n";
      } else {
        accounts[name] = {amount, 1};
      }
    } else if (command == "deposit" || command == "withdraw") {
      std::string name;
      long long amount;
      in >> name >> amount;
      auto it = accounts.find(name);
      if (amount <= 0) {
        out += "error: invalid amount\n";
      } else if (it == accounts.end()) {
        out += "error: no account " + name + "\n";
      } else if (command == "deposit") {
        it->second.balance += amount;
        ++it->second.operations;
      } else if (it->second.balance < amount) {
        out += "error: insufficient funds in " + name + "\n";
      } else {
        it->second.balance -= amount;
        ++it->second.operations;
      }
    } else if (command == "transfer") {
      std::string from, to;
      long long amount;
      in >> from >> to >> amount;
      auto source = accounts.find(from);
      auto target = accounts.find(to);
      if (amount <= 0) {
        out += "error: invalid amount\n";
      } else if (source == accounts.end()) {
        out += "error: no account " + from + "\n";
      } else if (target == accounts.end()) {
        out += "error: no account " + to + "\n";
      } else if (from == to) {
        out += "error: same account\n";
      } else if (source->second.balance < amount) {
        out += "error: insufficient funds in " + from + "\n";
      } else {
        source->second.balance -= amount;
        target->second.balance += amount;
        ++source->second.operations;
        ++target->second.operations;
      }
    } else if (command == "report") {
      for (const auto &[name, account] : accounts)
        out += name + " " + std::to_string(account.balance) + "\n";
      out += "---\n";
    } else if (command == "history") {
      std::string name;
      in >> name;
      auto it = accounts.find(name);
      if (it == accounts.end())
        out += "error: no account " + name + "\n";
      else
        out += name + " " + std::to_string(it->second.operations) + "\n";
    }
  }
  std::cout << out;
}
