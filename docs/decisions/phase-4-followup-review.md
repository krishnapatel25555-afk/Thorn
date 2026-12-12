# Phase 4 follow-up: compiler correctness and evidence

This is the independent follow-up to [#44](phase-4-optimization-review.md) for
[#34](https://github.com/skylarryan212-maker/Thorn/issues/34). It covers the merged
changes in #30 (`cd35453`), #33 (`eb15a20`), #36 (`0563606`) and #37 (`718d0e7`).
The fixes and test results below use `90cde6e0c8668e200aef5ca0de1120f616465774`
as the unmodified base. The architecture decision in #24 is separate.

**Verdict.** Keep the optimizations, with the narrower conditions below. Three
user-visible differences survived #44. In the most important one, a function
prints the correct split fields but silently loses the assignment its caller
was meant to see. The other two affect floating-point inputs. An additional
splitter test catches a missed fallback. Two runtime changes clarify platform
assumptions; neither is a demonstrated wrong result on this host.

## What changed

| Priority | Evidence before the correction | Correction and trade-off |
|---|---|---|
| High, #33 | [Split into a caller's list](../../tests/v1/run/split_inout.th): the caller gets `['placeholder']`, not `['red', 'blue']`, even though the function prints `red blue`. | Do not eliminate the split list when the assigned local is an `&` parameter. A hand-written assignment, length check and indexing can resemble an internal unpack. Real internal temporaries remain eligible. |
| Medium, #33 | [Sorted prefix](../../tests/run/sorted_key.th) and [f32](../../tests/v1/run/sorted_f32.th): the direct prefix is `[1.0]`, versus `[3.0]` after storing the sort. A key containing NaN is not a total order. | Use the full stable sort for keys that can contain floats, including tuples and lists. This preserves the ordinary sort's result rather than defining a new NaN order. Finite floating-point keys also give up the shortcut. Integer, boolean, string and eligible aggregate keys retain it. |
| Low, #33 | [Decimal input limit](../../tests/v1/run/float_limits.th): two equally long, trimmed numbers disagree on acceptance at 128 and 129 bytes when one uses a padded exponent. | Test the existing 127-byte limit before choosing the decimal fast path or the general parser. The boundary is unchanged from before #33. |
| Low, #36 | The splitter rejected duplicate multiline definitions but not repeated one-line definitions or a mix. The new unit test failed with the original splitter. | Refuse duplicate helper definitions in either order, leaving the C file whole. This tests the splitter contract, not a claim that ordinary code generation emits duplicates. |

Run the four linked programs with `thorn run FILE` (add `--v1` before the file
under `tests/v1`) against the same new expectations. Each matched at `f30be5f`
and `cd35453`, differed at `eb15a20` and unpatched `90cde6e`, then matched after
the corrections. No previous expected output was edited. The splitter test is
`parts::tests::duplicate_definitions_are_not_split`.

Two preventive changes in [the runtime](../../compiler/runtime/thorn_rt.h):

* **#30:** the initial allocation starts with zero space available. Only compute
  remaining space once a chunk exists. Ordinary size-class allocation runs in
  the non-ASan suite; this is a source-level correction, not a failing output case.
* **#33:** byte searches and comparisons expect the first octet of an eight-byte
  load in the low bits. Normalize the load on targets identified by the compiler
  as big-endian. [The native test](../../compiler/tests/runtime_octets.rs) checks
  the representation contract. Only little-endian x86-64 ran here.

## Invariants examined

* **#30, ownership.** Traced the class size including the header, leftover
  chunk reuse, free-list returns, zeroing and growth into malloc. Reviewed
  reserve, append, prepend, clear, repeated append and interpolated appends
  against sharing and operand evaluation; the in-place path needs a stable
  destination and must not consume the only copy an operand still needs.
  Checked retained line and whitespace pieces against buffer reuse, ASCII
  versus owned character lifetime, byte-key map lookup and invalidation, and
  equivalent empty-string hashes.
* **#30, selection and arithmetic.** Reviewed local-only narrow tables, the
  large/dynamic size gate, widening and disallowed escaping or mutating uses.
  Stream selection counts stdin uses across functions and limits shortcuts
  to eligible top-level consumption, including a constant nonnegative skip.
  Checked constant arithmetic, shared floor division and remainder, signed
  formatting in digit pairs and the digit limits for all 35 supported bases.
* **#33.** Traced single-assignment list folds and restrictions to later
  length/sum consumers, preservation of callback evaluation, and reporting
  checked overflow at the use of the sum. Reviewed mutation checks before
  borrowing keys/tuples, switch exits at the current loop depth, split
  source/separator order, capture of slice bounds and concatenated parts,
  stable selection, owned sort/reverse/case conversion, fill operand order,
  decimal parsing, comparison and hash load ranges, reading stdin, byte tests
  and pop. The split list and sorted prefix still needed the exclusions above.
* **#36.** Checked whole, declaration and implementation linkage. The current
  out-of-line runtime routines examined do not call back into generated code
  or jump back into it; revisit GCC's `leaf` assumption before introducing such
  callbacks. The splitter recognizes a fixed set of generated names and walks
  helper references to decline splitting when mutable file-scope state could
  be reached. It is not a general C parser. Reviewed unroll hints, single-use
  stdin handoff outside loops, numeric array evaluation, decimal integers
  and float rendering.
* **#36, builds.** Reviewed per-attempt files, publication by rename, ownership
  and mode checks, the runtime and executable keys including compiler arguments
  and `-ffp-contract=off`, and whole-file fallback. Four simultaneous cold
  builds of the same word-frequency sample on Linux all returned the correct
  answer, leaving one runtime and one executable. A warm repeat reused them;
  changed compiler arguments produced separate entries, and the whole-file
  build used a separate executable. Compiler arguments do not identify a
  toolchain replaced in place: use a clean cache for comparisons.
* **#37.** Compared the proof's permitted operations to the emitted tests and
  both loop versions. Offsets must remain invariant, including across nested
  loop binders; entry tests check both limits of monotone index expressions,
  skip empty dynamic ranges, and keep negative indices on the checked path.
  Written targets require exclusive ownership; external mutable parameters
  preclude the proof. Character shortcuts require ASCII. A carried recurrence
  needs a unit step and matching write form. The end-of-iteration reload
  covers skipped conditional writes; `continue` disqualifies carry and
  `break` has no successor. Also checked single-write global literals and
  the prefix cut-off at reads, calls, closures or callbacks, and the integer
  split/map shortcut's general-parser fallback. The random loop generator
  is not an oracle for callback ordering, module initialization, special
  floating values, arbitrary ownership graphs or all integer extremes.

## Evidence

Independently checked each archived scorecard against the JSON in its merge
commit, validated task coverage, recorded run orders and sample counts, and
recomputed per-task medians, joint pass sets and geometric means. The original
`bench/tasks` tree stayed at `778a924ef1f3fa812b095a0a51ce2cf3c7d29ca8` at
all four merges, #35, #44 and the base. These are **archived results**, not
speedups from the corrections above. Ratios below 1 favor Thorn.

| Archive | Peer | Both time and RSS at or below peer | Time | Peak RSS | Build |
|---|---|---:|---:|---:|---:|
| #30 | C++ | 12/22 | 1.2082 | 0.6247 | n/a |
| #33 | Rust | 11/28 | 1.3528 | 0.8846 | 1.4694 |
| #36 | Rust | 10/38 | 1.4491 | 1.0083 | 0.8462 |
| #37 | Rust | 12/38 | 1.3516 | 1.0033 | 0.8504 |
| #37 | C++ | 16/38 | 1.0722 | 0.7612 | 0.5295 |

#33's 11 were all on the original 22. #37's 12 against Rust split 11/22
and 1/16. #36's build comparisons hold for 27/38 against Rust and 38/38
against C++ **with the runtime available**. The first #36 build took about
511 ms including runtime compilation. Distinguish that from a fresh
application build reusing the runtime. Runtime RSS is not compiler memory.
The timing runner verifies a normalized output fingerprint and length,
not byte-for-byte identity. The programs do not always use the same algorithm
(e.g. Spiral); the 16 new tasks were developed with the optimizations. Neither
the scores nor the small run here establish language-wide parity. The archives
do not retain the original binaries or every shuffled build order.

## Local checks and limits

Linux x86-64, Rust 1.92.0, GCC/G++ 14.2.0 and Python 3.12.16. In a clean checkout
with the benchmark fixtures restored, these are the relevant commands:

```sh
python3 bench/prepare_large.py
cargo run --locked --release -p thorn-scorecard --bin gen-inputs
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo test --locked --release --workspace
THORN_WHOLE=1 cargo test --locked --release -p thorn --test golden
THORN_CC="gcc -fsanitize=undefined,float-cast-overflow -fno-sanitize-recover=all" \
  cargo test --locked --release -p thorn --test golden
ASAN_OPTIONS=detect_leaks=0 \
  THORN_CC="gcc -fsanitize=address,undefined,float-cast-overflow -fno-sanitize-recover=all -fno-pie -no-pie" \
  cargo test --locked --release -p thorn --test golden
cargo build --locked --release --workspace
python3 bench/run.py check -l th --large
python3 docs/decisions/data/check_phase4.py
```

* Formatting and Clippy passed. Both workspace profiles passed 83 tests
  each, including the golden runner. Whole-file, UBSan and ASan+UBSan
  golden runs passed. ASan uses plain malloc; the ordinary and UBSan runs
  exercise the size classes. Leak detection in ASan was off. The ordinary
  golden runner separately checks debug allocations on eligible successes.
* 114/114 Thorn task outputs passed. Independently compiled or ran the
  Rust, C++ and Python references for tasks 23–38 on all three inputs:
  144/144 were byte-identical to their respective expected files.
* Bounded checks compared the candidate with `f30be5f` and independent
  expected results: 11 loop sizes with branches, snapshots and nested
  loops; eight retained CRLF/UTF-8 streams; 198 decimal conversions checked
  after text round-trip; and 630 signed integer conversions across bases
  2–36. Sixteen existing success cases also matched both compilers.
* The smoke scorecard used the unmodified base, candidate, C++ and Rust,
  one build round, one warmup and three measured rounds for each of 38
  tasks: all 608 output checks passed. Reproduce with
  `target/release/scorecard --thorn before=BASE/target/release/thorn --thorn after=target/release/thorn --build-rounds 1 --rounds 3 --max-busy 0`.
  This run was unpinned with the load gate disabled, for correctness only.
* This is source review and ordinary regression evidence, not an exhaustive
  proof, a security assessment or a new performance study. No fresh randomized
  campaign, original GCC 15.2 timing replay, Clang, native macOS, Windows or
  big-endian run is claimed. Run the repository's platform checks on the final
  branch before merging.
