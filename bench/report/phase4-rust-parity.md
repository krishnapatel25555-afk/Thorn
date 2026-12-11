# Phase 4: toward Rust, on 28 tasks, with build times

On the `phase-4/rust-parity` branch, 11 of the 22 Phase 1 benchmark programs run at or below the
Rust baseline in both time and peak memory on their large inputs; main (`cd35453`, after
[#30](https://github.com/skylarryan212-maker/Thorn/pull/30)) runs 7 that way. Over the 22 tasks
the branch takes 1.24× Rust's time and 0.76× its peak memory (geometric means; main 1.46× and
0.79×). It keeps the C++ milestone of #30, 12 of 22 at or below C++ in both, now at 1.03× C++'s
time (main 1.21×).

This work also adds six larger tasks (23–28) and measures build time. On the six, the branch
takes 1.84× Rust's time (main 2.37×) and 1.52× its memory, and none is at or below Rust in both.
Builds are slower than Rust's on 26 of the 28 tasks: 1.47× Rust's build time over all 28 (main
1.39×).

No benchmark program changed. The Phase 1 programs are main's, and the six new Thorn programs are
as committed in `ac9676c`, before any compiler change aimed at them. Every gain comes from the
compiler and its C runtime.

## The goals, and where they stand

The owner asked for this work to make Thorn meet the 12-of-22 milestone against Rust as well, to
add larger and more complex tasks, to measure compile times, and to aim at beating Rust in every
measured category on two thirds of the tasks, or on half plus one, without losing anywhere by a
very large amount.

| Goal | Result |
|---|---|
| At or below Rust in time and peak memory on 12 of the 22 Phase 1 tasks | **Not reached: 11** (main 7). The nearest miss is 17-grades, at 1.08× Rust's time and 0.99× its memory |
| Larger and more varied tasks | Six added: an interpreter, a JSON parser, edit distance, k-means, a CSV join and a minimum spanning forest ([tasks](../tasks-phase4/README.md)) |
| Build time measured | Yes, for every task and language |
| At or below Rust in time, memory and build time on 19 of 28 tasks (two thirds) or 15 (half plus one) | **Not reached: 1** (03-reverse-words). On time and memory alone, 11 of 28; on build time alone, 2 of 28 |
| No very large losses | **Not met**: the largest ratios are below |

The largest ratios against Rust are:

- **Time:** 11-spiral 20.3×, which uses a different algorithm; 20-shortest-path 3.39×,
  25-edit-distance 2.75×, 19-life 2.52× and 28-mst 2.50×.
- **Memory:** 26-kmeans 4.01×, 27-orders 2.62×, 13-word-freq 2.07× and 28-mst 1.90×.
- **Build time:** 26-kmeans 2.34×, 24-json 2.23× and 17-grades 2.10×.

## How it was measured

[`bench/scorecard`](../scorecard/src/main.rs) builds every task with each Thorn compiler and both
baselines: `thorn build`, `g++ -O2 -std=c++17` and `rustc -C opt-level=3`.

- **Build time.** Each program is built 3 times in a random order across languages, every Thorn
  build with an empty cache, and the median wall time is its build time. rustc compiles with
  several threads by default, in parallel code generation units. A Thorn build is the Thorn
  compiler followed by one GCC process, which runs on one thread. Both are measured as wall time.
- **Runs.** Each build runs once as a warmup, then once per round in a fresh random order, for 11
  rounds, pinned to one performance core under `nice -n 10`.
- **Time and memory.** Time is the median wall time of the whole process, from fork to exit, so
  it includes start-up and output. Peak memory is the median of the kernel's maximum resident set
  size; `/bin/true` peaks at 1.50 MiB.
- **Checks.** Every run's output must match `tests/3.out`.

One machine: Intel Core Ultra 7 265K, Ubuntu with Linux 7.0, GCC 15.2 for Thorn's C and for C++,
and rustc 1.100. The machine is shared, and was 0.7–2.4% busy (from `/proc/stat`) before and
after the run. "main" is `cd35453` and "branch" is `9aa1ceb`; later commits on the branch change
only tests and documents. The raw data is in [phase4-rust-scorecard.json](phase4-rust-scorecard.json):
every round, build time, run order and version. Its compiler fields name these commits in place
of the local paths the tool recorded.

```sh
cargo build --release -p thorn-scorecard
cargo run --release -p thorn-scorecard --bin gen-inputs     # the Phase 4 tasks' large inputs
nice -n 10 target/release/scorecard --pin 4 --rounds 11 --build-rounds 3 \
  --thorn main=OTHER/target/release/thorn --thorn branch=target/release/thorn --json out.json
```

## Results

The table gives median milliseconds and MiB. The last column compares the branch with Rust:
**both** marks a task at or below Rust in time and memory, and **all three** one that is also at
or below in build time.

| Task | main ms | branch ms | Rust ms | C++ ms | main MiB | branch MiB | Rust MiB | C++ MiB | branch build ms | Rust build ms | C++ build ms | Branch vs Rust: time, memory, build |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 01-fizzbuzz | 0.89 | 0.88 | 0.99 | 1.48 | 1.61 | 1.61 | 2.59 | 4.62 | 113 | 97 | 150 | 0.89×, 0.62×, 1.16× **both** |
| 02-primes | 13.88 | 10.42 | 10.69 | 9.69 | 9.05 | 6.34 | 6.88 | 4.20 | 135 | 106 | 152 | 0.97×, 0.92×, 1.28× **both** |
| 03-reverse-words | 4.42 | 3.27 | 4.49 | 8.48 | 1.61 | 1.61 | 2.90 | 4.65 | 119 | 127 | 200 | 0.73×, 0.55×, 0.93× **all three** |
| 04-collatz | 5.32 | 5.24 | 8.72 | 5.91 | 5.63 | 5.57 | 5.90 | 7.45 | 119 | 91 | 148 | 0.60×, 0.94×, 1.31× **both** |
| 05-palindromes | 4.73 | 4.78 | 2.91 | 3.44 | 1.61 | 1.61 | 2.60 | 3.93 | 129 | 115 | 152 | 1.64×, 0.62×, 1.12× |
| 06-rle | 2.58 | 2.57 | 4.06 | 3.07 | 1.61 | 1.61 | 3.07 | 4.20 | 148 | 112 | 153 | 0.63×, 0.52×, 1.32× **both** |
| 07-anagrams | 5.32 | 4.63 | 3.55 | 6.99 | 5.36 | 5.20 | 4.18 | 5.91 | 265 | 197 | 508 | 1.31×, 1.24×, 1.34× |
| 08-brackets | 3.65 | 3.53 | 3.97 | 4.19 | 1.61 | 1.61 | 2.75 | 4.06 | 212 | 107 | 160 | 0.89×, 0.58×, 1.99× **both** |
| 09-caesar | 9.70 | 8.54 | 5.10 | 4.45 | 4.42 | 4.11 | 2.77 | 4.64 | 165 | 145 | 147 | 1.67×, 1.48×, 1.14× |
| 10-base-convert | 2.63 | 2.31 | 2.40 | 2.77 | 1.61 | 1.61 | 2.30 | 4.21 | 172 | 157 | 158 | 0.97×, 0.70×, 1.10× **both** |
| 11-spiral | 49.95 | 49.82 | 2.45 | 5.13 | 10.38 | 10.16 | 5.58 | 5.36 | 180 | 143 | 189 | 20.3×, 1.82×, 1.26× |
| 12-roman | 2.30 | 2.32 | 1.76 | 2.00 | 1.61 | 1.61 | 2.15 | 4.21 | 189 | 113 | 139 | 1.32×, 0.75×, 1.66× |
| 13-word-freq | 41.02 | 21.17 | 25.69 | 32.39 | 26.39 | 24.31 | 11.73 | 18.84 | 210 | 173 | 301 | 0.82×, 2.07×, 1.22× |
| 14-csv-report | 23.21 | 15.04 | 19.72 | 31.79 | 1.61 | 1.61 | 6.38 | 4.11 | 387 | 197 | 368 | 0.76×, 0.25×, 1.96× **both** |
| 15-log-analyzer | 18.07 | 12.95 | 7.90 | 7.87 | 1.61 | 1.61 | 9.81 | 3.92 | 295 | 179 | 459 | 1.64×, 0.16×, 1.65× |
| 16-bank | 11.00 | 9.12 | 15.63 | 23.46 | 1.61 | 1.61 | 3.86 | 5.68 | 304 | 187 | 302 | 0.58×, 0.42×, 1.63× **both** |
| 17-grades | 9.28 | 6.63 | 6.12 | 14.88 | 3.82 | 3.82 | 3.86 | 4.57 | 402 | 191 | 494 | 1.08×, 0.99×, 2.10× |
| 18-expr-eval | 4.10 | 3.92 | 4.33 | 4.35 | 1.76 | 1.76 | 2.27 | 4.20 | 269 | 157 | 251 | 0.91×, 0.77×, 1.72× **both** |
| 19-life | 9.64 | 9.71 | 3.85 | 2.01 | 1.76 | 1.76 | 2.14 | 3.93 | 219 | 223 | 218 | 2.52×, 0.82×, 0.98× |
| 20-shortest-path | 210.19 | 209.12 | 61.70 | 87.83 | 16.09 | 16.04 | 9.80 | 10.09 | 265 | 130 | 240 | 3.39×, 1.64×, 2.03× |
| 21-text-wrap | 9.66 | 5.96 | 6.21 | 7.18 | 8.94 | 7.54 | 8.20 | 5.67 | 189 | 181 | 200 | 0.96×, 0.92×, 1.05× **both** |
| 22-nbody | 6.78 | 6.78 | 5.40 | 6.85 | 1.82 | 1.66 | 2.11 | 4.11 | 220 | 125 | 175 | 1.26×, 0.79×, 1.76× |
| 23-vm | 88.79 | 69.60 | 49.45 | 60.18 | 1.45 | 1.45 | 2.16 | 3.93 | 326 | 192 | 418 | 1.41×, 0.67×, 1.70× |
| 24-json | 67.44 | 39.19 | 22.28 | 25.17 | 9.57 | 9.59 | 10.19 | 20.36 | 377 | 169 | 465 | 1.76×, 0.94×, 2.23× |
| 25-edit-distance | 69.79 | 68.82 | 25.02 | 95.35 | 2.39 | 2.39 | 2.44 | 3.93 | 247 | 142 | 218 | 2.75×, 0.98×, 1.74× |
| 26-kmeans | 38.99 | 30.67 | 17.42 | 28.96 | 27.76 | 27.52 | 6.86 | 9.45 | 297 | 127 | 202 | 1.76×, 4.01×, 2.34× |
| 27-orders | 38.34 | 25.61 | 19.74 | 28.19 | 25.07 | 25.68 | 9.82 | 11.61 | 500 | 285 | 694 | 1.30×, 2.62×, 1.75× |
| 28-mst | 64.50 | 60.52 | 24.18 | 51.78 | 52.19 | 41.26 | 21.77 | 22.70 | 207 | 188 | 240 | 2.50×, 1.90×, 1.10× |

Main's build times are in the JSON: the branch's builds take 6% longer than main's (geometric
mean), because the new fast paths add code.

