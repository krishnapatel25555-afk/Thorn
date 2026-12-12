# Reproduce the architecture checkpoint

The scope is [Thorn #24](https://github.com/skylarryan212-maker/Thorn/issues/24), not a release scorecard. Use a **clean checkout at the measured revision**; the scripts never change tracked source. Only run builds of code you trust. The examples and the local HTTP tests use synthetic data and 127.0.0.1.

## Linux commands

Requirements: Git, Rust/Cargo 1.92, Python 3.12, GNU binutils, GCC/G++ 14 and matching gcov, Linux /proc, a private writable directory on an executable filesystem with no whitespace in its name. The final runner adds archival copies of the four generated controls and fresh-directory guards. These do not alter the builds or measured commands. No contribution branch or global cache is needed. The standard fixture preparation verifies the repository manifest and downloads the public pinned archive if necessary.

Set `HERE` to the absolute directory containing these scripts, outside the clean checkout. The interpreter must have assertions enabled. The repository keeps the runner and compact summary. Full historical receipts are retained separately by the maintainer. Generate new receipts into a fresh directory.

```sh
set -eu
HERE="$PWD"
LAB=$(mktemp -d)
git clone https://github.com/skylarryan212-maker/Thorn.git "$LAB/Thorn"
cd "$LAB/Thorn"
git checkout --detach 5b7c26c3a006044eb728f9a1cd16f23eb1cc3f8b
cargo build --locked --offline --release -p thorn
python3 bench/prepare_large.py
THORN_CACHE="$LAB/project-test-cache" THORN_CC=gcc \
  cargo test --release --locked --offline -p thorn --test projects -- --test-threads=2
for stage in prepare verify runtime edits trace; do
  python3 "$HERE/review.py" "$LAB/Thorn" "$stage" \
    --work "$LAB/work" --out "$LAB/raw" --lock "$LAB/timing.lock"
done
python3 "$HERE/summarize.py" "$LAB/Thorn" "$LAB/raw" > "$LAB/summary.json"
```

If you have the archived receipts, put them in `receipts/` next to the scripts and run `python3 "$HERE/summarize.py" "$LAB/Thorn" "$HERE/receipts" > "$LAB/check.json"`, then `cmp "$LAB/check.json" "$HERE/summary.json"`. This validates all 44 pinned files, all 17 source hashes and all 51 fixture hashes, all measured output hashes, the recorded checks and project results, the timing block sizes and core coverage counts, and recomputes the reported medians. It does not independently establish the truth of the clocks or recreate machine-dependent executable hashes. For a rerun, use a quiet host and a common lock with any other timing jobs. Wall time and memory need not reproduce exactly.

## What each stage does

* **prepare** checks the pin, hashes all 44 large files, calibrates a small fork/wait4 helper, compiles the three unmodified pairs and reference solutions, adds the controls below, checks the three fixtures per variant, and runs the existing independent operation-count replay. `machine.json`, `programs.jsonl`, `fixtures.jsonl` and `replay.log` record the inputs. Source and executable paths use placeholders. `$WORK/src` controls are created by `variants()` in the runner and archived under `controls/` in the receipts. The release compiler and the separately checked-in project integration test log are historical run receipts; the scripts do not recompile the compiler.
* **verify** creates separate full-C profiles of frozen and matched programs plus Spiral's disabled view. GCC `-O0 --coverage` supplies counts in `profiles/` for the generated translation unit only, never timings. The `-O2` timed copies in `probes.jsonl` have stage timestamps in generated C, **not** edited Thorn sources. It then runs `thorn check --diagnostic-format=json` and `thorn build` in fresh project copies after edits, moving the old target aside and repeating with clean caches at the same path. It compares exact stdout, stderr and status in both paths, and checks output against an independent oracle. Captured path strings are normalized after comparison. HTTP status, media type, length and body are checked for two good and two bad routes. See `clean.jsonl`.
* **runtime** runs 13 randomized, measured blocks (all retained) of the 17 already-built binaries on large inputs. A small native parent starts the monotonic clock before fork, stops after wait4 and includes launch, input, writing to a pipe read by Python, and exit. Output checking happens afterward. Nine further randomized blocks time broad stages within each of seven monolithic profile builds. These stage times cannot be subtracted from release timings: translation-unit layout, inlining, clock probes and startup/exit differ. See `runtime.jsonl` and `native.jsonl`.
* **edits** runs seven blocks in shuffled project/mode order. Within a trial the chronology is fixed: empty project and runtime caches, preserve only the runtime, unchanged build, private body edit, changed exported function with now-invalid caller, caller repaired. Each invokes a separate JSON check before the build; neither source writes nor that check nor app validation count towards build time. This is **not** a cold boot or a test of OS disk-cache eviction. The small diamond instead changes one generic called by int and string clients and then breaks it. The serial counterfactual locks the same two GCC invocations one after the other; it does not suppress the split. The development probe replaces only `-O2` with `-O0 -g` in GCC invocations behind the normal CLI, including runtime and host; it is not a new Thorn flag. See `edits.jsonl`.
* **trace** repeats both real app sequences three times with GCC's `-wrapper`, separately from primary timings. It records intervals for the top GCC drivers and cc1, as and collect2 invocations; driver intervals can overlap, so the summary uses interval unions. Outside-GCC time includes Thorn, I/O, startup and wrapper overhead, not a pure compiler-function measurement. Raw `unit` values are filename hints only; a cc1 output filename may obscure its input. The summary uses the outer driver labels for concurrent Laps units, the runtime → version → header sequence in `driver.rs` for the two initial compiler launches and GCC’s serial input order (program.c, host.c) for the native build. The independent `memory.jsonl` runs sample RSS of only the benchmark's process group about every 2 ms. A sum can count shared pages twice and miss short peaks. Use the separately measured largest-process value for fast no-op and error paths. Memory sampling is never used for elapsed-time claims. See `trace.jsonl`.
* `load.jsonl` records preflight host activity, block averages (including the measured task), and CPU steal. Busy-host preflights wait or fail. The machine was virtualized; the lock only excludes coordinated timing jobs. No outlier filtering, no target speed, no absolute cross-host comparisons. Each summary row uses a median; ranges are observed min–max, not confidence intervals.

## Read these controls correctly

* Spiral uses the exact frozen source and the compiler's existing `THORN_NO_RECT_VIEW` control flag, then the separate perimeter implementation. This toggles a current path, not the entire historical PR.
* Shortest Path changes queue insertion policy and source caching independently. The paired Rust/C++ solutions preserve their own parsing and representations. Distinct sources in this fixture do not test a repeated-source advantage.
* Log Analyzer changes fixed counters and message parsing independently. Both are **source edits** that can affect which compiler recognition patterns apply. `rt_alloc` counts are calls into Thorn's runtime allocator, not calls to system malloc or bytes allocated.
* Test order inside a project is fixed; the valid new signature follows the leaf change and brief expected failure. Both its caller and its callee differ from baseline. Laps adds 7 ms inside `_row` and then adds a filename prefix to the public report API. Pitwall adds 7 ms to an accepted lap and then introduces a status string argument via a wrapper compatible with the callback type. The synthetic diamond preserves exactly one visible shared initialization. No frozen benchmark source, expected output, installed toolchain or production compiler code is changed.
