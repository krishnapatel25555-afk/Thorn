# 32 LRU cache

The first line holds a capacity c ≥ 1 and a count n, and each of the next n lines an operation on a
cache that holds at most c entries:

- `put k v`: set key k to value v, making the entry the most recently used. If k is new and the
  cache is full, first remove the least recently used entry (an eviction).
- `get k`: look k up; an entry that is found becomes the most recently used.

Keys and values are integers from 0 to 10^9. Print `hits H` (gets that found their key), `misses M`,
`sum S` (the values the hits found), `evictions E`, and `recent K1 K2 ...`: the keys of the cache's
ten most recently used entries (all of them when it holds fewer), most recent first.

### Example input
```
2 9
put 1 10
put 2 20
get 1
put 3 30
get 2
get 3
put 1 11
get 1
get 4
```
### Example output
```
hits 3
misses 2
sum 51
evictions 1
recent 1 3
```
