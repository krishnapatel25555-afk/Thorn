# 04 Longest Collatz chain

Read an integer `n` (2 ≤ n ≤ 1000000). The Collatz chain of `s` repeatedly applies
`s → s/2` (even) or `s → 3s+1` (odd) until it reaches 1. Its length counts every term including
`s` and the final 1 (the chain of 1 has length 1; of 3 has length 8).

Among all starts `1 ≤ s < n`, print `s length` for the longest chain (smallest `s` on ties).
Intermediate values fit in a signed 64-bit integer.

### Example input
```
10
```
### Example output
```
9 20
```