| Geometric means | Phase 1, 22 tasks | Phase 4, 6 tasks | All 28 |
|---|---|---|---|
| Branch vs Rust: time, memory, build | 1.24×, 0.76×, 1.40× | 1.84×, 1.52×, 1.76× | 1.35×, 0.89×, 1.47× |
| Main vs Rust: time, memory, build | 1.46×, 0.79×, 1.34× | 2.37×, 1.58×, 1.61× | 1.62×, 0.92×, 1.39× |
| Branch vs C++: time, memory, build | 1.03×, 0.60×, 0.92× | 1.07×, 1.04×, 0.93× | 1.04×, 0.68×, 0.92× |
| At or below Rust in time and memory: branch, main | 11, 7 | 0, 0 | 11, 7 |
| At or below C++ in time and memory: branch, main | 12, 12 | 1, 1 | 13, 13 |

## What changed

Each change followed a profile of the generated C, and each was kept only when a paired
measurement showed a gain. Several that showed none were dropped:

- a 32-bit division path for small operands, which was slower on this CPU's 64-bit divider;
- an inline fast path for string pieces.

The numbers below were measured when each commit landed, so later commits moved them.

1. `44e771b` **Short strings compared inline, and hashed wyhash-style.** `str_eq` and `cmp_str`
   compare up to 16 bytes with fixed-size loads instead of calling `memcmp`. Hashing a key of up
   to 16 bytes takes four loads and two multiplies.
   - log-analyzer 17.95 to 13.38 ms
   - csv-report 23.20 to 19.64 ms
   - word-freq 41.19 to 35.35 ms
   - grades 9.22 to 7.78 ms
