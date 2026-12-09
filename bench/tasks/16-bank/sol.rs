use std::collections::BTreeMap;
use std::io::{BufWriter, Write};

struct Account {
    balance: i64,
    operations: u32,
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut accounts: BTreeMap<&str, Account> = BTreeMap::new();
    for line in input.lines() {
        let args: Vec<&str> = line.split_whitespace().collect();
        let amount = |i: usize| args[i].parse::<i64>().unwrap();
        match args[0] {
            "open" => {
                let (name, amount) = (args[1], amount(2));
                if amount < 0 {
                    writeln!(out, "error: invalid amount").unwrap();
                } else if accounts.contains_key(name) {
                    writeln!(out, "error: account {name} exists").unwrap();
                } else {
                    accounts.insert(
                        name,
                        Account {
                            balance: amount,
                            operations: 1,
                        },
                    );
                }
            }
            "deposit" => {
                let (name, amount) = (args[1], amount(2));
                if amount <= 0 {
                    writeln!(out, "error: invalid amount").unwrap();
                } else if let Some(account) = accounts.get_mut(name) {
                    account.balance += amount;
                    account.operations += 1;
                } else {
                    writeln!(out, "error: no account {name}").unwrap();
                }
            }
            "withdraw" => {
                let (name, amount) = (args[1], amount(2));
                if amount <= 0 {
                    writeln!(out, "error: invalid amount").unwrap();
                } else if let Some(account) = accounts.get_mut(name) {
                    if account.balance < amount {
                        writeln!(out, "error: insufficient funds in {name}").unwrap();
                    } else {
                        account.balance -= amount;
                        account.operations += 1;
                    }
                } else {
                    writeln!(out, "error: no account {name}").unwrap();
                }
            }
            "transfer" => {
                let (from, to, amount) = (args[1], args[2], amount(3));
                if amount <= 0 {
                    writeln!(out, "error: invalid amount").unwrap();
                } else if !accounts.contains_key(from) {
                    writeln!(out, "error: no account {from}").unwrap();
                } else if !accounts.contains_key(to) {
                    writeln!(out, "error: no account {to}").unwrap();
                } else if from == to {
                    writeln!(out, "error: same account").unwrap();
                } else if accounts[from].balance < amount {
                    writeln!(out, "error: insufficient funds in {from}").unwrap();
                } else {
                    let source = accounts.get_mut(from).unwrap();
                    source.balance -= amount;
                    source.operations += 1;
                    let target = accounts.get_mut(to).unwrap();
                    target.balance += amount;
                    target.operations += 1;
                }
            }
            "report" => {
                for (name, account) in &accounts {
                    writeln!(out, "{name} {}", account.balance).unwrap();
                }
                writeln!(out, "---").unwrap();
            }
            "history" => match accounts.get(args[1]) {
                Some(account) => writeln!(out, "{} {}", args[1], account.operations).unwrap(),
                None => writeln!(out, "error: no account {}", args[1]).unwrap(),
            },
            _ => {}
        }
    }
}
