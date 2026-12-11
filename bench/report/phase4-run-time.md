# Phase 4: run time on the larger tasks

On the `phase-4/run-time` branch, the 16 larger Phase 4 tasks run at 1.50× Rust's time, against
main's 1.77× (geometric means). Four of them take less than three quarters of main's time: matmul
0.45×, knapsack 0.47×, edit distance 0.50× and bigint 0.71×; mst takes 0.91×. Knapsack is now at
or below Rust in both time and peak memory (0.80× and 0.81×), the first Phase 4 task to be, and
matmul is within 1% of Rust's time at 0.99× its memory. The 22 Phase 1 tasks run as before (1.255×
Rust's time against 1.254×): of their programs only primes, nbody and shortest-path compile
differently, with no measurable effect.

Over all 38 tasks Thorn takes 1.35× Rust's time (main 1.45×) and 1.07× C++'s (main 1.15×). 12 tasks
are at or below Rust in both time and memory (main 11), and 16 at or below C++ (main 14, now with
matmul and knapsack). Builds stay at 0.85× Rust's time and 0.53× C++'s. All 38 build at or below
C++, and 26 at or below Rust in this run (main 28): edit distance, whose inner loop now has a
second, unchecked copy, builds in 145 ms against rustc's 141 (nine builds each), and maze measured
130 ms against 128 in three builds but 127 against 128 in nine.

The new code removes checks from loops, so most of the work went into showing it safe: golden
tests whose expected outputs come from main, a differential test that runs 2,500 generated
programs with both compilers and is shown to catch the two bugs this work introduced and fixed
before committing, and runs under ASan and UBSan.

## The goals, and where they stand

The owner's standing aim is to be at or below Rust in every category on two thirds of the tasks,
or at least half plus one; the last round asked for builds at or below C++ on two thirds of the
tasks and at or below Rust on half. This round was asked to push run time.

