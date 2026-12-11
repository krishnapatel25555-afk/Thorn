# Phase 4 compiler behavior and benchmark review

**Verdict for [#34](https://github.com/skylarryan212-maker/Thorn/issues/34).**
Four programs distinguish `f5b3050` from the language rules. Two give wrong output and two
fail to compile. The corrections below restore the earlier behavior. The reported aggregate
benchmark results reproduce from the samples. Keep the issue open for the remaining review.

## Four regressions

Run each file with `thorn run --v1 FILE` at `f5b3050` and after the change. All four also
give the expected answers with `f30be5f`, before #30. No existing expectation changed.

| Case | Before | Correction |
|---|---|---|
| [Split with a mutating separator](../../tests/v1/run/split_separator_order.th), #33 | `c d c d` | Evaluate the source before the separator. Keep its value when the separator may change it. The two pieces and the updated variable print `a b c d`. |
| [An explicit empty check](../../tests/run/split_empty_check.th), #33 | Invalid C condition `!()` | A zero-length check has no unpack assignments. Leave the statements alone and verify the full assignment window before collecting targets. Both checks print `empty`. |
| [Nested partial sorts](../../tests/run/nested_top_k.th), #33 | `[2, 1]`, `[2, 1]`, `[1, 2, 3]` | Restore the enclosing limit after lowering the inner sort. The outer slices produce `[2]`, `[]`, `[2]`. |
| [Negating a constant](../../tests/run/negate_negative_zero.th), #37 | The C compiler reads `--0.0` as a decrement | Parenthesize a literal with a negative sign bit, including negative zero. The answer is `0.0`. |

## What was checked

* **#30.** Traced selection of streamed input, single-use stdin, character comparisons and
  string concatenation. Streaming requires a single use across all functions and an eligible
  top-level loop. In-place concatenation excludes a right-hand expression that reads its
  destination. Replay included retained lines, Unicode, string keys, narrow tables, arithmetic,
  division and the existing panic cases.
* **#33.** Examined the folded-list use counts and delayed sum error, tuple and key operand
  ordering, split recognition, slice snapshots, first-k sorting and integer matches. A break
  selects the outermost switch at its own loop depth. A nested sort exposed why a pending
  optimization must have expression scope. Replay included fixed-width sums and float parsing.
* **#36.** Checked the whole-file versus object/header split in the driver, the splitter’s
  dependency walk, range unrolling, and stdin handoff. The runtime and executable keys include
  the C argument vector and `-ffp-contract=off`. The vector alone does not identify a compiler
  upgraded in place. Use a fresh cache when changing toolchains for a comparison. The splitter
  unit tests run on Windows, while the actual Windows driver emits one file.
* **#37.** Checked the observable behavior of carried recurrences, character comparisons,
  global literal substitution and whitespace integer conversion. The carry optimization
  excludes `continue`, and decimal conversion falls back to the ordinary parser on unusual
  pieces. The existing random loop generator does not exercise nested sort expressions,
  mutating separators, module initialization or these constant substitutions.

For a differential check, build the compiler in a separate export of `f30be5f` and the candidate
with `cargo build --locked`. Take the 82 new `.th` files under `tests` from
`git diff --name-only --diff-filter=A f30be5f f5b3050 -- tests` plus the four above. Run
both binaries with `run`, adding `--v1` for `tests/v1`, feeding the sibling `.in` or empty
input. Compare exit status and both output streams byte for byte. **83 of 86 agreed**.
The candidate matches the golden files on the remaining three. The old compiler treats some
empty strings as different keys in `empty_string_keys` and finds only 2,937 of 3,005 values
in `str_order` (68 empty strings). In `float_round_each` the old compiler prints a nonzero
residual instead of rounding the product before subtraction.

## Evidence and limits

Run `python docs/decisions/data/check_phase4.py` from the root. It checks round counts, run
orders, pass sets and geometric means from per-task medians. Build samples are rounded to
0.01 ms. Each row uses the candidate and the comparator within the same file.

| PR | Comparator | At or below on time and RSS | Time ratio | RSS ratio | Build ratio |
|---|---|---:|---:|---:|---:|
| #30 | C++ | 12/22 | 1.2082 | 0.6247 | — |
| #33 | Rust | 11/28 | 1.3528 | 0.8846 | 1.4694 |
| #36 | Rust | 10/38 | 1.4491 | 1.0083 | 0.8462 |
| #37 | Rust | 12/38 | 1.3516 | 1.0033 | 0.8504 |
| #37 | C++ | 16/38 | 1.0722 | 0.7612 | 0.5295 |

* `git diff f30be5f f5b3050 -- bench/tasks` is empty. All 18 fixtures of tasks 23–28
  also matched their Python solutions. The larger tasks were developed alongside the
  optimizations. Treat them as development workloads. Spiral uses different algorithms.
* The scorecard checks a normalized output fingerprint in the warmup and each timed run.
  It runs fresh program builds with the runtime already available. That is useful for repeated
  development. Budget separately for a cold build (511 ms total for the first #36 candidate
  build). It records runtime RSS, not peak build memory. The JSON does not retain every
  shuffled build order or the binaries. No Linux timings were repeated here.
* Local checks used Windows, Rust 1.92.0 and Zig 0.17.1 cc. Restore inputs with
  `python bench/prepare_large.py`, then run `cargo test --locked --workspace` and
  `cargo test --release --locked --workspace`. The golden suite includes debug allocation
  on non-large success cases. Both suites passed. A further release golden run passed with
  `THORN_CC="zig cc -fsanitize=undefined,float-cast-overflow -fno-sanitize-recover=all"`.
* This is a scoped Codex review. It does not complete the named external review, certify
  memory safety, cover Unix cache concurrency or validate the runtime's GCC-specific
  assumptions. The Windows Zig toolchain did not enable address instrumentation in its
  reported compiler flags. No ASan result is claimed.
