# Phase 4: at or below C++ on 12 of 22 tasks

On the `phase-4/cpp-parity` branch, merged into main in [#30](https://github.com/skylarryan212-maker/Thorn/pull/30) as `cd35453`, 12 of the 22 benchmark programs run at or below the C++
baseline in both time and peak memory on their large inputs. Main before it (`c1abad3`, called
"main" below) ran 3 that way. No benchmark program
changed: every gain comes from the compiler and its C runtime. Over all 22 tasks, Thorn takes
1.21× C++'s time (geometric mean; main 1.77×) and 0.62× its peak memory (main 1.31×).

This was the owner's working milestone. It is not the Phase 4 target in
[AGENTS.md](../../AGENTS.md#phase-4-compiler-v1-speed), a geometric mean of at least 0.9× the speed
of the faster of C++ and Rust: by that measure the branch runs at 0.64× (1.56× the faster one's
time; main 0.44×). C++ is the slower of the two baselines on 10 of the 12 tasks, so "at or below
C++" is the easier bar. Against Rust,
7 tasks are at or below on both measures, and the geometric means are 1.45× Rust's time
and 0.80× its memory. The architecture review that the roadmap puts first has not been held:
everything here works inside the existing C backend.

## How it was measured

[`bench/scorecard`](../scorecard/src/main.rs) builds every task with each Thorn compiler and both
baselines (`g++ -O2 -std=c++17`, `rustc -C opt-level=3`), runs each build once as a warmup, then
once per round in a fresh random order: 15 rounds. Times are the median wall time of the whole
process, from fork to exit, so they include start-up and output. Peak memory is the median of the
kernel's maximum resident set size for the process (`/bin/true` peaks at 1.44 MiB). Every run's
output must match `tests/3.out`. A task is at or below C++ when both of its medians are.

One machine: Intel Core Ultra 7 265K, Ubuntu 26.04.1 with Linux 7.0, GCC 15.2 for Thorn's C and
for C++, rustc 1.100. The runs were pinned to one performance core under `nice -n 10`; the machine is
shared, and was 1.3–2.1% busy (from `/proc/stat`) before and after. "main" is `c1abad3`
built with `77ec8f8`, which only changes build-cache permissions; "branch" is `3663324`. Raw
rounds, run orders and versions: [phase4-scorecard.json](phase4-scorecard.json), whose compiler
fields name these commits in place of the local paths the tool recorded.

```sh
cargo build --release -p thorn-scorecard
nice -n 10 taskset -c 4 target/release/scorecard --rounds 15 \
  --thorn main=OTHER/target/release/thorn --thorn branch=target/release/thorn --json out.json
```

## Results

Median milliseconds and MiB; the last column is the branch against C++.

| Task | main ms | branch ms | C++ ms | Rust ms | main MiB | branch MiB | C++ MiB | Rust MiB | Time, memory vs C++ |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 01-fizzbuzz | 0.99 | 0.90 | 1.52 | 1.00 | 1.61 | 1.61 | 4.62 | 2.59 | 0.59×, 0.35× **both** |
| 02-primes | 14.51 | 13.69 | 9.69 | 10.63 | 9.05 | 9.05 | 4.20 | 6.86 | 1.41×, 2.16× |
| 03-reverse-words | 7.56 | 4.47 | 8.46 | 4.55 | 4.57 | 1.61 | 4.65 | 2.91 | 0.53×, 0.35× **both** |
| 04-collatz | 6.54 | 5.28 | 5.92 | 8.74 | 9.25 | 5.63 | 7.45 | 5.91 | 0.89×, 0.76× **both** |
| 05-palindromes | 9.09 | 4.82 | 3.48 | 2.93 | 3.95 | 1.61 | 3.90 | 2.60 | 1.38×, 0.41× |
| 06-rle | 7.71 | 2.67 | 3.14 | 4.12 | 4.73 | 1.61 | 4.20 | 3.07 | 0.85×, 0.38× **both** |
| 07-anagrams | 6.58 | 5.45 | 7.10 | 3.59 | 5.20 | 5.36 | 5.91 | 4.18 | 0.77×, 0.91× **both** |
| 08-brackets | 7.19 | 3.65 | 4.25 | 4.00 | 4.11 | 1.61 | 4.07 | 2.76 | 0.86×, 0.39× **both** |
| 09-caesar | 10.99 | 9.62 | 4.50 | 5.10 | 4.26 | 4.42 | 4.64 | 2.74 | 2.14×, 0.95× |
| 10-base-convert | 4.91 | 2.64 | 2.72 | 2.38 | 3.48 | 1.61 | 4.14 | 2.29 | 0.97×, 0.39× **both** |
| 11-spiral | 50.28 | 49.54 | 4.92 | 2.48 | 10.19 | 10.38 | 5.36 | 5.56 | 10.07×, 1.94× |
| 12-roman | 4.06 | 2.26 | 1.99 | 1.73 | 3.17 | 1.61 | 4.23 | 2.13 | 1.13×, 0.38× |
| 13-word-freq | 69.18 | 41.32 | 32.54 | 25.95 | 58.83 | 26.40 | 18.84 | 11.73 | 1.27×, 1.40× |
| 14-csv-report | 41.12 | 23.38 | 31.81 | 19.91 | 24.11 | 1.61 | 4.09 | 6.38 | 0.73×, 0.39× **both** |
| 15-log-analyzer | 30.94 | 18.15 | 8.08 | 8.05 | 29.89 | 1.61 | 3.91 | 9.68 | 2.24×, 0.41× |
| 16-bank | 17.96 | 11.12 | 23.48 | 15.97 | 12.07 | 1.61 | 5.68 | 3.86 | 0.47×, 0.28× **both** |
| 17-grades | 14.47 | 9.30 | 15.00 | 6.30 | 12.09 | 3.82 | 4.58 | 3.85 | 0.62×, 0.83× **both** |
| 18-expr-eval | 7.64 | 4.09 | 4.40 | 4.37 | 2.70 | 1.76 | 4.20 | 2.29 | 0.93×, 0.42× **both** |
| 19-life | 9.74 | 9.64 | 2.00 | 3.86 | 1.76 | 1.76 | 4.07 | 2.12 | 4.83×, 0.43× |
| 20-shortest-path | 223.13 | 213.62 | 89.15 | 62.04 | 25.82 | 16.09 | 10.09 | 9.80 | 2.40×, 1.60× |
| 21-text-wrap | 12.57 | 9.98 | 7.34 | 6.52 | 8.95 | 8.94 | 5.67 | 8.20 | 1.36×, 1.58× |
| 22-nbody | 7.77 | 6.81 | 6.91 | 5.41 | 1.82 | 1.82 | 4.12 | 2.00 | 0.99×, 0.44× **both** |

The thinnest time margins are N-body at 0.986× C++ (faster in 12 of 15 rounds) and
base-convert at 0.97×; the other ten are at least 7% faster than C++. The thinnest memory
margin is 07-anagrams, at 0.91×.

## What changed

Each change followed a profile of the generated C and was kept only when the scorecard showed a
gain; several that did not were dropped. The numbers are the paired measurements in each commit
message, taken when it landed, so later changes moved them.
Main holds them as one squashed commit; the commits named below are in
[#30's history](https://github.com/skylarryan212-maker/Thorn/pull/30/commits) (`git fetch origin pull/30/head`).

1. `af78107` **String pieces without lists.** `for` loops and one-pass builtins (`map`, `filter`,
   `freq`, `join` and others) over `lines`, `split`, `words` and `chars` walk the pieces instead
   of building a list. Peak memory fell on 11 tasks: word-freq 57.9 to 26.1 MiB, log-analyzer 29.9
   to 8.5, bank 12.1 to 3.5; eight ran 10–33% faster.
2. `cdf3162` **Guarded numeric list loops on by default**
   ([note](../../docs/research/phase-4-guarded-loops.md)): N-body 7.80 to 6.86 ms. Its loop is the
   only one in the 22 tasks that qualifies.
3. `f725d86` **Per-character string operations.** `c in "..."` compares bytes inline, `isdigit`
   and the other tests no longer call through a function pointer, `lower` and `upper` share a
   string with nothing to change, and `s+=t*k` and `s+="..{x}.."` append in place. Palindromes
   6.7 to 5.7 ms, brackets 6.5 to 5.7, RLE 6.8 to 5.7, roman 3.4 to 2.7.
4. `e94d4f0` **Streamed stdin.** When a program's only use of `stdin` is one top-level
   `for x in stdin.lines` (or `.split`), the input is read in 64 KiB blocks as the loop goes.
   Log-analyzer 8.48 to 1.61 MiB and 12% faster; grades 5.07 to 3.67 MiB, which put it at or below
   C++; bank, reverse-words, RLE, palindromes and brackets down to 1.61 MiB.
5. `c052d0d` **Overflow checks against a constant** as a range test, so GCC keeps what it knows
   about the values: Collatz 6.39 to 5.63 ms, primes −2.9%.
6. `0c9b424` **Narrow int tables.** A local `[int]` only made by `[c]*n` and indexed stores 32-bit
   values until one does not fit, then widens in place: Collatz 5.63 ms and 9.25 MiB to 5.23 ms
   and 5.63 MiB.
7. `e9749f6` **Size-class allocator.** Blocks up to 512 bytes come from free lists per 16-byte
   class instead of malloc: geometric mean 1.49× to 1.37× C++ time, ten tasks 9–29% faster.
8. `97408b7` **Strings built in place, `int(s,base)` without dividing:** base-convert 4.01 to 3.43
   ms, expr-eval 5.77 to 5.12.
9. `77ed282` **Indexed characters as bytes.** `s[i]` read only by `==`, `in`, a character test or
   `ord` uses the byte of an ASCII character without making a string; a cleared string keeps its
   buffer; integers format two digits at a time. RLE 4.89 to 3.35 ms.
10. `e7351a2` **Short copies inline, digits from a table:** expr-eval 4.88 to 4.35 ms, base-convert
    3.33 to 2.88, csv 35.6 to 33.5, text-wrap 10.3 to 9.4.
11. `779c5d9` **Streamed lines reuse the loop variable's buffer**, and each block is checked for
    ASCII once: RLE 3.11 to 2.66 ms.
12. `c58d32e` **One division for `n%b` and `n//b`**, and `x in "..."` as a test against two 64-bit
    masks: base-convert 2.90 to 2.62 ms, expr-eval 4.38 to 4.08.
13. `d5cfcba` **Streaming from a constant slice** such as `stdin.lines[1:]`: csv-report 35.3 ms and
    24.3 MiB to 23.3 ms and 1.6 MiB.
14. `50cd227` **A table for single-character keys** in small text maps, used by lookups whose key
    the compiler sees is one character: brackets 5.06 to 3.63 ms.
15. `3663324` **`sb_add` out of line**, which undid a Life slowdown that item 10 caused: Life 11.94
    to 9.77 ms.

`07ea376` fixes a bug this work found on main: an empty string made at run time and `""` hashed
differently, so a map could hold `""` twice ([#29](https://github.com/skylarryan212-maker/Thorn/issues/29)).
The scorecard itself is `ba3c91f`, `88d4491` and `bce4d7d`.

## Correctness

- The golden suite, which runs every program under `tests/` and every benchmark solution, passes
  in release builds, under the debug allocator that fails on leaks and use of freed memory, under
  ASan with UBSan, and under UBSan alone with the size-class allocator active.
- The branch adds 32 test programs. For 31 of them the expected output is what main prints; this
  was checked again for this report by running main's compiler on each. The exception is the
  empty-string test, where main is wrong (#29) and the expected output is Python's.
- Code-shape tests (`compiler/tests/streamed_stdin.rs`, `narrow_tables.rs`) list which programs
  stream their input and which tables stay narrow.
- Every timed run's output matched `tests/3.out`.

## Costs and limits

- **GCC reacts to unrelated changes.** Twice a runtime change slowed Life by 18–22% without
  touching its loop: GCC inlined a string helper into the function holding the loop and allocated
  its registers worse. Both were caught by full runs and fixed by keeping the helper out of line
  (`str_len`, `sb_add`). Small differences between commits can come from such effects.
- **Costs kept on purpose:** the allocator raised shortest-path's peak memory 13.5% (14.2 to 16.1
  MiB) when it landed; the inline room check in `str_reserve` made text-wrap 5% slower and
  base-convert 3% faster.
- **One machine, one C compiler, `-O2`.** Clang is not installed here, so Clang builds were neither
  timed nor tested. Compile time and the size of generated code were not measured; guarded loops
  and the character-key lookups add code.

## The 10 tasks still behind C++

| Task | Time, memory vs C++ | What the Thorn program does that the C++ one does not |
|---|---|---|
| 02-primes | 1.41×, 2.16× | keeps one byte per flag where C++'s `vector<bool>` keeps a bit, and builds the list of primes (`range(n+1).filter`) to count and sum it; C++ counts and sums inside the sieve |
| 05-palindromes | 1.38×, 0.41× | copies each line in `lower`, builds a list of one-character strings (`.chars.filter`) and a reversed copy of it; C++ builds one cleaned string and compares it from both ends |
| 09-caesar | 2.14×, 0.95× | builds a list of one-character strings per line (`chars.map`) and joins it; C++ shifts the bytes of the line in place |
| 11-spiral | 10.07×, 1.94× | uses a different algorithm (rotate and transpose); a matched-algorithm variant is needed before comparing |
| 12-roman | 1.13×, 0.38× | divides 13 times per number, each division waiting for the last (`n%=a`); C++ subtracts in a loop |
| 13-word-freq | 1.27×, 1.40× | keeps the input and a lowered copy (C++ lowers as it scans), makes a new string per word (C++ reuses one buffer) and sorts every distinct word (C++ uses `partial_sort` for the top 10) |
| 15-log-analyzer | 2.24×, 0.41× | splits every line into a list, keys the hour counts by a sliced string and joins the message of every error; C++ reads the hour from two bytes into an array and takes one substring |
| 19-life | 4.83×, 0.43× | builds a new list of lists each generation and reads each neighbour through two checked indexes after four bound tests; C++ pads the grid so its unrolled sum needs no checks |
| 20-shortest-path | 2.40×, 1.60× | spends 68% of its samples in `heappop`, which compares twice per level on the way down, where libstdc++'s pop compares once per level and then sifts the last element up (profiled for this report; memory not yet profiled) |
| 21-text-wrap | 1.36×, 1.58× | keeps every input line, a copy of them (`l[1:]+[""]`) and a list of every output line until the end; C++ reads line by line and keeps the output text and one paragraph's words |
