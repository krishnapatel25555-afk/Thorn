# Ledger

Read commands from standard input, one per line, and keep whole-number account balances. Fields are
separated by single spaces.

- `open NAME`: create account NAME with balance 0.
- `deposit NAME AMOUNT`: add AMOUNT to NAME.
- `withdraw NAME AMOUNT`: subtract AMOUNT from NAME.
- `transfer FROM TO AMOUNT`: move AMOUNT from FROM to TO.

A command that fails changes nothing and prints `line N: MESSAGE`, where N is the line's 1-based
number and MESSAGE is the first of these that applies, checked in this order:

1. `unknown command 'WORD'`: the first field is not one of the four commands.
2. `wrong number of fields`: the command has too many or too few fields.
3. `bad amount 'AMOUNT'`: AMOUNT is not a whole number greater than 0.
4. `account NAME exists` for `open`; `no account NAME` for the other commands, naming the first
   account in the command that does not exist.
5. `NAME has only BALANCE`: a withdraw or transfer of more than the balance of the account the money
   leaves.

Blank lines are ignored, but they are counted in N. After the last line, print every account, one
per line, as `NAME BALANCE`, sorted by name comparing character codes (so `Zed` comes before `amy`).

Example input:

```
open alice
open bob
deposit alice 100
withdraw bob 5
transfer alice bob 30
deposit carol 5
open alice
deposit bob abc
pay bob 3
withdraw alice
transfer alice bob 500
```

Output:

```
line 4: bob has only 0
line 6: no account carol
line 7: account alice exists
line 8: bad amount 'abc'
line 9: unknown command 'pay'
line 10: wrong number of fields
line 11: alice has only 70
alice 70
bob 30
```