| goal | target | branch | main |
|---|---|---|---|
| run time and peak memory at or below Rust | two thirds (26 of 38) | 12 of 38 | 11 |
| run time against Rust, geometric mean | at or below 1× | 1.352× | 1.450× |
| build time at or below C++ | two thirds (26 of 38) | **38 of 38** | 38 |
| build time at or below Rust | half (19 of 38) | **26 of 38** (27 with maze's nine builds) | 28 |

Run time moved where the loops are: the Phase 4 tasks went from 1.77× to 1.50× Rust's time. The
standing aim is still far off: the remaining gaps are mostly strings, allocation and memory per
line of input (the last section), which this work does not touch.

## How it was measured

`bench/scorecard`, as in [#36](https://github.com/skylarryan212-maker/Thorn/pull/36), on the same
machine (Intel Core Ultra 7 265K, Ubuntu, GCC 15.2, rustc 1.100), pinned to CPU 4, 11 rounds in
randomized order for run time and peak memory and 3 fresh builds for build time, every program
checked against its expected output each round. The shared machine was 1.3 to 1.7% busy before
and after (the whole machine, from `/proc/stat`, recorded in the data):

```sh
nice -n 10 target/release/scorecard --pin 4 --rounds 11 --build-rounds 3 \
  --thorn main=../thorn-main/target/release/thorn --thorn br=target/release/thorn \
  --json bench/report/phase4-run-time-scorecard.json
```

`main` is `0563606`; `br` is this branch's compiler (`2114b32`). All raw numbers are in
[phase4-run-time-scorecard.json](phase4-run-time-scorecard.json). Word-freq measured 3.2% slower on
the branch in this run; its generated C is identical to main's, and 21 rounds of it alone gave
1.002×, as orders (1.014× here) gave 0.994×.

## Results

| tasks | | time vs Rust | memory vs Rust | build vs Rust | time vs C++ | build vs C++ | at or below Rust in time and memory | build at or below Rust |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Phase 1 (22) | main | 1.254× | 0.754× | 0.741× | 1.033× | 0.486× | 11 | 19 |
|  | branch | 1.255× | 0.754× | 0.735× | 1.034× | 0.481× | 11 | 19 |
| Phase 4 (16) | main | 1.771× | 1.486× | 1.027× | 1.333× | 0.596× | 0 | 9 |
|  | branch | 1.497× | 1.486× | 1.040× | 1.127× | 0.604× | 1 | 7 |
| all (38) | main | 1.450× | 1.004× | 0.850× | 1.150× | 0.529× | 11 | 28 |
|  | branch | 1.352× | 1.003× | 0.850× | 1.072× | 0.529× | 12 | 26 |

Geometric means of the ratios of medians.

Medians per task (run time in ms, peak memory in MiB, build time in ms):

| task | main ms | main MiB | main build ms | br ms | br MiB | br build ms | cpp ms | cpp MiB | cpp build ms | rs ms | rs MiB | rs build ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 01-fizzbuzz | 0.91 | 1.61 | 40 | 0.93 | 1.61 | 41 | 1.49 | 4.62 | 148 | 0.96 | 2.60 | 98 |
| 02-primes | 10.51 | 6.34 | 72 | 10.51 | 6.34 | 73 | 9.62 | 4.20 | 152 | 10.68 | 6.87 | 106 |
| 03-reverse-words | 3.35 | 1.61 | 71 | 3.34 | 1.61 | 68 | 8.38 | 4.64 | 200 | 4.45 | 2.93 | 127 |
| 04-collatz | 5.26 | 5.58 | 52 | 5.35 | 5.58 | 50 | 5.93 | 7.45 | 155 | 8.60 | 5.91 | 92 |
| 05-palindromes | 4.83 | 1.61 | 77 | 4.79 | 1.61 | 72 | 3.47 | 3.91 | 145 | 2.92 | 2.61 | 114 |
| 06-rle | 2.77 | 1.61 | 63 | 2.77 | 1.61 | 61 | 3.07 | 4.19 | 151 | 4.12 | 3.07 | 113 |
| 07-anagrams | 4.53 | 5.04 | 121 | 4.53 | 5.04 | 122 | 7.01 | 5.91 | 504 | 3.49 | 4.27 | 195 |
| 08-brackets | 3.73 | 1.61 | 120 | 3.67 | 1.61 | 119 | 4.19 | 4.06 | 163 | 4.02 | 2.75 | 106 |
| 09-caesar | 8.83 | 4.11 | 93 | 8.77 | 4.11 | 93 | 4.58 | 4.64 | 147 | 5.17 | 2.77 | 143 |
| 10-base-convert | 2.39 | 1.61 | 75 | 2.40 | 1.61 | 75 | 2.78 | 4.14 | 156 | 2.40 | 2.29 | 153 |
| 11-spiral | 49.32 | 9.78 | 110 | 49.42 | 9.78 | 109 | 5.01 | 5.36 | 190 | 2.41 | 5.57 | 141 |
| 12-roman | 2.27 | 1.61 | 96 | 2.26 | 1.61 | 91 | 1.98 | 4.23 | 138 | 1.69 | 2.11 | 114 |
| 13-word-freq | 21.52 | 24.29 | 108 | 22.22 | 24.32 | 107 | 32.79 | 18.84 | 302 | 25.75 | 11.72 | 170 |
| 14-csv-report | 14.50 | 1.61 | 190 | 14.57 | 1.61 | 185 | 31.60 | 4.08 | 362 | 19.73 | 6.37 | 192 |
| 15-log-analyzer | 12.52 | 1.61 | 172 | 12.56 | 1.61 | 173 | 7.96 | 3.93 | 457 | 7.96 | 9.69 | 180 |
| 16-bank | 9.09 | 1.61 | 161 | 9.09 | 1.61 | 161 | 23.36 | 5.68 | 298 | 15.68 | 3.85 | 185 |
| 17-grades | 6.72 | 3.82 | 172 | 6.65 | 3.82 | 173 | 14.94 | 4.58 | 493 | 6.09 | 3.82 | 190 |
| 18-expr-eval | 3.83 | 1.76 | 153 | 3.80 | 1.76 | 153 | 4.36 | 4.20 | 259 | 4.38 | 2.29 | 158 |
| 19-life | 9.15 | 1.76 | 143 | 9.11 | 1.76 | 147 | 2.09 | 3.92 | 219 | 3.87 | 2.15 | 223 |
| 20-shortest-path | 213.77 | 14.68 | 173 | 213.06 | 14.67 | 174 | 88.55 | 10.09 | 239 | 61.95 | 9.79 | 130 |
| 21-text-wrap | 6.17 | 6.50 | 115 | 6.16 | 6.43 | 115 | 7.20 | 5.68 | 201 | 6.33 | 8.20 | 180 |
| 22-nbody | 6.81 | 1.66 | 142 | 6.80 | 1.66 | 139 | 6.97 | 4.12 | 174 | 5.42 | 2.01 | 124 |
| 23-vm | 69.92 | 1.45 | 172 | 69.80 | 1.45 | 175 | 60.51 | 3.93 | 418 | 49.84 | 2.00 | 195 |
| 24-json | 39.10 | 9.59 | 207 | 39.11 | 9.58 | 209 | 25.18 | 19.42 | 463 | 22.23 | 10.13 | 168 |
| 25-edit-distance | 67.62 | 2.23 | 134 | 33.79 | 2.23 | 146 | 96.00 | 3.93 | 214 | 25.32 | 2.45 | 143 |
| 26-kmeans | 31.00 | 26.76 | 152 | 30.80 | 26.76 | 153 | 28.88 | 8.57 | 207 | 17.48 | 6.86 | 131 |
| 27-orders | 26.32 | 24.05 | 265 | 26.69 | 24.05 | 261 | 28.56 | 11.61 | 697 | 19.94 | 9.85 | 288 |
| 28-mst | 60.75 | 30.20 | 121 | 55.08 | 30.18 | 119 | 51.79 | 23.62 | 242 | 24.31 | 20.16 | 185 |
| 29-nqueens | 51.58 | 1.45 | 75 | 51.61 | 1.45 | 75 | 52.99 | 3.93 | 159 | 50.98 | 1.97 | 95 |
| 30-maze | 35.37 | 31.50 | 125 | 34.93 | 31.49 | 130 | 30.83 | 31.71 | 227 | 26.95 | 27.81 | 128 |
| 31-bigint | 135.31 | 1.61 | 175 | 96.45 | 1.61 | 174 | 52.23 | 3.91 | 260 | 50.80 | 1.98 | 181 |
| 32-lru | 87.51 | 98.26 | 200 | 88.02 | 98.26 | 205 | 44.18 | 20.36 | 281 | 44.37 | 18.26 | 184 |
| 33-topo | 42.61 | 17.09 | 205 | 42.09 | 17.09 | 206 | 37.94 | 20.07 | 356 | 29.63 | 15.67 | 144 |
| 34-matmul | 42.51 | 6.76 | 165 | 19.26 | 6.73 | 163 | 23.82 | 7.32 | 205 | 19.15 | 6.83 | 151 |
| 35-kmp | 105.57 | 3.48 | 117 | 105.38 | 3.48 | 116 | 66.88 | 4.65 | 182 | 68.69 | 3.07 | 124 |
| 36-knapsack | 21.63 | 2.23 | 127 | 10.13 | 2.23 | 125 | 10.48 | 4.54 | 151 | 12.73 | 2.75 | 99 |
| 37-trie | 17.35 | 38.34 | 156 | 17.47 | 38.33 | 161 | 12.10 | 20.03 | 192 | 6.00 | 13.25 | 100 |
| 38-primality | 68.88 | 35.82 | 87 | 68.63 | 35.82 | 91 | 54.60 | 4.08 | 139 | 47.61 | 5.88 | 95 |

main vs C++: at or below on time and memory in 14/38 tasks (01-fizzbuzz, 03-reverse-words, 04-collatz, 06-rle, 07-anagrams, 08-brackets, 10-base-convert, 14-csv-report, 16-bank, 17-grades, 18-expr-eval, 22-nbody, 25-edit-distance, 29-nqueens); time 17/38, memory 27/38; build time 38/38; all three in 14/38; geometric mean 1.150x time, 0.762x memory, 0.529x build time; worst 9.85x time (11-spiral), 8.78x memory (38-primality)

main vs Rust: at or below on time and memory in 11/38 tasks (01-fizzbuzz, 02-primes, 03-reverse-words, 04-collatz, 06-rle, 08-brackets, 10-base-convert, 14-csv-report, 16-bank, 18-expr-eval, 21-text-wrap); time 12/38, memory 24/38; build time 28/38; all three in 10/38; geometric mean 1.450x time, 1.004x memory, 0.850x build time; worst 20.44x time (11-spiral), 6.09x memory (38-primality)

br vs C++: at or below on time and memory in 16/38 tasks (01-fizzbuzz, 03-reverse-words, 04-collatz, 06-rle, 07-anagrams, 08-brackets, 10-base-convert, 14-csv-report, 16-bank, 17-grades, 18-expr-eval, 22-nbody, 25-edit-distance, 29-nqueens, 34-matmul, 36-knapsack); time 19/38, memory 27/38; build time 38/38; all three in 16/38; geometric mean 1.072x time, 0.761x memory, 0.529x build time; worst 9.87x time (11-spiral), 8.78x memory (38-primality)

br vs Rust: at or below on time and memory in 12/38 tasks (01-fizzbuzz, 02-primes, 03-reverse-words, 04-collatz, 06-rle, 08-brackets, 10-base-convert, 14-csv-report, 16-bank, 18-expr-eval, 21-text-wrap, 36-knapsack); time 13/38, memory 24/38; build time 26/38; all three in 10/38; geometric mean 1.352x time, 1.003x memory, 0.850x build time; worst 20.48x time (11-spiral), 6.09x memory (38-primality)

## What changed

No benchmark program changed. Every gain comes from the compiler and its C runtime, in `2114b32`.

**Guarded loops over more kinds of loop.** A guarded loop runs a second copy of a loop without
per-element checks when one test at entry proves every index it can use lies within its list and
every list it writes is unshared; otherwise the loop runs with its checks, as before
([`guarded.rs`](../../compiler/src/codegen/guarded.rs) explains the argument). On main the proof
accepted one numeric list indexed by a loop variable, counting up. It now accepts:

- several lists in one loop, read and written;
- indexes of affine form: a loop variable, a loop variable plus or minus a constant or a local
  the loop never assigns (`d[c-w]`), or such a constant or local alone (`a[k+1]`);
- steps of either sign, including `range(n,0,-1)`;
- characters of a string compared with `==` or `!=` (`a[i]==b[j]`), read as bytes when the entry
  test finds the string ASCII (the same byte `rt_ch_at`'s fast path reads);
- a recurrence such as `c[j+1]=min(...,c[j]+1)`: when a numeric list is written at one index,
  `j+k`, and read at `j+k-step`, the element is carried in a variable from one step to the next,
  reloaded from memory at the end of each step so that it always equals memory. A loop with a
  `continue`, which would skip the reload, is not carried.

The entry test computes each index at the loop variable's two extremes with overflow-checked
arithmetic (`rt_gin`), since an affine index is monotonic in its variable; an index below zero
takes the checked version, which counts it from the end, as Thorn does. The unchecked version
computes the same index with the same operations, which cannot overflow, because its value lies
between two values the test computed without overflow. Arithmetic in the loop body stays checked
in both versions, so overflow and division by zero stop the program at the same step.

**`s.split.map{int(_)}` in one pass.** Reading a line of numbers made a string per piece, then
parsed it. `rt_next_ws_int` now reads each piece in place: in one pass, a sign and 1 to 18 digits
ending at whitespace or the end of the line, which is the piece `int()`'s fast path reads, with its
value; any other piece is made as `split` makes it and read by `int()` itself, so every value and
every error message is the same. Measured alone, reading matmul's 320,000 numbers takes 2.66 ms
against main's 4.51, of which 0.91 ms is starting the program and reading its lines. An
equivalence test over 1,648,593 pieces of generated input, 330,110 of them through the slow path,
gave the same values as `split` followed by `int()`.

**Top-level numbers assigned once are constants.** Bigint's `B=1000000000` is read by its
functions, so it was a C variable at file scope, and every `v%B` and `v//B` was a 64-bit division.
A top-level number assigned once from a literal, before any statement that could read it (a call,
a function value, a lambda a builtin runs, or a read of another top-level variable), is now read
as that literal, and GCC divides by multiplying.

**What each change gave**, measured as each was added (scorecard medians, 11 to 21 rounds, and
for the last row 20 runs of the program pinned to one core):

| change | task | before | after |
|---|---|---:|---:|
| several lists, affine indexes, both step signs | knapsack | 21.7 ms | 10.5 ms |
| | matmul | 42.7 ms | 21.0 ms |
| | bigint | 136.1 ms | 107.4 ms |
| one-pass `split.map{int(_)}` | matmul | 21.0 ms | 19.4 ms |
| | mst | 61.4 ms | 55.9 ms |
| constant top-level numbers | bigint | 107.4 ms | 97.0 ms |
| characters read as bytes | edit distance | 67.6 ms | 63.8 ms |
| carried recurrences | edit distance | 64.4 ms | 34.0 ms |

## Correctness

These changes remove checks, so they were tested against main, whose compiler checks every access:

- **Golden tests**, with expected outputs produced by main's compiler: `guarded_affine` (a
  knapsack, two lists, a list shared with another variable, a negative offset, `break` and
  `continue`, float lists with steps of 3 and −4, an empty range, nested loops), `guarded_chars`
  (ASCII and non-ASCII strings, a literal on one side, an index that is negative in the string),
  `guarded_carried` (recurrences counting up and down, a write that some steps skip, a `break`, a
  `continue`, floats, a loop inside a carrying loop) and `split_ints`; and panic tests for an index
  one past the end, an overflow inside a guarded loop, an offset that a nested loop changes, a
  malformed number and one too large. A trace of the generated C confirmed that the guarded version
  runs where the test expects it, and not for the shared list or the negative offset.
- **Generated programs.** A generator written for this, now [`bench/guardfuzz`](../guardfuzz),
  wrote 5,000 random programs whose loops mix every index form above with nearby forms the proof
  must refuse
  (`n-1-i`, an index read from a list, an offset assigned in the loop or by a nested loop, a step
  of 2 or 3), `break`, `continue`, nested loops, recurrences, and comparisons of ASCII and
  non-ASCII strings, on inputs from 0 to 12. Every program printed the same output, error message
  and exit status with the branch as with main. In the last 2,500, the branch versioned 4,446
  loops, and 1,577 of them ran their unchecked version (259 with a carried element, 154 reading
  string bytes) in 1,125 programs; those 1,125 also gave main's output when built with ASan and
  UBSan. To check that this test can find such bugs, each of the two bugs below was put back into
  a copy of the compiler: the same 2,500 programs exposed the first in 2 programs (main stops on an
  index one past the end; the mutant writes there and goes on) and the second in 9. The last 2,500
  are reproduced by:

  ```sh
  nice -n 10 target/release/guardfuzz --reference ../thorn-main/target/release/thorn \
    --candidate target/release/thorn --seed 23 --count 2500 --trace
  ```
- **Two bugs found before commit**, both in this work and both now tested: a loop nested in a
  carrying loop reloaded the outer loop's element with its own variable (wrong values), and an
  offset that a nested loop's variable changes (`a[i+w]`, then `for w in range(3)`) was taken for
  invariant, so the unchecked version could read past the end of the list. The proof now counts a
  nested loop's variable as assigned.
- `cargo fmt`, `cargo clippy --all-targets -- -D warnings` (also with Rust 1.92's `incompatible_msrv`)
  and `cargo test --workspace` pass; the golden suite passes under ASan with UBSan and under UBSan
  alone. Every benchmark program prints the expected output on every fixture in every round.

## Costs and limits

- **Builds.** A versioned loop is compiled twice, checked and unchecked: edit distance builds in
  145 ms against main's 133 and rustc's 141 (medians of nine builds). Over the 38 tasks the
  geometric mean of build time did not move (0.850× Rust's).
- **The entry test runs each time the loop starts**: a few comparisons per index form, and a scan of
  each string the first time its ASCII flag is asked for (the flag is kept in the string). Edit
  distance starts its inner loop once per character of the first word, for about 160 steps each.
- **What the proof still refuses**, so those loops keep their checks: an index of two loop variables
  (`a[i+j]`) or one that falls as its variable rises (`a[n-1-i]`), an index read from a list or
  assigned in the loop (KMP, the trie, lru, kmeans's `sx[b]`), `while` loops and loops over a
  list's elements (KMP), a loop inside whose bounds are known only at run time (kmeans), lists of
  strings or of records with managed fields, read-only int lists stored 32 bits wide (`x=[1]*n`),
  characters used other than by `==` and `!=` (`ord`, `isdigit`, `in`), and any call. A loop that
  writes no list is not versioned. Elements are carried only with a step of 1 or −1, one index of
  writing, and no `continue`.
- **Constants** are literals only: `M=10**9+7` stays a variable.
- **One-pass parsing** covers `s.split.map{int(_)}`; `s.split(",")` and `float(_)` take the old path.

## Where Thorn trails Rust, and why

These are the tasks more than 20% behind Rust in time or memory on the branch, grouped by cause,
with time and memory as multiples of Rust's.

- **Checked arithmetic.** Rust's release builds wrap on overflow, so its loops multiply without
  checks and vectorize; Thorn checks every `+`, `-` and `*`, as the language requires. With the
  bounds checks gone, this is what is left in matmul (1.01×), and part of edit distance (1.33×),
  which also makes a list per row where Rust swaps two, and of bigint (1.90×), whose `add` builds
  its result by `push`, a loop the proof refuses.
- **Every line or token kept as its own string.** `l=stdin.lines` and `stdin.split` keep each piece
  as a string of about 64 bytes, plus 8 in the list, where Rust parses as it reads or keeps slices of
  one buffer: lru (1.98× time, 5.38× memory), primality (6.09× memory), kmeans (3.90×), orders
  (2.44×), word-freq (2.07×), mst (1.50×).
- **Loops the proof does not cover**: KMP (1.53×) and the trie (2.91× time, 2.89× memory, also
  for its 64-bit node numbers), whose indexes are read from lists, and kmeans (1.76×), whose loop
  over the points adds to `sx[b]` with `b` found in the loop, around an inner loop whose bound is
  known only at run time.
- **Allocation per element.** Shortest path (3.44×) keeps a heap of tuples, each its own block; mst
  (2.27×) sorts 500,000 tuples; life (2.35×) builds a list per row per generation.
- **Character-by-character work** outside comparisons: caesar (1.70×), palindromes (1.64×), log
  analyzer (1.58×), json (1.76×).
- **A different algorithm.** Spiral (20.48×) rotates and transposes the grid where the baselines walk
  it; the Thorn program is frozen as written in Phase 1.

Guarded loops remove safety checks, so their proof belongs in the independent review recommended
in [#34](https://github.com/skylarryan212-maker/Thorn/issues/34), with `bench/guardfuzz` as one way
to test it.
