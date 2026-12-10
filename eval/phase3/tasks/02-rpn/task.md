# RPN calculator

Each line of standard input is an expression in reverse Polish notation, with tokens separated by
single spaces. Evaluate each line with a stack of whole numbers and print one line for it. Blank lines
print nothing.

- A number, optionally with a leading `-` such as `-12`: push it.
- `+ - * / %`: pop b, then pop a, and push a OP b. `/` divides rounding toward negative infinity, and
  `%` gives the remainder with the sign of the divisor, as in Python (`7 -2 /` is -4, `7 -2 %` is -1).
- `max`, `min`: pop b, then a, and push the larger or the smaller.
- `neg`: pop a and push -a.
- `dup`: push a copy of the top value. `swap`: exchange the top two values.

Print the one value left on the stack. If something goes wrong, print `error: MESSAGE` instead and
stop evaluating the line:

- `stack underflow`: an operation needs more values than the stack holds;
- `division by zero`: `/` or `%` with b equal to 0;
- `unknown token 'TOKEN'`: a token that is none of the above;
- `N values left`: the line ends with N values on the stack, N not 1 (including `0 values left`).

Example input:

```
3 4 + 2 *
5 1 2 + 4 * + 3 -
7 -2 /
7 -2 %
1 +
4 0 /
2 3 foo
1 2
2 dup * neg 10 max
9 4 swap -
```

Output:

```
14
14
-4
-1
error: stack underflow
error: division by zero
error: unknown token 'foo'
error: 2 values left
10
-5
```
