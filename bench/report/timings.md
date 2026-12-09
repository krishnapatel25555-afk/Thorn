# Phase 1 runtime: matched native and scripting baselines

22 tasks, identical frozen large input per task, 7 randomized measured rounds per implementation after one warmup. All **770 measured executions** and their warmups matched expected output under the benchmark's whitespace rule. Compilation is excluded.

| Against | Relative speed of Thorn (geometric mean) | Tasks with lower Thorn median |
| --- | --- | --- |
| Python | 4.24× | 21/22 |
| Node/JS | 4.76× | 22/22 |
| C++ | 0.62× | 4/22 |
| Rust | 0.51× | 1/22 |

Each ratio is the baseline median divided by Thorn's median. Greater than 1 means Thorn took less time. The geometric mean gives each task equal weight; it does not describe a user's particular workload. Win counts compare medians, not statistical significance. Especially close results should be read as ties.

## Wall clock by task (milliseconds)

| Task | Thorn | Rust | C++ | Python | Node/JS | Thorn min–max |
| --- | --- | --- | --- | --- | --- | --- |
| 01-fizzbuzz | 3.04 | 3.99 | 5.54 | 32.26 | 77.81 | 2.53–4.78 |
| 02-primes | 22.33 | 19.72 | 22.66 | 158.17 | 86.49 | 21.10–24.52 |
| 03-reverse-words | 14.12 | 9.94 | 19.20 | 29.90 | 84.94 | 13.65–16.18 |
| 04-collatz | 12.40 | 10.93 | 9.07 | 402.81 | 157.31 | 11.52–12.83 |
| 05-palindromes | 18.37 | 6.33 | 8.40 | 49.13 | 88.60 | 16.12–26.82 |
| 06-rle | 15.98 | 9.57 | 6.55 | 57.73 | 90.88 | 14.77–17.26 |
| 07-anagrams | 13.55 | 7.76 | 12.59 | 36.03 | 90.23 | 12.73–16.94 |
| 08-brackets | 12.16 | 6.87 | 7.79 | 42.81 | 80.92 | 11.28–12.48 |
| 09-caesar | 20.88 | 8.96 | 8.11 | 19.65 | 105.18 | 19.52–28.53 |
| 10-base-convert | 9.13 | 5.30 | 6.44 | 37.64 | 101.17 | 8.37–10.23 |
| 11-spiral | 73.92 | 4.65 | 10.04 | 171.87 | 78.70 | 71.45–102.23 |
| 12-roman | 6.40 | 3.79 | 4.78 | 36.39 | 77.60 | 6.23–7.29 |
| 13-word-freq | 119.64 | 48.95 | 58.88 | 291.33 | 272.17 | 113.76–216.98 |
| 14-csv-report | 74.99 | 40.92 | 66.00 | 180.07 | 183.91 | 72.28–87.40 |
| 15-log-analyzer | 61.81 | 20.05 | 17.68 | 124.87 | 132.58 | 56.14–64.45 |
| 16-bank | 30.19 | 26.76 | 46.69 | 104.43 | 162.65 | 28.99–33.97 |
| 17-grades | 28.05 | 12.73 | 27.49 | 61.56 | 131.90 | 26.69–31.47 |
| 18-expr-eval | 15.51 | 7.55 | 8.26 | 67.54 | 94.37 | 14.05–16.43 |
| 19-life | 22.26 | 12.28 | 5.10 | 140.19 | 73.82 | 20.03–27.17 |
| 20-shortest-path | 364.89 | 109.46 | 139.84 | 4530.57 | 367.18 | 349.09–376.66 |
| 21-text-wrap | 21.21 | 12.22 | 15.57 | 38.39 | 95.62 | 20.95–25.75 |
| 22-nbody | 18.49 | 9.39 | 14.24 | 892.95 | 81.13 | 17.07–32.77 |

## Setup and interpretation

- Started 2026-12-09T20:59:02+00:00. Linux-6.18.64-x86_64-with-glibc2.41; AMD EPYC 9V74 80-Core Processor; 9 logical CPUs visible. Median whole-machine busy before / after: 0.11% / 0.22%. This is one VM, not a cross-platform speed claim.
- thorn 0.1.0; rustc 1.92.0 (ded5c06cf 2025-12-08); g++ (Debian 14.2.0-19) 14.2.0; Node v24.22.3; Python 3.12.16. Thorn C driver: `gcc` (`-O2 -std=gnu11`); C++ (`-O2 -std=c++17`); Rust (`-C opt-level=3 --edition 2021`). Different toolchains and optimization levels are visible, not assumed equivalent.
- Start a fresh process on every sample, including Python and Node. Read the fixture outside the timer; time process startup, stdin transfer, execution and captured stdout, then check the result outside the timer. Each round permutes all five implementations (seed 34501); raw run order is retained. This is **not** a steady-state JIT, compiler-speed, memory-use or pure compute benchmark.
- The programs solve the same task, not necessarily with the same algorithm or library calls. The corpus and builtins were developed together. Jelly and minified Python are source-density controls and are not included in this five-way speed table. The Windows Jelly pass/timeout checks are separate.

[Raw millisecond measurements and order for every run](timings-linux.json) · [Task specifications](../tasks) · [Token measurements](tokens.md)

Reproduce on an idle machine from the checkout root:
```sh
cargo build --release
python bench/prepare_large.py
python bench/measure.py --rounds 7 --seed 34501 --output bench/.work/local-timings.json
python bench/summarize_timings.py bench/.work/local-timings.json -o bench/.work/local-timings.md
```
