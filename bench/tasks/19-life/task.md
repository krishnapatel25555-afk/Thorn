# 19 Game of Life

The first line is the number of generations `g` (0 ≤ g ≤ 1000). The remaining lines are a rectangular
grid of `.` (dead) and `#` (alive). Apply Conway's rules `g` times: a live cell with 2 or 3 live
neighbours survives, a dead cell with exactly 3 becomes alive, every other cell is dead. Cells outside the
grid are always dead and the grid never grows. Print the final grid.

### Example input
```
1
.....
..#..
..#..
..#..
.....
```
### Example output
```
.....
.....
.###.
.....
.....
```
