# Phase 4: builds faster than Rust's, and ten more tasks

On the `phase-4/build-time` branch, Thorn builds all 38 benchmark programs in less time than g++
takes for the C++ baselines, and 27 of the 38 in less time than rustc takes for the Rust baselines;
main (`2a3945f`) does that for 19 and 2. Over the 38 tasks a build takes 0.53× C++'s time and
0.85× Rust's (geometric means; main 0.96× and 1.54×).

Run time and peak memory are about where they were: 10 of the 38 tasks are at or below Rust in
both (main 11), at 1.45× Rust's time and 1.01× its memory (main 1.46× and 1.03×). Counting build
time as well, 8 tasks are at or below Rust in all three (main 1), and 14 at or below C++ (main 7).

The corpus grows from 28 tasks to 38 with ten new ones (29–38): recursion on bit masks, a grid
search, big numbers, an LRU cache, a dependency order, matrix arithmetic, string search, a
knapsack, a trie and primality testing. On the 16 Phase 4 tasks Thorn takes 1.77× Rust's time and
1.50× its memory, and none is at or below Rust in both: the new tasks found gaps, which the last
section lists with their causes.

## The goals, and where they stand

The owner asked for build times at or below C++'s on at least two thirds of the tasks and at or
below Rust's on at least half, for more speed and less memory against Rust across varied work, and
for new tasks unlike the ones before, to make the results more robust. The Rust compiler's source
could be consulted but not copied; nothing here is taken from it.

| goal | target | branch | main |
|---|---|---|---|
| build time at or below C++ | two thirds of the tasks (26 of 38) | **38 of 38** | 19 |
| build time at or below Rust | half (19 of 38) | **27 of 38** | 2 |
| run time and peak memory at or below Rust | the standing aim: two thirds | 10 of 38 | 11 |
| new tasks of kinds not covered before | more | 10 added, 38 in all | 28 |

The two build-time goals are met, the Rust one by a wide margin (27 against the 19 asked). The
standing aim of beating Rust in every category on two thirds of the tasks is not: run time is the
gap, at 1.25× Rust on the Phase 1 tasks and 1.77× on the Phase 4 ones, and this work did not move
it much. One task changed sides: 10-base-convert, at or below Rust in both on main, takes 1.00×
Rust's time here (2.43 ms against 2.42), because short programs lost a little speed (below).

## How it was measured

