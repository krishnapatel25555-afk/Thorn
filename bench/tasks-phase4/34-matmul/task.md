# 34 Matrix product

The first line holds n; the next n lines hold the rows of an n×n integer matrix A, and the n lines
after them the rows of B, with entries from -99 to 99 separated by spaces. Let C = A×B. Print
`trace T` (the sum of C's diagonal), `sum S` (the sum of all its entries) and `row R1 R2 ...`: the
first row of C, or its first ten entries when it is longer.

### Example input
```
2
1 2
3 4
5 6
7 -8
```
### Example output
```
trace 5
sum 38
row 19 -10
```
