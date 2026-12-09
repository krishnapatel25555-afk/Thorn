const lines = require("fs").readFileSync(0, "utf8").split("\n").filter(Boolean);
const accounts = new Map();
const out = [];

const deposit = (name, amount) => {
  const account = accounts.get(name);
  account.balance += amount;
  account.ops++;
};

for (const line of lines) {
  const [command, ...args] = line.split(" ");
  if (command === "open") {
    const [name, amount] = [args[0], Number(args[1])];
    if (amount < 0) out.push("error: invalid amount");
    else if (accounts.has(name)) out.push(`error: account ${name} exists`);
    else accounts.set(name, { balance: amount, ops: 1 });
  } else if (command === "deposit") {
    const [name, amount] = [args[0], Number(args[1])];
    if (amount <= 0) out.push("error: invalid amount");
    else if (!accounts.has(name)) out.push(`error: no account ${name}`);
    else deposit(name, amount);
  } else if (command === "withdraw") {
    const [name, amount] = [args[0], Number(args[1])];
    if (amount <= 0) out.push("error: invalid amount");
    else if (!accounts.has(name)) out.push(`error: no account ${name}`);
    else if (accounts.get(name).balance < amount)
      out.push(`error: insufficient funds in ${name}`);
    else deposit(name, -amount);
  } else if (command === "transfer") {
    const [from, to, amount] = [args[0], args[1], Number(args[2])];
    if (amount <= 0) out.push("error: invalid amount");
    else if (!accounts.has(from)) out.push(`error: no account ${from}`);
    else if (!accounts.has(to)) out.push(`error: no account ${to}`);
    else if (from === to) out.push("error: same account");
    else if (accounts.get(from).balance < amount)
      out.push(`error: insufficient funds in ${from}`);
    else {
      deposit(from, -amount);
      deposit(to, amount);
    }
  } else if (command === "report") {
    for (const name of [...accounts.keys()].sort()) {
      out.push(`${name} ${accounts.get(name).balance}`);
    }
    out.push("---");
  } else if (command === "history") {
    const name = args[0];
    if (!accounts.has(name)) out.push(`error: no account ${name}`);
    else out.push(`${name} ${accounts.get(name).ops}`);
  }
}
console.log(out.join("\n"));
