# 16 Bank accounts

Process one command per line. Names are ASCII letters; amounts are integers (possibly negative in the
input). Successful commands print nothing unless stated. Checks happen in the order listed, and the
first failing check prints its error line and skips the command.

- `open NAME AMOUNT`: amount < 0 → `error: invalid amount`; account exists → `error: account NAME exists`;
  otherwise create the account with that balance.
- `deposit NAME AMOUNT`: amount ≤ 0 → `error: invalid amount`; no such account → `error: no account NAME`;
  otherwise add.
- `withdraw NAME AMOUNT`: amount ≤ 0 → `error: invalid amount`; no such account → `error: no account NAME`;
  balance < amount → `error: insufficient funds in NAME`; otherwise subtract.
- `transfer FROM TO AMOUNT`: amount ≤ 0 → `error: invalid amount`; `error: no account FROM`;
  `error: no account TO`; FROM equals TO → `error: same account`; `error: insufficient funds in FROM`;
  otherwise move the money.
- `report`: print `NAME BALANCE` for every account sorted by name, then a line `---`.
- `history NAME`: no such account → `error: no account NAME`; otherwise print `NAME n`, where `n` counts
  the successful operations involving the account (open, deposit, withdraw, and each side of a transfer).

### Example input
```
open alice 100
open bob 50
deposit alice 25
withdraw bob 80
transfer alice bob 60
open alice 5
deposit carol 10
withdraw alice -3
report
history alice
history bob
```
### Example output
```
error: insufficient funds in bob
error: account alice exists
error: no account carol
error: invalid amount
alice 65
bob 110
---
alice 3
bob 2
```
