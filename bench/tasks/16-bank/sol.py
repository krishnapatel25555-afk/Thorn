import sys


class Bank:
    def __init__(self):
        self.balances = {}
        self.history = {}

    def record(self, *names):
        for name in names:
            self.history[name] += 1

    def open(self, name, amount):
        if amount < 0:
            return "error: invalid amount"
        if name in self.balances:
            return f"error: account {name} exists"
        self.balances[name] = amount
        self.history[name] = 0
        self.record(name)

    def deposit(self, name, amount):
        if amount <= 0:
            return "error: invalid amount"
        if name not in self.balances:
            return f"error: no account {name}"
        self.balances[name] += amount
        self.record(name)

    def withdraw(self, name, amount):
        if amount <= 0:
            return "error: invalid amount"
        if name not in self.balances:
            return f"error: no account {name}"
        if self.balances[name] < amount:
            return f"error: insufficient funds in {name}"
        self.balances[name] -= amount
        self.record(name)

    def transfer(self, source, target, amount):
        if amount <= 0:
            return "error: invalid amount"
        if source not in self.balances:
            return f"error: no account {source}"
        if target not in self.balances:
            return f"error: no account {target}"
        if source == target:
            return "error: same account"
        if self.balances[source] < amount:
            return f"error: insufficient funds in {source}"
        self.balances[source] -= amount
        self.balances[target] += amount
        self.record(source, target)

    def report(self):
        lines = [f"{name} {self.balances[name]}" for name in sorted(self.balances)]
        lines.append("---")
        return "\n".join(lines)

    def show_history(self, name):
        if name not in self.balances:
            return f"error: no account {name}"
        return f"{name} {self.history[name]}"


def main():
    bank = Bank()
    out = []
    for line in sys.stdin.read().splitlines():
        command, *args = line.split()
        if command == "report":
            result = bank.report()
        elif command == "history":
            result = bank.show_history(*args)
        elif command == "transfer":
            result = bank.transfer(args[0], args[1], int(args[2]))
        else:
            result = getattr(bank, command)(args[0], int(args[1]))
        if result:
            out.append(result)
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
