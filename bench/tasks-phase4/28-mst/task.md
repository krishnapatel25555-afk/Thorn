# 28 Minimum spanning forest

The first line holds n and m: a graph has nodes 1 to n and m undirected edges. Each of the next m
lines holds an edge `u v w` with weight w ≥ 1 (there may be parallel edges). Find a minimum spanning
forest: a set of edges with the smallest total weight that connects every pair of nodes the graph
connects. Print:

- `weight W`: its total weight
- `edges E`: how many edges it has
- `components C`: how many connected components the graph has (an isolated node is one)
- `max M`: the largest weight in it, or 0 if it has no edges

Every minimum spanning forest gives the same four numbers.

### Example input
```
6 7
1 2 4
2 3 1
1 3 3
3 2 2
4 5 7
5 4 7
3 1 3
```
### Example output
```
weight 11
edges 3
components 3
max 7
```
