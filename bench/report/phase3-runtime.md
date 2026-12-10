# Phase 3 run-time cost

Two questions: does the Phase 3 compiler slow down existing programs, and what do the v1 features
cost at run time compared with the v0 code they replace? Both are answered by
[bench/compare.py](../compare.py), with every round of every run in
[phase3-compare.json](phase3-compare.json) and [phase3-compare-fixes.json](phase3-compare-fixes.json).

**Setup.**
- **Machine.** One Intel Core Ultra 7 265KF under Linux 7.0, with GCC 15.2.0 as Thorn's C compiler,
  using Ubuntu's default flags (see `results_deep` below).
- **Timing.** The machine is shared, so every run was pinned to one core that was idle at the time
  (`nice -n 10 taskset -c 5`). Before each run, the script's idle check found the machine 1.2–2.2%
  busy; during any program it was at most 8.5% busy. Times are whole processes, the median of 11
  rounds, each round in a fresh random order, after a warmup run.
- **Compilers.** `base` is main at `9be90f7`; `v0` and `v1` are this branch at `c14f564`, without and
  with `--v1`. The JSON marks that commit `-dirty` because documents were being edited in the
  working tree; the compiler's sources were committed. The compiler at `af913e3`, after the
  reviewers' checks of the fixes, emits the same C for all 44 benchmark builds and all 18
  feature-pair programs. The max-effort review's fixes (`8950268` to `646d08b`) change that C in
  three places: the debug allocator, which timed builds leave out; the runtime's `str_append`, which
  now compares two pointers before it appends; and the v0 programs of `inplace` and
  `inplace_large`, which hand `xs` over through one temporary instead of two. GCC 15.2 at `-O2`
  compiles 56 of the 62 programs to the same assembly as before, `inplace` and `inplace_large`
  included. The other six, the v0 and v1 programs of 06-rle, 12-roman and 21-text-wrap, append to
  strings; they were not timed again.
- **Inputs.** The task inputs are the large inputs that `bench/gen_inputs.py` generates, made in
  memory by `compare.py`; the released fixtures and their expected outputs were not downloaded, so a
  task's output was checked only for agreement between the builds. Each feature pair's output was
  checked against a separate Python program.

These numbers compare Thorn with itself; [timings.md](timings.md) remains the comparison with other
languages.

## Existing programs are not slower

All 22 benchmark solutions, compiled by main and by this branch:

| Measure | Geometric mean of the 22 median ratios |
|---|---:|
| branch v0 / main | 1.005 |
| branch v1 / main | 1.003 |
| branch v1 / branch v0 | 0.998 |

Every task is within 4% of main; the largest difference is 19-life at +3.8% in v0 mode, and the same
program in v1 mode is at +1.2%. The generated C now differs from main's in almost every program,
because the fix for the use-after-free that the design review found (`8e0ff6c`) clears each
temporary whose reference moves out. The timings show no cost from it.

## What the v1 features cost

Nine pairs in [bench/features](../features/README.md) do the same work, one written the v0 way and
one the v1 way. Eight run for 0.15 to 0.5 s, so process start-up does not hide the difference;
`inplace` keeps its first size, 20,000 pushes, to show main's quadratic copying.

| Pair | v0 code | v1 code | main v0 ms | branch v0 ms | branch v1 ms | v1 / v0 |
|---|---|---|---:|---:|---:|---:|
| small_results | sentinels in `int` | `i32!i32`, `u8!u8`, `?` and wrapping | 389.85 | 390.18 | 256.77 | **0.66** |
| parse | `w.isdigit?int(w):0` | `int(w)??0` | 508.43 | 499.77 | 337.11 | **0.67** |
| wrapping | 32-bit hash masked with `&0xFFFFFFFF` | `u32` with `*%` | 283.70 | 284.06 | 228.37 | **0.80** |
| results | sentinel `-1` through two inlined calls | `int!str` and `?` | 188.96 | 188.86 | 152.58 | **0.81** |
| inplace_large | `xs=add(xs,v)` returning the list | `add(&xs,v)` | not run | 231.69 | 230.90 | **1.00** |
| dispatch | branch on an operation code, each call taking the last result | list of function values | 254.57 | 254.14 | 257.10 | **1.01** |
| inplace | the same as inplace_large, 20,000 pushes | the same | 173.33 | 1.60 | 1.63 | **1.02** |
| results_deep | sentinel `-1` through 8 recursive calls | `int!str` and `?` | 191.51 | 192.33 | 229.92 | **1.20** |
| dispatch_calls | branch on an operation code, independent calls | list of function values | 211.88 | 211.78 | 301.25 | **1.42** |

- **Where the v1 code does less work, it is faster.** `int(w)??0` parses once where the v0 idiom
  scans the word twice; `*%` on a `u32` needs no mask. `small_results` mixes results with narrow
  types and wrapping, so its ratio isolates neither.
