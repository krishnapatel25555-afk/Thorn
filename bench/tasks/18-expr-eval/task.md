# 18 Expression trees

Every input line is an arithmetic expression over non-negative integer literals, binary `+ - * /`,
unary minus and parentheses. Spaces may appear between any tokens. Unary minus binds tightest, then
`* /`, then `+ -`; binary operators are left-associative. `/` is integer division truncating toward zero.

Print the expression as a fully parenthesised prefix tree, then ` = `, then its value. Binary nodes print
as `(op left right)`, unary minus as `(neg x)`, literals as their digits. If a division by zero happens
anywhere, print `error` instead of the value. Values always fit in a signed 64-bit integer.

### Example input
```
1 + 2 * 3
(1+2)*3
-4 / 3
7 - -2
10/(5-5)
2*-(3+4)
8 / 2 / 2
```
### Example output
```
(+ 1 (* 2 3)) = 7
(* (+ 1 2) 3) = 9
(/ (neg 4) 3) = -1
(- 7 (neg 2)) = 9
(/ 10 (- 5 5)) = error
(* 2 (neg (+ 3 4))) = -14
(/ (/ 8 2) 2) = 2
```
