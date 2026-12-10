# Expression evaluator

Each line of standard input is an arithmetic expression over whole numbers with `+ - * /`,
parentheses and spaces. Evaluate it and print the result, or print `error: MESSAGE`.

Grammar, with the usual precedence; operators of equal precedence group left to right:

```
expr   = term (('+' | '-') term)*
term   = factor (('*' | '/') factor)*
factor = NUMBER | '-' factor | '(' expr ')'
```

NUMBER is one or more decimal digits. `/` divides rounding toward negative infinity. Spaces may appear
between tokens and are ignored. An invalid line has exactly one problem, reported as:

- `division by zero`;
- `unexpected 'C' at P`: a character C that cannot appear at that point, where P is its 1-based
  position in the line;
- `unexpected end`: the line ends where a number, `-` or `(` is needed, or before a `)` closes an
  open `(`.

Example input:

```
1 + 2 * 3
(1 + 2) * 3
7 / -2
-(4 - 10) / 3
2 * (3 + 4
2 + * 3
10 / (5 - 5)
12 13
```

Output:

```
7
9
-4
2
error: unexpected end
error: unexpected '*' at 5
error: division by zero
error: unexpected '1' at 4
```
