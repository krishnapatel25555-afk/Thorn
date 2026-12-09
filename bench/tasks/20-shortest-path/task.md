# 20 Shortest paths

The first line is `n m`: nodes `1..n` and `m` undirected edges. Then `m` lines `u v w` with integer weight
`w ≥ 0`. Then a line `q` and `q` query lines `s t`. For each query print the length of the shortest path
from `s` to `t`, or `-1` if `t` is unreachable. (n ≤ 20000, m ≤ 100000, q ≤ 20.)

### Example input
```
5 4
1 2 5
2 3 1
1 3 10
3 4 2
4
1 4
4 1
1 1
1 5
```
### Example output
```
8
8
0
-1
```
