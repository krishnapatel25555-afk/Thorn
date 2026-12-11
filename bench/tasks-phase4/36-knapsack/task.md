# 36 Knapsack

The first line holds a count n and a capacity W, with 1 ≤ W ≤ 200000. Each of the next n lines
holds an item's weight w (1 ≤ w ≤ W) and value v (0 ≤ v ≤ 1000000). Each item can be taken at most
once. Print `best B`, the largest total value of items whose total weight is at most W. Then print
`sum S`: for every capacity c from 0 to W, the largest total value with total weight at most c,
added up.

### Example input
```
4 10
5 10
4 40
6 30
3 50
```
### Example output
```
best 90
sum 560
```