2. `4c7b951` **The first k of a sort.** `xs.sort{key}[:k]` with a literal k keeps the best k in a
   buffer instead of sorting everything, in the stable sort's order for equal keys. `lower` and
   `upper` of an unshared temporary change it in place. Word-freq 35.7 to 22.0 ms.
3. `9b16952` **Reversed lists walked from the end.** Joins print piece by piece, and `rev` of an
   unshared temporary reverses it in place. Reverse-words 4.44 to 3.78 ms; text-wrap 8.94 to 8.00
   MiB.
4. `db98f9f` **Whitespace found eight bytes at a time.** Reverse-words 3.77 to 3.25 ms.
5. `b443c82` **`a,b,c=s.split(sep)` unpacked straight into the variables**, reusing their
   buffers, with no list. Csv-report 19.72 to 15.68 ms; grades 7.55 to 6.76 ms.
6. `2f95eec` and `b838c75` **ASCII kept through pieces and appends.** `s+=a+b` appends part by
   part, and piece lists are built in place. Text-wrap 9.25 to 6.82 ms.
7. `1b5cb2b` **List slices and concatenations walked in place**, where `for x in l[1:]+[""]`
   copied the list twice; stdin is read straight into its string.
   - text-wrap 6.73 to 6.17 ms, and 8.00 to 7.54 MiB
   - orders 29.33 to 27.63 ms
