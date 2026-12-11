# 26 K-means

The first line holds n, k and t. Each of the next n lines holds a point: two decimal numbers x and y.
Cluster the points with t rounds of k-means, in 64-bit floating point:

- The k centroids start at the first k points.
- In each round, assign every point to its nearest centroid: the one with the smallest
  `(x-cx)*(x-cx)+(y-cy)*(y-cy)`, computed in that order, the lowest index winning a tie. Then move
  each centroid that has points to the mean of its points: the sums of their x and of their y, each
  added up in input order starting from 0, divided by the count. A centroid with no points stays.

After t rounds, print for each centroid `x y n`: its coordinates with three decimals and the number
of points the last round assigned to it. Then print `sse S`: the sum, in input order, of each point's
distance (the expression above) to the centroid the last round assigned it to, measured before that
round moved the centroids, with three decimals. n ≥ k ≥ 1 and t ≥ 1.

### Example input
```
6 2 3
0 0
10 10
1 0
0 1
9 10
10 9
```
### Example output
```
0.333 0.333 3
9.667 9.667 3
sse 2.667
```
