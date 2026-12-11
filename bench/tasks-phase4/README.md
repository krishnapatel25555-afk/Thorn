# Phase 4 tasks

Sixteen larger tasks added in Phase 4 to test the compiler on more varied work than the 22 Phase 1
tasks. The first six (23–28), added in #33, are an interpreter, a parser, dynamic programming,
floating-point clustering, a report over joined tables, and a graph algorithm. The second six
(29–34) add backtracking recursion, a grid search, big-number arithmetic, a cache built from linked
lists in arrays, a dependency order with a heap of strings, and dense integer matrix arithmetic.
The third group (35–38) adds string search, a dynamic program walked downwards, a trie kept in flat
lists, and 64-bit modular arithmetic.
They measure speed, peak memory and build time; they are not part of the token report, and they
are not held out for language decisions.

| task | what it exercises | large input (`tests/3.in`) |
|---|---|---|
| [23-vm](23-vm/task.md) | an interpreter loop: `match` on small ints, a list used as a stack, 35.8 million instructions | 1.3 KB program |
| [24-json](24-json/task.md) | a character-by-character state machine over UTF-8 text, escapes, a map of keys | 8.4 MB document |
| [25-edit-distance](25-edit-distance/task.md) | nested dynamic-programming loops over lists and string indexes | 1,200 pairs, 0.4 MB |
| [26-kmeans](26-kmeans/task.md) | 64-bit float arithmetic and parsing 300,000 decimals | 150,000 points, 2.5 MB |
| [27-orders](27-orders/task.md) | CSV parsing, a join, seven maps, sorting by tuple keys | 162,000 lines, 5.5 MB |
| [28-mst](28-mst/task.md) | parsing 1.5 million integers, sorting 500,000 tuples, union-find | 500,000 edges, 9.7 MB |
| [29-nqueens](29-nqueens/task.md) | deep recursion on bit masks: 11.3 million calls | 15 board sizes |
| [30-maze](30-maze/task.md) | breadth-first search over a grid held as one string, a list used as a queue | 1500×1500 grid, 2.3 MB |
| [31-bigint](31-bigint/task.md) | lists of base-10^9 limbs: multiplying and adding with carries, digit sums | 6 queries, up to 16,326 digits |
| [32-lru](32-lru/task.md) | a map from keys to slots and a doubly linked list kept in four int lists | 1,000,000 operations, 13.9 MB |
| [33-topo](33-topo/task.md) | a graph keyed by strings, in-degree counts, a min-heap of strings | 80,004 packages, 2.2 MB |
| [34-matmul](34-matmul/task.md) | a triple loop over lists of int lists, with checked arithmetic | two 400×400 matrices, 1.1 MB |
| [35-kmp](35-kmp/task.md) | Knuth–Morris–Pratt search: a failure table and a character-by-character scan | 24 patterns in a 1,000,000-letter text |
| [36-knapsack](36-knapsack/task.md) | a 0/1 knapsack: a descending range loop indexing the list at an offset | 400 items, capacity 100,000 |
| [37-trie](37-trie/task.md) | a trie in flat int lists that grow by 26 slots a node, walked per letter | 60,000 words, 200,000 prefixes |
| [38-primality](38-primality/task.md) | Miller–Rabin with modular powers, loops over small list literals | 400,000 numbers below 3·10⁹ |

Each task has `task.md`, solutions in Python, Rust, C++ and Thorn, and three tests: `1` is the
example in `task.md`, `2` a medium input and `3` the large input used for timing.

- **Inputs.** `cargo run --release -p thorn-scorecard --bin gen-inputs` writes every `tests/3.in`
  from fixed seeds ([inputs.rs](../scorecard/src/inputs.rs)); they are too large to
  commit. `--medium` rewrites the committed `tests/2.in`, and `--check` fails if a file on disk
  differs from what the generator writes. The golden tests (`cargo test`) include the same
  generators: they fail if a `2.in` differs, and write any `3.in` that is missing or stale before
  checking every solution against it, so CI covers the large inputs too.
- **Expected outputs** come from agreement of the Python, Rust and C++ solutions
  (`python bench/run.py consensus`); all 48 fixtures agreed 3 of 3. The outputs are small, so all
  of them are committed, the large ones included, and they pin the generated inputs.
- **Baselines** are written the way a strong engineer would ship them: Rust and C++ read all of
  standard input once, use the standard hash maps and sorts, and parse in one pass. None uses
  unsafe code, extra crates or threads.
- **The Thorn solutions** were written by the agent that then optimized the compiler (Claude Opus
  5.5), in the style of the Phase 1 solutions, and committed before any compiler change aimed at
  them. They are frozen: a later change to a `sol.th` must be disclosed in the report that uses it.

`target/release/scorecard --suite phase4` times them against C++ and Rust; `bench/run.py` and the
golden tests check them like the Phase 1 tasks.
