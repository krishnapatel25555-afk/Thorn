# Guarded loops: version a proven, fixed-bound numeric list loop

Status: on by default in v0 and v1 since the `phase-4/cpp-parity` branch. It began as an
opt-in experiment on baseline `b91b435` (draft PR #27), recorded below. The `phase-4/run-time`
branch (#37) extended it to several lists, affine indexes, steps of either sign, ASCII characters
and carried recurrences ([below](#extended-on-phase-4run-time)); the sections after that one
describe the first version.
No syntax, runtime representation or program behavior changes. This is not a
general bounds-check elimination pass and is not a claim about all Thorn programs.

## What changes

A loop repeatedly reading and writing elements (including numeric fields of
unmanaged records) in a single local list may receive two variants. The compiler
must first prove all its subscripts are unmodified range counters that traverse
nonnegative indexes below known, exclusive upper bounds. At entry it checks that
the list exists, has sufficient length, and has exactly one owner. On success,
direct element addresses replace checks and detach-on-write helpers inside the
loop. On failure, the original loop executes, including all checks and ordinary
copy-on-write. A shared list is *not* detached simply to enter the fast path.

For example, `for i in range(3):a[i]=a[i]+a[i]` has one scalar assignment and
three provable list accesses. Aliasing `b=a` beforehand preserves the original
snapshot through the ordinary path. If the list is short, the ordinary code
traps at the original element and line, rather than prematurely during dispatch.

The outer header is evaluated once and checked arithmetic is emitted as before.
A dynamic outer repetition count is permitted when all subscripts are bounded by
nested qualifying ranges. Nested induction-variable reuse, rebinding an active
bounded counter, unknown calls, managed elements, changing list shape, list
escapes, inout functions and non-proven indices are all intentionally outside
the proof. A node budget limits region duplication; nested versioning within a
chosen region is disabled. This can still increase generated C and binary size.

## Extended on `phase-4/run-time`

[`guarded.rs`](../../compiler/src/codegen/guarded.rs) gives the current argument. In short:

- A loop may index several local lists, numeric or of unmanaged records, and read characters of
  strings it compares with `==` or `!=`.
- An index is affine in one loop variable: the variable, the variable plus or minus a constant or
  a local the loop never assigns (a nested loop's variable counts as assigned), or such a constant
  or local alone. Being monotonic, it lies within its list for every value of the variable when it
  does at the variable's two extremes, which the entry test computes with overflow-checked
  arithmetic, for a step of either sign. An index below zero takes the checked version, which
  counts it from the end.
- Lists the loop writes must be unshared at entry; strings it reads by character must be ASCII, so
  the byte read is the character `rt_ch_at` would give.
- A numeric list written at one index, `j+k`, and read at `j+k-step`, with a step of 1 or −1 and no
  `continue`, has that element carried in a variable, reloaded from memory at the end of each step
  of its own loop.

Matmul, knapsack and edit distance take about half of their earlier time
([report](../../bench/report/phase4-run-time.md)). `bench/guardfuzz` tests the extension
differentially: random programs with these loops and nearby ones the proof must refuse, run by a
compiler that keeps every check and by the candidate, must print the same output and exit status.
It found no difference in 2,500 programs, and it finds the two bugs that were fixed during the
work when they are put back.

## Measured on by default

On the `phase-4/cpp-parity` branch, `bench/scorecard` on one idle Linux machine (Intel Core
Ultra 7 265K, GCC 15.2, pinned to one performance core, 21 paired rounds, the large input of
200,000 steps): N-body takes 6.86 ms with guarded loops against 7.80 ms without them and
6.93 ms for the repository's C++ solution. Peak memory is unchanged at 1.82 MiB (C++ 4.12 MiB).
Of the 22 benchmark tasks, only N-body has a loop the proof accepts.

## Original opt-in measurement (archived)

Recorded with the opt-in v1 build on a different Linux machine: same unchanged Thorn source, stock versus the opt-in compiler, same native GCC
release optimization. Times are median wall time (not compiler build time):

| Workload | Stock | Opt-in | Speedup |
| --- | ---: | ---: | ---: |
| N-body, 200,000 steps | 19.396 ms | 14.962 ms | 1.30x |
| Eight-channel integer meter, 500,000 ticks | 21.427 ms | 11.672 ms | 1.84x |

The meter is an independently written integer workload with a different layout,
nonzero lower bound and per-channel checksum/state. It is not a second copy of
the floating-point N-body program. Fallback, exact output and full-state controls
were exercised separately; no timing gain is claimed for the fallback. Measures
are Linux only. They do not establish language-wide speedups, a smaller process,
or an advantage over optimized Rust for either task.

GNU `size -A` on these exact ELF files shows a cost: N-body's executable
`.text` grew from 8,464 to 11,015 bytes and the meter's from 5,495 to 5,751.
The meter variant with a dynamic channel bound had 5,495 bytes in both builds.
This is machine instruction size, not whole-file size or process memory.

## Reproduce / review

GNU-compatible C compiler and Rust with Cargo required. Run from the repository
root on this branch. Use the same emitted C compiler and flags for both versions:

```sh
python bench/prepare_large.py
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --release -p thorn-scorecard
target/release/scorecard -t 22 --thorn base=OTHER/target/release/thorn --thorn new=target/release/thorn
```

`OTHER` is a checkout of the branch before this change, built with `cargo build --release`.
The loop is marked `/* guarded list loop */` in `thorn emit-c` output.

Use separate release build directories if timing the Thorn compiler itself.
Compile both native programs before measuring, use identical inputs, warm up,
alternate run order, report dispersion, and **compare the output for every run**.
The duplicated loop makes the executable larger: N-body's `.text` grew by about 30%
in the original measurement. The proof was reviewed for the opt-in version; making it the
default for v0 as well was checked with the golden suite, its debug-allocator runs and the
sanitizers, but has not had an independent review.