8. `451c468` **Byte separators, borrowed keys and run-time loop bounds.**
   - `split(",")` searches for the byte inline.
   - A key that is a local is read in place when nothing after it can change a variable.
   - A tuple literal that is only compared borrows its parts.
   - A guarded loop may have bounds known only at run time, such as a sieve's
     `range(i*i,n+1,i)`; they are checked at entry.

   Primes 13.56 to 11.47 ms.
9. `d3658f2` **Integer `match` as a C `switch`, and other smaller paths:**
   - `pop` runs inline;
   - a comparison with a one-byte string is a byte test;
   - `sort` of an unshared temporary sorts it in place;
   - a table of small constant size is no longer narrowed.

   Vm 88.8 to 70.0 ms; json 51.5 to 39.8 ms; mst 52.7 to 41.3 MiB.
10. `1a7e63e` **Lists that are only measured are folded** ([folds.rs](../../compiler/src/codegen/folds.rs)).
    A local made by `filter` or `map`, and then read only through `len` and `sum`, is counted and
    summed by the loop that would have built it. A sum that overflows stops the program at the
    `sum`, with the same message, after whatever ran in between. Primes 11.41 to 10.34 ms and 9.00
    to 6.34 MiB, which put it at or below Rust.
11. `9aa1ceb` **Plain decimals parsed without `strtod`** when Clinger's fast path is exact: at
    most 19 significant digits that fit in 53 bits, and a power of ten up to 22, so one IEEE
    operation rounds the exact value correctly. Everything else still goes to `strtod`. Kmeans
    40.5 to 32.4 ms.

Other commits:

- `14798b5` passes `-ffp-contract=off` to every C compiler, so that Clang on an arm64 Mac does
  not fuse `a*b+c` and print different digits from x86, Rust or Python. GCC on x86-64 did not
  fuse, so the measured builds did not change.
- `69319b3` adds build time to the scorecard.
- `ac9676c` adds the six tasks.

## Correctness

- The golden suite passes in release builds and under four checking configurations. It runs every
  program under `tests/` and every benchmark solution, the six new ones included. The
  configurations are:
  - the debug allocator, which fails on leaks and on use of freed memory;
  - ASan with UBSan;
  - UBSan alone, with the size-class allocator active;
  - the code-shape tests.
- The branch adds 37 test programs. The expected output of each is what main's compiler prints.
- **A memory-safety bug was found during this work and fixed before merging.** `451c468` let an
  inner loop such as `for k in range(j,3)` treat an outer `j` with run-time bounds as nonnegative.
  The entry test checks such bounds only when `j` itself indexes the list, so with
  `for j in range(-5,3)` around it, the fast path wrote before the list's start where main stops
  at index -5. `2e6add8` fixes it, and the golden test `guarded_nested_start` covers it.
- **Float parsing.** The parser was checked bit for bit against `strtod` on 300,000 generated
  decimals (286,771 distinct). They cover signs, leading zeros, up to 20 digits on each side of
  the point, exponents and invalid forms. The golden test `float_parse_fast` keeps the boundaries.
- **Code-shape tests** list which loops are versioned, which tables stay narrow and which lists
  are folded: `guarded_loops.rs`, `narrow_tables.rs` and `folded_lists.rs`.
