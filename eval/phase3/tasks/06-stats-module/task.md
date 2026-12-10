# Statistics module

Each line of standard input holds one or more whole numbers separated by single spaces. For each line,
print `n=N mean=M median=D mode=O`. M and D have exactly two decimals. O is the value that occurs most
often, or the smallest of those values when several occur equally often. The median is the middle
value of the sorted numbers, or the mean of the two middle values when N is even.

Organise the program in two files: a module `stats` that provides `mean`, `median` and `mode`, and a
record type `Summary` holding the four results together with a function `summary(xs)` that computes
it; and a main program `main` that reads the input, calls `summary` from `stats` and prints. Reply
with each file in its own code block, each block preceded by a line `FILE: main.th` or
`FILE: stats.th`, the two files placed side by side. If the language has no modules, write a single
file `main.th`.

Example input:

```
3 1 2
4 4 1 2
7
10 -2 3 3 -2
```

Output:

```
n=3 mean=2.00 median=2.00 mode=1
n=4 mean=2.75 median=3.00 mode=4
n=1 mean=7.00 median=7.00 mode=7
n=5 mean=2.40 median=3.00 mode=-2
```
