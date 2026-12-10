# Phase 3 follow-up review (#21)

The [original review](phase-3.md#a-max-effort-review-stopped-early) stopped at `c8befe87`. This follow-up covers its outstanding areas and three suspected slow paths. The fixes are tested **on top of** [#22](https://github.com/skylarryan212-maker/Thorn/pull/22) at `9eb9c76`; #22 owns #16–#20. Nothing here starts Phase 4 or changes historical benchmark results.

## Coverage against the original checklist

| Item | Static review | What was executed / disposition |
|---|---|---|
| Remaining `check.rs` | Declaration/inference passes, type joins and finishing, returns and unreachable branches, patterns, locals/globals, coercion, higher-order calls, field/method resolution and module hints. | v0/v1 golden tests and bounded reference checks. A branch that ended only in an assignment could be accepted as returning a number; v1 now rejects that fallthrough in both `if` and `match`. Diverging branches remain legal. |
| `check_builtins.rs` and `types.rs` | Builtin overloads and iteration, numeric widening, result lifting, unification, concrete types and layout boundaries. | A record field named `items` or `enumerate` now iterates as an ordinary field; the actual map/list builtins still work. Both branches of inline result fields participate in by-value layout validation. A valid finite record/list/result round-trip is tested. |
| `modules.rs`, including `use` resolution | Dotted identifier grammar, module roots, dependency order, sharing/cycles, renaming/visibility, native paths and source-to-file mappings. | Four two-path import diamonds. A real CLI test applies a nested file’s *own alias* from its diagnostic, not a sibling’s alias or the canonical name; a directly imported name takes precedence in a hint. Bad encoding no longer reports “there is no file”. This concerns trusted project resolution, not adversarial filesystem containment. |
| Lexer, parser, diagnostics and formatting | Layout and tokens, brackets/interpolation, expression precedence, postfix/fallback vs ternary, format validation and diagnostic spans. | `?` and `??` can precede a format spec in interpolation; ordinary and nested ternaries remain covered. Text/JSON, Unicode spans, per-file paths, eight bounded invalid inputs and native number formatting are exercised. |
| Errors as values; numbers/format; functions, types and modules | Followed explicit/implicit returns, conversions, closures and typed dispatch through checking and generated code. | On **both GCC and LLVM/Clang**, 364 deterministic native output lines per compiler matched independently computed values: stored/propagated results, fallbacks, signed division/modulo, unsigned and mixed-width arithmetic, formatting, function values, mapping and folding. Each also passed four import diamonds and eight rejected inputs. |
| Compiler robustness, backend, runtime, driver and spec | Reviewed ownership transitions at operand and callback boundaries, early exits, layout and diagnostic boundaries, and compiler-mode compatibility. Static review on sensitive surfaces. | Debug/release suites passed, including normal/debug-allocator builds of output goldens. The release golden suite also passed GCC AddressSanitizer, UndefinedBehaviorSanitizer and float-cast-overflow checks. No pre-fix corruption cases were constructed or run. |
| Python in `bench/` and `eval/phase3/` | Followed task/fixture generation, builds/runs, timed samples, vocabulary/minification, prompts, collection, grading, summaries and reference solutions. | Each timed output must now equal its warmup **after the timer stops**. Pilot compilation timeout records a failed attempt and cost instead of aborting the sweep. If no common tasks pass, the source change is **undefined**, not a division by zero. Seven benchmark-tool and three follow-up tooling tests passed. The grader’s lexical prefilter is not a sandbox. |
| Reports, decision records and migration guide | Compared memory/errors/types/modules/concurrency decisions, migration examples and evidence indexes against implemented features and public data. Concurrency is design-only. | The token report reproduced with seven vocabularies, 22 solutions and 66 executed minified-Python fixtures. All nine v0/v1 feature pairs matched full frozen outputs and small Python controls (the index said six). Seven public pilot references matched both fixtures with Python and Thorn (28 runs). Reconciled both 28-cell grids, 62 attempts/124 recorded verdicts and the summary; recalculated medians and geometric means from 1,012 main, 396 follow-up and 968 reference-count samples. |
| Earlier review-fix diffs | Reread the review rounds identified below, and matched fixes to current implementation and tests. | Current regression tests and public evidence replayed; private model trials and historical failures were not reconstructed. This second look found fresh gaps in branch checking, record-field iteration, nested alias hints and reporting. |

## Earlier fixes rechecked

These ranges refer to the Phase 3 PR history. The [original review tables](phase-3.md#review) identify its individual findings.

- **`8e0ff6c^..6e9c750` (19 commits):** early-exit cleanup, module constants, exact references vs literal conversion, recoverable conversions and matches, tuple assignments/one-line bodies, ambiguous calls and diagnostics, numeric shifts and defaults, and redesigned benchmarks and evidence. Checked current results against golden programs and public reference/measurement data.
- **`6e9c750..4b7d5cd` (19 commits):** deferred inference for stored results, lifting/unit returns and bindings, typed literal collections, one-line bodies, lost-store messages, v0/v1 hints, module qualification, and evidence corrections/regrading. Checked stored result vs lookup semantics and diagnostic suggestions in the actual source file.
- **`4b7d5cd..646d08b` (five commits):** plain-parameter value semantics, argument handover, string ownership, stable match bindings and global name conflicts. Reviewed the fixes and safe invariants in the current tests; no historical memory-corruption cases were run on an unfixed compiler.

## Three confirmed slow paths and one ordering suspicion

| Bounded workload | Before | After |
|---|---:|---:|
| 128 / 512 / 1,024-item literal: visits **per** later-mutation and later-impurity predicate | 8,128 / 130,816 / 523,776 | **127 / 511 / 1,023** |
| 16 / 64 / 128 functions plus main: comparisons to find current function (before), direct index selections (after) | 153 / 2,145 / 8,385 | **17 / 65 / 129** |
| Fold 32 / 64 / 128 values into a list through an exact forwarding callback: elements copied by the COW uniqueness helper | 496 / 2,016 / 8,128 | **0 / 0 / 0** |

The compiler finds the last relevant effects once per argument/list sequence and uses the function index it already knows. For the fold probe, both versions printed the same length/last element; a separate loop copied zero elements on both. Only an actually consumed accumulator is transferred, preserving the external seed, input and captures. Only an exact, ordered forwarding thunk with the same return type can be bypassed, not arbitrary closures. Empty, shared and nonforwarded folds have regression tests. These are **operation counts**, not application speed, total allocations or wall-clock compile time.

For two ordinary checked arithmetic errors, the left source line won in **16/16** cases: function call vs list, `//` vs `%` first, GCC vs LLVM/Clang, and `-O0` vs `-O2`. The suspicion did not reproduce on these paths on the branch containing #22's sequencing changes. It is not proof about all C evaluation orders or an independent resolution of #16.

## Reproduce and limits

Linux x86-64, Rust **1.92.0**, GCC **14.2**, and LLVM/Clang via `ziglang==0.17.1`. Restore all 44 large fixture files with their pinned manifest. The final golden tree exercised **351 program/mode entries**: 81 v0 source programs and 22 benchmarks in both modes, plus 145 v1-specific programs. This does not mean 351 distinct bugs or independent workloads.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo build --locked --release
python bench/prepare_large.py
cargo test --locked --workspace
cargo test --locked --release --workspace
THORN_CC="gcc -fsanitize=address,undefined,float-cast-overflow -fno-sanitize-recover=all" ASAN_OPTIONS=detect_leaks=0 cargo test --release --locked --test golden
python eval/phase3/check_followup.py target/release/thorn
THORN_CC="zig cc" python eval/phase3/check_followup.py target/release/thorn
python eval/phase3/test_review_tools.py
python eval/phase3/summarize.py
python bench/test_harness.py
python bench/tokens/report.py --check
python eval/phase3/probe_codegen.py /path/to/baseline/thorn target/release/thorn --cc gcc --cc "zig cc"
```

For the two compile-time counts, count calls to the two top-level suffix predicates in `operand_before` (old) or `OperandTail::of` (new), and count pointer comparisons inside `function` (old) or entries into that method (new). Emit a literal of distinct integers 0 through N−1, or F simple reachable one-argument functions called once each. Diagnostic counters are not part of the release compiler.

**Limits:** no native Windows/macOS run here, line/branch coverage guarantee, hostile-input security exercise, isolation claim, new model inference, or fresh timing run on the original machine. Archived arithmetic cannot reconstruct the exact historical binary (the source records a dirty tree). Private transcripts and the private advisory are outside this public review. CI on the eventual PR head and maintainer review still gate merging.