- Every timed run's output matched `tests/3.out`.
- **Only the author has reviewed this work.** An independent deep review of it and of #30 is
  recommended in [#34](https://github.com/skylarryan212-maker/Thorn/issues/34).
- **CI checks the six new tasks on their large inputs too, since #35.** Those inputs are generated,
  not committed. At first only the scorecard and `python bench/run.py check -l th --large` checked
  them, because a CI step to generate them needed a workflow change. Now the golden test
  generates them itself (`compiler/tests/golden.rs`, from `bench/scorecard/src/inputs.rs`), so
  no workflow change is needed.

## Costs and limits

- **Build time is the largest gap.** GCC spends nearly all of a build optimizing the generated
  code. For 17-grades, compiling takes 0.38 s and linking 0.01 s, and 92% of the compile goes to
  optimizing and generating functions; parsing takes 8%. The runtime's out-of-line functions are
  about a fifth of the program's machine code, so precompiling the runtime would not close the
  gap alone. Options for the [architecture review](../../AGENTS.md#phase-4-compiler-v1-speed):
  - several translation units compiled in parallel, as rustc's code generation units are;
  - less inlining into cold paths;
  - another backend.
- **The six new Thorn programs and the compiler changes came from the same agent** (Claude Opus
  5.5). The programs were committed before any change aimed at them, and every change is general:
  - integer matches;
  - byte comparisons;
  - float parsing;
  - in-place sorting;
  - folded lists.

  But the changes were chosen by profiling these programs, so their gains on these tasks may
  overstate gains on new code.
- **One machine, and GCC only for timing.** CI builds with Clang on macOS and with Zig's C
  compiler on Windows, but those builds are not timed.
- **The previous report's numbers are not comparable** with this run's: they come from a
  different run, with 15 rounds.

## Where Thorn trails Rust, and why

| Task | Time, memory vs Rust | What the Thorn program does that the Rust one does not |
|---|---|---|
| 05-palindromes | 1.64×, 0.62× | copies each line in `lower` and builds a list of one-character strings from empty with `chars.filter` on every line; 17% of samples allocate and free |
| 07-anagrams | 1.31×, 1.24× | copies every word into its own string, where Rust slices the input; sorts each word's letters as a list of one-character strings, comparing strings at each step |
| 09-caesar | 1.67×, 1.48× | keeps every line (`l=stdin.lines`) and builds a list of one-character strings per line to join; Rust shifts the bytes |
| 11-spiral | 20.3×, 1.82× | uses a different algorithm (rotate and transpose); a matched-algorithm variant is needed before comparing |
| 12-roman | 1.32×, 0.75× | divides 13 times per number, each division waiting for the last; Rust subtracts in a loop |
| 13-word-freq | 0.82×, 2.07× | is faster, but keeps the input, a lowered copy and a string per distinct word; Rust borrows slices of one lowered buffer |
| 15-log-analyzer | 1.64×, 0.16× | splits every line into a new list of new strings (26% of samples allocate and free them) and slices the hour into a new string |
| 17-grades | 1.08×, 0.99× | copies each line and its three fields and hashes the name; no single cost dominates |
| 19-life | 2.52×, 0.82× | builds a new list of lists each generation and reads neighbours through checked indexes |
| 20-shortest-path | 3.39×, 1.64× | spends most of its time in `heappop`, which compares twice per level on the way down |
| 22-nbody | 1.26×, 0.79× | runs the same guarded, unboxed loop; the gap is GCC's scheduling of the float loop against LLVM's |
| 23-vm | 1.41×, 0.67× | checks each index into the program and the stack, and corrects the sign of each floor division and modulo |
| 24-json | 1.76×, 0.94× | walks 8.4 MB as one-character strings and appends them one at a time; Rust works on bytes |
| 25-edit-distance | 2.75×, 0.98× | checks the five indexes and the additions of the inner loop; guarded loops do not yet cover an index like `j+1`, a second list or string characters |
| 26-kmeans | 1.76×, 4.01× | keeps all 300,000 input tokens as separate strings (`w=stdin.split`, about 17 MiB) to the end; reads the centroid lists through checked indexes, since guarded loops need a write |
| 27-orders | 1.30×, 2.62× | keeps every line as its own string (`l=stdin.lines`) and slices each order's month into new strings twice; Rust keeps slices of one buffer |
| 28-mst | 2.50×, 1.90× | builds a list of 1.5 million ints and then 500,000 tuples of three ints, and merge-sorts them with a half-size buffer and a call per comparison; Rust parses into 16-byte tuples and sorts them in place |

Several of these share one cause: Thorn makes a new string for each piece of the input where Rust
borrows a slice of it (07, 09, 13, 15, 26, 27). String views, or reusing a list that is rebuilt
every iteration, would address most of them; both are candidates for the next round.