`bench/scorecard`, as in [#33](https://github.com/skylarryan212-maker/Thorn/pull/33), on one
machine (Intel Core Ultra 7 265K, Ubuntu, GCC 15.2, rustc 1.100, the shared machine's load noted in
the data), pinned to CPU 4, 11 rounds in randomized order for run time and peak memory and 3 fresh
builds for build time, every program checked against its expected output each round:

```sh
nice -n 10 target/release/scorecard --pin 4 --rounds 11 --build-rounds 3 \
  --thorn main=../thorn-main/target/release/thorn --thorn br=target/release/thorn \
  --json bench/report/phase4-build-scorecard.json
```

`main` is `2a3945f`; `br` is this branch. Build time is the median wall time of building a task's
program from source to executable with an empty executable cache. For Thorn that is the `thorn
build` command (checking, C generation, the C compiler and the link). The runtime compiled once
(below) is kept between builds, as Rust's standard library and C++'s are; the first build on a
machine also compiles it, which the scorecard reports separately as `first_build_ms` (about 0.5 s).
Rust is `rustc -C opt-level=3` with its default parallel code generation; C++ is `g++ -O2`.

All raw numbers are in [phase4-build-scorecard.json](phase4-build-scorecard.json).

## Results

| tasks | | time vs Rust | memory vs Rust | build vs Rust | build vs C++ | at or below Rust in time and memory | build at or below Rust |
|---|---|---:|---:|---:|---:|---:|---:|
| Phase 1 (22) | main | 1.245× | 0.767× | 1.404× | 0.920× | 11 | 2 |
| | branch | 1.254× | 0.756× | 0.739× | 0.484× | 10 | 18 |
| Phase 4 (16) | main | 1.815× | 1.543× | 1.754× | 1.024× | 0 | 0 |
| | branch | 1.768× | 1.497× | 1.020× | 0.596× | 0 | 9 |

Geometric means of the ratios of medians. The first build of a program on a machine with no
compiled runtime takes 511 ms on the branch (main 115 ms); every build after it is as below.

Medians per task (run time in ms, peak memory in MiB, build time in ms):

| task | main ms | main MiB | main build ms | br ms | br MiB | br build ms | cpp ms | cpp MiB | cpp build ms | rs ms | rs MiB | rs build ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 01-fizzbuzz | 0.89 | 1.61 | 114 | 0.94 | 1.61 | 41 | 1.48 | 4.62 | 148 | 0.98 | 2.61 | 98 |
| 02-primes | 10.34 | 6.34 | 138 | 10.48 | 6.34 | 72 | 9.65 | 4.20 | 151 | 10.60 | 6.88 | 106 |
| 03-reverse-words | 3.31 | 1.61 | 121 | 3.31 | 1.61 | 72 | 8.40 | 4.65 | 199 | 4.47 | 2.92 | 127 |
| 04-collatz | 5.24 | 5.58 | 118 | 5.29 | 5.57 | 50 | 5.79 | 7.45 | 150 | 8.61 | 5.93 | 90 |
| 05-palindromes | 4.70 | 1.61 | 129 | 4.79 | 1.61 | 74 | 3.47 | 3.92 | 145 | 2.92 | 2.59 | 114 |
| 06-rle | 2.59 | 1.61 | 148 | 2.78 | 1.61 | 60 | 3.02 | 4.19 | 157 | 4.05 | 3.07 | 113 |
| 07-anagrams | 4.60 | 5.20 | 267 | 4.64 | 5.04 | 124 | 7.09 | 5.92 | 505 | 3.49 | 4.27 | 195 |
| 08-brackets | 3.53 | 1.61 | 213 | 3.71 | 1.61 | 119 | 4.25 | 4.06 | 161 | 3.97 | 2.74 | 107 |
| 09-caesar | 8.48 | 4.11 | 168 | 8.78 | 4.11 | 95 | 4.44 | 4.64 | 145 | 5.03 | 2.73 | 142 |
| 10-base-convert | 2.34 | 1.61 | 174 | 2.43 | 1.61 | 74 | 2.83 | 4.15 | 157 | 2.42 | 2.30 | 152 |
| 11-spiral | 49.75 | 10.16 | 175 | 49.75 | 9.79 | 109 | 5.07 | 5.36 | 189 | 2.45 | 5.56 | 141 |
| 12-roman | 2.26 | 1.61 | 188 | 2.24 | 1.61 | 92 | 2.00 | 4.23 | 145 | 1.74 | 2.14 | 114 |
| 13-word-freq | 21.19 | 24.29 | 212 | 21.63 | 24.29 | 109 | 32.89 | 18.84 | 303 | 26.08 | 11.71 | 172 |
| 14-csv-report | 15.20 | 1.61 | 386 | 14.62 | 1.61 | 187 | 31.67 | 4.08 | 365 | 19.76 | 6.38 | 194 |
| 15-log-analyzer | 12.81 | 1.61 | 289 | 12.66 | 1.61 | 171 | 7.80 | 3.93 | 456 | 7.85 | 9.22 | 184 |
| 16-bank | 9.05 | 1.61 | 303 | 9.15 | 1.61 | 162 | 23.25 | 5.68 | 297 | 15.81 | 3.86 | 185 |
| 17-grades | 6.66 | 3.82 | 401 | 6.71 | 3.82 | 173 | 14.82 | 4.58 | 499 | 6.24 | 3.86 | 195 |
| 18-expr-eval | 3.98 | 1.76 | 264 | 3.78 | 1.76 | 156 | 4.37 | 4.20 | 251 | 4.34 | 2.30 | 155 |
| 19-life | 9.75 | 1.76 | 217 | 9.06 | 1.76 | 145 | 2.03 | 3.94 | 217 | 3.86 | 2.14 | 221 |
| 20-shortest-path | 213.02 | 16.04 | 263 | 214.08 | 14.68 | 174 | 89.10 | 10.09 | 241 | 61.97 | 9.77 | 131 |
| 21-text-wrap | 6.06 | 7.54 | 190 | 6.14 | 6.50 | 115 | 7.37 | 5.67 | 199 | 6.34 | 8.10 | 180 |
| 22-nbody | 6.85 | 1.66 | 218 | 6.86 | 1.66 | 143 | 6.97 | 4.11 | 177 | 5.44 | 2.00 | 124 |
| 23-vm | 69.79 | 1.45 | 321 | 70.02 | 1.45 | 172 | 60.35 | 3.91 | 418 | 49.96 | 2.03 | 192 |
| 24-json | 39.62 | 9.59 | 375 | 39.24 | 9.58 | 210 | 25.39 | 19.41 | 459 | 22.35 | 10.16 | 172 |
| 25-edit-distance | 69.35 | 2.39 | 247 | 67.57 | 2.23 | 135 | 95.85 | 3.92 | 212 | 25.40 | 2.45 | 142 |
| 26-kmeans | 31.26 | 27.54 | 293 | 31.05 | 26.76 | 149 | 29.18 | 8.57 | 204 | 17.64 | 6.87 | 129 |
| 27-orders | 26.43 | 24.67 | 508 | 26.46 | 25.05 | 263 | 28.76 | 11.61 | 686 | 20.13 | 8.82 | 284 |
| 28-mst | 60.86 | 40.82 | 206 | 61.15 | 30.22 | 117 | 52.38 | 22.71 | 246 | 24.52 | 20.16 | 183 |
| 29-nqueens | 52.16 | 1.45 | 144 | 52.15 | 1.45 | 72 | 53.49 | 3.90 | 158 | 51.32 | 1.98 | 95 |
| 30-maze | 37.27 | 29.59 | 234 | 35.67 | 31.50 | 127 | 31.18 | 31.71 | 229 | 27.23 | 26.73 | 129 |
| 31-bigint | 171.66 | 1.61 | 261 | 136.21 | 1.61 | 174 | 52.53 | 3.93 | 255 | 51.12 | 1.98 | 181 |
| 32-lru | 87.24 | 97.00 | 282 | 89.09 | 98.26 | 200 | 44.72 | 20.36 | 286 | 44.52 | 19.35 | 189 |
| 33-topo | 42.57 | 17.10 | 330 | 42.83 | 17.10 | 204 | 39.74 | 20.07 | 349 | 29.66 | 15.68 | 144 |
| 34-matmul | 45.34 | 7.86 | 238 | 42.95 | 6.73 | 165 | 24.28 | 7.32 | 203 | 19.55 | 6.82 | 151 |
| 35-kmp | 104.88 | 3.48 | 211 | 105.40 | 3.48 | 113 | 67.37 | 4.64 | 183 | 68.76 | 3.07 | 125 |
| 36-knapsack | 21.62 | 2.23 | 198 | 21.55 | 2.23 | 128 | 10.61 | 4.54 | 151 | 12.87 | 2.76 | 100 |
| 37-trie | 18.73 | 39.44 | 236 | 17.42 | 38.32 | 155 | 12.47 | 18.87 | 186 | 6.01 | 13.09 | 99 |
| 38-primality | 69.38 | 35.82 | 159 | 68.28 | 35.83 | 88 | 54.38 | 4.07 | 140 | 47.56 | 5.88 | 97 |

main vs C++: at or below on time and memory in 14/38 tasks (01-fizzbuzz, 03-reverse-words, 04-collatz, 06-rle, 07-anagrams, 08-brackets, 10-base-convert, 14-csv-report, 16-bank, 17-grades, 18-expr-eval, 22-nbody, 25-edit-distance, 29-nqueens); time 17/38, memory 26/38; build time 19/38; all three in 7/38; geometric mean 1.157x time, 0.781x memory, 0.962x build time; worst 9.82x time (11-spiral), 8.80x memory (38-primality)

main vs Rust: at or below on time and memory in 11/38 tasks (01-fizzbuzz, 02-primes, 03-reverse-words, 04-collatz, 06-rle, 08-brackets, 10-base-convert, 14-csv-report, 16-bank, 18-expr-eval, 21-text-wrap); time 12/38, memory 23/38; build time 2/38; all three in 1/38; geometric mean 1.459x time, 1.030x memory, 1.542x build time; worst 20.27x time (11-spiral), 6.10x memory (38-primality)

br vs C++: at or below on time and memory in 14/38 tasks (01-fizzbuzz, 03-reverse-words, 04-collatz, 06-rle, 07-anagrams, 08-brackets, 10-base-convert, 14-csv-report, 16-bank, 17-grades, 18-expr-eval, 22-nbody, 25-edit-distance, 29-nqueens); time 17/38, memory 27/38; build time 38/38; all three in 14/38; geometric mean 1.149x time, 0.764x memory, 0.528x build time; worst 9.82x time (11-spiral), 8.80x memory (38-primality)

br vs Rust: at or below on time and memory in 10/38 tasks (01-fizzbuzz, 02-primes, 03-reverse-words, 04-collatz, 06-rle, 08-brackets, 14-csv-report, 16-bank, 18-expr-eval, 21-text-wrap); time 11/38, memory 24/38; build time 27/38; all three in 8/38; geometric mean 1.449x time, 1.008x memory, 0.846x build time; worst 20.27x time (11-spiral), 6.10x memory (38-primality)

## What changed

No benchmark program changed: the 28 earlier programs are main's, and the ten new Thorn programs
(29–38) are as first written, before any compiler change aimed at them. Every gain comes from the
compiler, its C runtime and how it calls the C compiler.

**The runtime compiled once** (`3305ed4`). Most of a build was GCC optimizing the runtime
functions each program used, and parsing the 2,800-line runtime, again for every program. Now
`thorn_rt.h` works three ways: pasted whole, as before; with `THORN_RT_IMPL` it defines the
out-of-line functions and globals once, into `thorn_rt.o`; with `THORN_RT_DECL`, which programs
use, it only declares them, and GCC reads it as a precompiled header. The driver builds both once
per runtime text, C compiler and flags, in a private cache directory beside the executable cache,
under a unique name that it then renames into place. Programs link with `--gc-sections`, so only
the runtime functions they use are kept. Three details keep run time and memory where they were:

- The declarations carry GCC's `leaf` attribute: a runtime function returns to the program only by
  returning, never by calling back into it. Without it, bigint lost the single division it shares
  between `//` and `%` by a value kept in a static, and slowed by 17%; with it, bigint runs 21%
  faster than main.
- Printing a float tested for a power of two with `frexp`, which made every program load the math
  library, half a MiB of peak memory. It now tests the bits; the test matched `frexp` on 40
  million doubles.
- `print_int` formats straight into the output buffer, and base-10 `int()` reads a sign and up to
  18 digits without the general parser; the fast path matched the general one on all 18.4 million
  of 30 million random strings it accepted.

**Two files compiled at the same time** (`0ebe71f`). GCC optimizes a file on one thread, while
rustc compiles a crate in parallel units. A program's type-specialized map insertion and sort
routines are large, and each call does enough work (hashing and probing, or a whole sort) that a
call costs little next to it. `parts.rs` puts them in a second C file that compiles beside the
first. Both files hold the whole program text, so each has every type and small helper as static
copies; the first declares the moved routines, the second defines them and leaves out `main`, so
GCC drops the rest. Nothing is split if a moved routine could reach a variable at file scope.
Measured on the 14 programs it splits, builds fell by 3 to 121 ms (grades 283 → 167 ms, orders
375 → 254 ms) and run times stayed within −3% and +2.6% of a single file. Moving the
copy-on-write helper too cost bigint 49% of its speed (it is also the growth path of `push`), and
moving map lookup cost orders 6%, so neither moves. GCC's own parallel link-time optimization
gained less on these programs and cost 20 to 35 ms on all the others; compiling at `-O1` was 33%
faster but up to 1.9× slower to run.

**Small constant loops unrolled** (`1cd1c1d`). With the runtime compiled apart, GCC's size
estimate stopped unrolling life's 3×3 neighbourhood loop, which lost a fifth of its speed. A range
loop that runs two to four times by construction, such as `range(r-1,r+2)`, now carries
`#pragma GCC unroll`: life runs in 9.5 ms against main's 9.8.

**The input handed over** (`a984fc0`). A program whose one use of `stdin` runs at most once now
takes the input instead of the runtime keeping it until exit, so `stdin.lower` changes it in place
and it is freed when no longer used: peak memory fell on mst (42.3 → 31.4 MB), shortest-path,
text-wrap, matmul and spiral.

**Loops over number literals** (`b4203e3`). `for p in [2,3,5,7]` and maze's
`for n in [v-w,v+w,v-1,v+1]` built a list each time; the elements now go in a C array, evaluated
first and in order. Maze runs 9% faster.

**ord, chr and string append inlined again** (`cba08f5`). Split builds made these per-character
calls real calls, which cost caesar 6%; they are compiled into each program again, for about 2 ms
of build time.

## New tasks

Ten tasks join the 28 (23–28 came in #33), each with Python, Rust, C++ and Thorn solutions, an
example, a committed medium input and a large input generated from a fixed seed
([README](../tasks-phase4/README.md)). Expected outputs come from agreement of Python, Rust and
C++: all 30 new fixtures agreed 3 of 3. The Thorn solutions were written once, before the compiler
changes, and all passed as first written.

| task | what it exercises |
|---|---|
| 29-nqueens | 11.3 million recursive calls on bit masks |
| 30-maze | breadth-first search over a 1500×1500 grid held as one string |
| 31-bigint | lists of base-10⁹ limbs: multiplication and addition with carries |
| 32-lru | a map to slots and a doubly linked list in four int lists, 1,000,000 operations |
| 33-topo | a dependency order over 80,004 packages with a min-heap of strings |
| 34-matmul | a triple loop over two 400×400 int matrices |
| 35-kmp | Knuth–Morris–Pratt search for 24 patterns in a 1,000,000-letter text |
| 36-knapsack | a 0/1 knapsack: a descending loop indexing at an offset, 40 million steps |
| 37-trie | a trie in flat int lists: 60,000 words, 200,000 prefixes |
| 38-primality | Miller–Rabin on 400,000 numbers below 3·10⁹ |

## Correctness

- `cargo fmt`, `cargo clippy --all-targets -- -D warnings` and `cargo test --workspace` pass. The
  golden suite builds 419 programs; with an empty build cache all of them build through the new
  paths (the precompiled runtime, and two files where a program has map insertion or sorts), and
  the debug-allocator builds still compile one whole file, so both ways stay tested.
- The golden suite passes under ASan with UBSan, and under UBSan alone, which keeps the size-class
  allocator; both exercise the precompiled runtime and the two-file builds with the sanitizer flags.
- New golden tests: `small_loops` (unrolled loops: bounds changed inside the loop, empty ranges),
  `stdin_once` (the handed-over input, lower-cased in place) and `literal_loops` (evaluation order,
  `break`, `continue` and `return` inside the loop).
- `parts.rs` has unit tests: what moves, what stays, a routine that reaches a global, and text that
  is not in the generated shape, which is never split.
- Every benchmark program prints the expected output on every fixture in every round.

## Costs and limits

- **The first build** on a machine, or after the compiler's runtime changes, also compiles the
  runtime and its precompiled header: about 0.5 s once. Each cached runtime takes about 9 MB, almost
  all of it the precompiled header; nothing removes old ones yet, as nothing removes old executables.
- **Which routines move** to the second file is a list of names (map insertion and the sorts),
  chosen by measurement on these programs. A map-heavy program whose single insertion GCC had
  inlined into a hot loop pays for a call: lru ran 2.6% slower in the measurement above.
- **Maze's memory rose** (29.4 → 32.1 MB on one run): freeing the 4 MB input raises glibc's
  adaptive mmap threshold, so later large lists grow in the heap, which fragments. With the
  threshold fixed it falls to 26.0 MB, but fixing it for every program would slow those that
  allocate and free large blocks often.
- **Short programs run a little slower than on main**: rle 7.1% (0.18 ms), brackets 5.2%, fizzbuzz
  5.2%, base conversion 3.6%, caesar 3.5%, and 2.1% or less on the other tasks (main against the
  branch in the JSON). A single-file build of the same program is as fast as main, and changing the
  alignment of loops and functions does not move the gap, so it is the boundary itself: GCC no
  longer inlines the runtime's functions into the program, or knows what they leave unchanged.
  Moving small functions back into each program was measured one at a time. `ord`, `chr` and
  string append are back (caesar 3.7% faster, about 2 ms more build). The others were left out:
  the buffered path of output saved 0.1 to 3.2% but added 1 to 2 ms to every build, `str` of an
  int saved fizzbuzz 2%, prepending saved base conversion 0.9% for 7 ms more build time (1.3% for
  13 ms when inlined whole), and integer formatting with line reading made rle slower. Link-time
  optimization would remove the boundary, at 20 to 35 ms more per build.
- **Windows** still compiles one whole file; the precompiled runtime and the two-file builds are
  for Unix, where the build cache is.
- The precompiled header is built for GCC only; with Clang or Zig a build reads the header each
  time. Every measurement here is GCC's: Clang is not installed on this machine, so the Clang paths
  were exercised only by CI.

## Where Thorn trails Rust, and why

Run time is the gap. These are the tasks more than 20% behind Rust in time or memory on the
branch, grouped by cause, with time and memory as multiples of Rust's.

- **Loops the guarded-loop proof does not cover.** It removes the checks from a loop over one
  numeric list indexed by the loop variable, counting up. Edit distance (2.66×) reads two lists at
  `j` and `j+1` and writes one; matmul (2.20×) reads one row and writes another; knapsack (1.67×)
  walks down and indexes at `c-w`. Each pays bounds, copy-on-write and overflow checks per step.
  Extending the proof to several lists, constant offsets and descending loops is the largest run-time
  gain in sight, and it removes safety checks, so it needs a careful soundness argument and review.
- **Every line or token kept as its own string.** `l=stdin.lines` and `stdin.split` keep each piece
  as a string of about 64 bytes, plus 8 in the list, where Rust parses as it reads or keeps slices of
  one buffer: lru (5.08× memory), primality (6.10×), kmeans (3.90×), orders (2.84×), word-freq
  (2.07×), mst (1.50×). The streamed loops of #30 cover `for x in stdin.lines` only; lru, primality,
  edit distance, n-queens and KMP read a header line and then loop over `l[1:n+1]`, a pattern that
  could stream too. Slices of the input, or a smaller string header, would help everywhere.
- **64-bit lists where Rust uses 32 bits.** The trie (2.90× time, 2.93× memory) keeps node numbers in
  `[int]`, eight bytes each; Rust's `Vec<u32>` takes four.
- **Allocation per element.** Shortest path (3.45×) keeps a heap of tuples, each its own block; mst
  (2.49×) sorts 500,000 tuples; bigint (2.66×) rebuilds limb lists with checked arithmetic; life
  (2.35×) builds a list per row per generation.
- **Character-by-character work** through checked string indexing: caesar (1.75×), palindromes
  (1.64×), log analyzer (1.61×), json (1.76×), KMP (1.53×).
- **A different algorithm.** Spiral (20.27×) rotates and transposes the grid where the baselines walk
  it; the Thorn program is frozen as written in Phase 1.

Since nothing here changed a benchmark program, an independent review of the build changes (the
runtime split, `parts.rs`, the cache) belongs with the one recommended in
[#34](https://github.com/skylarryan212-maker/Thorn/issues/34).
