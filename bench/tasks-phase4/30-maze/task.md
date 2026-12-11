# 30 Maze

The first line holds h and w, and the next h lines a grid of w characters: `#` is a wall, `.` an
open cell, `S` the start (there is exactly one) and `T` a target. A move goes one cell up, down,
left or right, never into a wall or off the grid; `S` and `T` cells are open. For each target, in
reading order (row by row, left to right), print the fewest moves from S to it, or -1 if it cannot
be reached. Then print `reachable R`, the number of cells reachable from S, S included.

### Example input
```
5 7
S..#..T
.#.#.#.
.#...#.
.####T.
T.....#
```
### Example output
```
10
10
4
reachable 24
```
