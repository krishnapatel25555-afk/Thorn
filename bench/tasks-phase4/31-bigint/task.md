# 31 Big numbers

The first line holds a count k, and each of the next k lines a query:

- `fact n`: n! (n factorial, with 0! = 1)
- `fib n`: the n-th Fibonacci number, with fib 0 = 0 and fib 1 = 1
- `pow a b`: a to the power b

with 0 ≤ n, b ≤ 100000 and 1 ≤ a < 10^9. For each query print `digits D sum S`: how many decimal
digits the exact result has, and the sum of those digits.

### Example input
```
4
fact 10
fib 10
pow 2 100
fact 0
```
### Example output
```
digits 7 sum 27
digits 2 sum 10
digits 31 sum 115
digits 1 sum 1
```