- **Two features cost time, and the code around them decides how much.** A call through a function
  value is indirect and cannot be inlined: 1.01 when each call waits for the last one's result, 1.42
  when the calls are independent. Results passed up through real calls cost 1.20 (next section).
  A pair shows one feature written one way in one loop; do not read its ratio as the cost of a
  whole program.
- **`inplace`** shows the largest change, and it is in v0. On main, a function that changes a list
  parameter and returns it copied the list on every call, so building 20,000 items was quadratic.
  This branch hands the caller's value over when the result is assigned back to the same variable,
  so the v0 program is 108 times faster and as fast as v1's `&`. At 500,000 lists of 1,000 items
  (`inplace_large`), main's quadratic copying would take hours, so that pair was not run on main.

### Tokens in the pairs

The pairs are written to be timed, not to be short, and the v1 programs of the three result pairs
declare their types (`f(x:int):int!str`) so that the C they compile to is fixed; inference gives the
same types without them. Counted without the comment lines, with the seven pinned tokenizers, the v1
program as written is smaller in six of the nine pairs: `inplace` −11.2%, `inplace_large` −7.4%,
`dispatch` and `dispatch_calls` −5.3%, `parse` −4.2% and `results_deep` −0.3%. It is larger in three:
`small_results` +21.3%, `wrapping` +4.2% and `results` +4.1%. `wrapping` declares `h:u32` and
converts each byte with `u32(b)`, which costs more than the mask it removes. Without the declared
types, and with the same output, all three result pairs are smaller than v0: `results` −8.9%,
`results_deep` −6.5% and `small_results` −5.7%. These are loops of a few lines;
[phase3-pilot.md](phase3-pilot.md) measures whole programs that models wrote.

### Where `results_deep`'s cost comes from

The v1 function returns its 16-byte `int!str` in two registers, as the v0 function returns its
`int`. It does two more things on every call. It clears a 16-byte temporary on the stack, because
the generated C zeroes temporaries with `memset`. And taking that temporary's address gives the
function a stack-protector check, which Ubuntu's GCC adds by default (`-fstack-protector-strong`);
the v0 function gets neither. Built from the same generated C, 11 rounds on the same core:

| Flags | v0 ms | v1 ms | v1 / v0 |
|---|---:|---:|---:|
| `thorn build`'s (`-O2`, with Ubuntu's defaults) | 192.01 | 230.77 | 1.20 |
| plus `-fno-stack-protector` | 192.44 | 211.36 | 1.10 |
| plus `-fcf-protection=none -fno-stack-clash-protection` | 192.21 | 213.75 | 1.11 |

The stack protector is half of the cost. Clearing only the temporaries that a later path could
release, without taking their address, would remove both halves; that is Phase 4 work. Turning the
stack protector off is not proposed: it is defense in depth for bugs in the compiler and runtime,
and dropping it is a decision for the Phase 4 review.

## Two costs found and removed

The first measurement of these pairs found two hidden costs in the v1 prototype, which commit
`338e520` removes. Timed again on the pairs at their current sizes, the v1 programs as compiled
before the fixes (`cd3ac38`) and after:

| Pair | v1 before ms | v1 after ms | after / before |
|---|---:|---:|---:|
| small_results | 2,795.29 | 254.35 | 0.091 |
| results | 1,044.55 | 152.97 | 0.146 |
| parse | 844.96 | 336.22 | 0.398 |
| the other six | | | 0.993 to 1.030 |

1. **The result tag stalled the CPU.** A result was `{ bool ok; union u; }`. With padding after the
   one-byte tag, GCC kept results in memory and read the tag back as part of a wider word: a
   store-forwarding stall on every result. The tag is now as wide as the payload's alignment, so the
   struct has no padding, keeps its size, and stays in registers.
2. **`??` built messages nobody read.** A failed conversion formatted and allocated its error
   message, which `??` then dropped. Under `??` the failing call now records only that it failed.
   Under `?` and `match`, which can read the message, nothing changed.

Before the fixes, `results` took 5.5 times and `small_results` 7.2 times as long as the v0 sentinel
code, and `int(w)??0` 1.7 times as long as the v0 check. The first fix was found by reading the
disassembly; neither that reading nor the checks that ruled out other causes (loop vectorization,
the same padding in enums) are archived, so the table above is the evidence for the fixes.

## Reproduce

```sh
cargo build --release
git worktree add ../thorn-main 9be90f7 && (cd ../thorn-main && cargo build --release)
git worktree add ../thorn-prefix cd3ac38 && (cd ../thorn-prefix && cargo build --release)
nice -n 10 taskset -c 5 python bench/compare.py --baseline ../thorn-main/target/release/thorn \
  --no-baseline-for inplace_large --output bench/.work/compare.json
nice -n 10 taskset -c 5 python bench/compare.py --baseline ../thorn-prefix/target/release/thorn \
  --baseline-v1 -p feature/ --output bench/.work/compare-fixes.json
# results_deep with other flags: thorn emit-c [--v1] bench/features/results_deep.v{0,1}.th,
# then gcc -O2 -std=gnu11 -w [-fno-stack-protector ...] -o out file.c -lm, input results_deep.in
```
