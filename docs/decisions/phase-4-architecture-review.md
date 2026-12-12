# Thorn compiler architecture: independent checkpoint

**Decision for [#24](https://github.com/skylarryan212-maker/Thorn/issues/24): keep C and whole-program checking.** Spend the next build-speed experiment on an **opt-in, separately keyed development profile**, not on a new backend. The second opportunity is eliminating redundant work on native projects when their inputs can be proven unchanged. This review does not switch defaults, replace the emitter, change the benchmark corpus, or open the separate agent study.

I checked [the #45 proposal](phase-4-architecture.md) against [main at `5b7c26c`](https://github.com/skylarryan212-maker/Thorn/tree/5b7c26c3a006044eb728f9a1cd16f23eb1cc3f8b) after [Phase 5](phase-5.md) and [#64](phase-4-followup-review.md). Independent engineering review by GPT‑6.3 Astra at max, not a Fable review. The named Fable checkpoint before actually adopting separate compilation is not waived. The earlier pilot was background, not a blind experiment. This is a decision **not** to begin separate compilation now, not advance approval to adopt it later.

[Reproduction guide](data/phase4-review/README.md) · [Summary](data/phase4-review/summary.json) · [Exact PR revisions](data/phase4-review/refs.json)

## Decisions

| Option | Disposition and what would change it |
|---|---|
| C and whole-program checking | **Keep.** [Source loading](../../compiler/src/modules.rs) merges reachable modules in dependency order; the [checker](../../compiler/src/check.rs) instantiates and solves before lowering. The measured check costs milliseconds. Neither a faster checker nor replacing C explains the large algorithm differences below. |
| Staged optimization IR | **Defer.** Revisit when more than one optimization needs the same missing control-flow facts or the same fallback dominates a measured workload. Pilot one scalar function at a time with typed block parameters at joins, explicit ordering for calls, checked operations and releases, source locations and a verifier for types, dominance and edges. Compare unoptimized round trips through C first. Keep aggregates as places and fall back for unsupported cases. |
| Incremental parsing and checking | **Defer.** Only prototype if larger real projects or repeated editor checks put parsing or inference on the critical path. Start with content-keyed parsed files and a rebuilt import graph; retain complete checking until effect and specialization dependencies are stable. |
| Incremental native builds | **Keep exact existing hits; defer finer reuse.** First instrument native dependency capture. Consider object reuse only if the same expensive native compile inputs recur and clean parity survives header, ABI, flag and toolchain edits. An unchanged Thorn source alone is insufficient. No change to cache eviction. |
| Separate compilation | **Reject for now.** The opt-in [library checker](../../compiler/src/check.rs) added by [#46](https://github.com/skylarryan212-maker/Thorn/pull/46) checks concrete public parameter lists, not a stable binary interface. Revisit if real cross-package reuse survives profiling and the interface, generic and effect rules below are implemented and independently reviewed. |
| Parallel builds | **Retain the bounded two-file path for eligible Unix builds.** It beat serial execution of those same units on Laps. Both units are emitted after complete checking; they are not Thorn modules. Do not add a worker pool until there are more independent units with proven byte and memory costs, a bounded scheduler and a safe whole-file fallback. |
| Fast development builds | **Adopt as the next isolated experiment, not a shipped flag.** GCC `-O0 -g` reduced edit-to-binary times on both projects. It still points a debugger at generated C. Test behavior, error locations, artifact separation, binary size, runtime and all three supported CI platforms before offering it. |
| Direct LLVM, Cranelift, Clang PCH | **Defer.** The earlier two-program LLVM pilot in [#24](https://github.com/skylarryan212-maker/Thorn/issues/24) did not establish a runtime win. Revisit LLVM after attribution to specific code generation or layout; Cranelift after testing a cheaper C development profile. Profile Clang's own header cost on larger edits before adding a Clang cache; GCC already caches its runtime header on eligible builds. No new comparison of those backends here. |

## Invalidation contract before extending reuse

- **Imports and identity:** retain the [source snapshot and import edges](../../compiler/src/diag.rs), entry point, language mode, normalized manifests, [transitive package pins](../../compiler/src/project/packages.rs), compiler revision, source text and editor overlays. Rebuild the dependency graph on additions, removals, renamed or redirected imports and changes in resolution order. Stable identities require package, module and local declaration identity, not offsets, numbered types or discovery order. Run shared initializers once in dependency order.
- **Types and effects:** invalidate consumers on inferred as well as explicit API changes, reachable record layouts, methods, values, parameter ownership or `&` modes, inline bodies and generic bodies or concrete arguments. Rebuild affected specializations in every client. Summarize transitive global reads including escaping closures, indirect calls, callbacks and initializers. Unknown effects force whole-program analysis. Recheck v1 global borrows and [whole-program stdin and constant assumptions](../../compiler/src/codegen/mod.rs) after assembly.
- **Diagnostics:** preserve file identity, spans, first diagnostic and JSON codes, panic lines, stdout, stderr and process status. A failed build must never publish a new artifact. Compare warm and clean builds, including invalid edits and corrections, before trusting a cache hit.
- **Native inputs:** in addition to emitted C and [current driver keys](../../compiler/src/driver.rs), a future reusable unit must pin compiler identity/version and target, compiler and linker flags, profile, ABI declarations, runtime text, source and transitive headers, include search order, macros, native libraries and relevant environment. Unknown or changed inputs require fresh work, including on host/bridge imports. Never cross the platform's private-workspace boundary for a shortcut; publish successfully linked artifacts atomically.

## Edit loop

Linux x86-64 VM, nine visible CPUs (EPYC 9V74), Rust 1.92.0, GCC/G++ 14.2, GNU ld 2.44. The compiler itself was a release build. These are CLI **application build** medians in milliseconds, seven shuffled blocks per mode. Source edits, separate `thorn check` calls and executable validation were outside the build clock. “First” means empty Thorn caches, not a reboot.

| Project and mode | First | Runtime warm, fresh program | No change | Private leaf | Invalid API¹ | API + caller |
|---|---:|---:|---:|---:|---:|---:|
| [Laps](../../examples/laps), default | 1,228 | 486 | 2.92 | 500 | 2.04 | 502 |
| Laps, same split serialized | 1,457 | 717 | 3.33 | 695 | 2.00 | 700 |
| Laps, experimental `-O0 -g` | 506 | 232 | 3.72 | 235 | 2.11 | 231 |
| [Pitwall](../../examples/pitwall), default | 1,715 | 1,712² | 1,770 | 1,778 | 2.30 | 1,751 |
| Pitwall, experimental `-O0 -g` | 499 | 491² | 528 | 511 | 2.33 | 503 |

¹ The public function gained an argument before the caller changed. Failure was expected; no executable was used. API + caller adds the repaired caller on top of the leaf edit. ² The same cache preparation was attempted; the host path intentionally has no reusable runtime. A separate four-module diamond built in 818 ms, then 57 ms after an int/string generic body edit, and rejected a broken body in 1.18 ms. Both clients changed and the shared initializer ran once.

**Why the timing changes.** On Laps, the [driver](../../compiler/src/driver.rs) reuses the runtime object and GCC header on Unix. It can reuse a complete executable if the emitted C and configuration match. After a source edit the [splitter](../../compiler/src/parts.rs) still recompiles both eligible units. Pitwall imports the OS adapter; the [project path](../../compiler/src/project.rs) intentionally regenerates and links a complete fresh build including host C, even when no Thorn source changed. Phase 5 explicitly trades latency for correctness when external inputs can change. Do not extrapolate Unix hits to Windows.

Three *separate* instrumented repeats per app traced compiler invocations. Times are medians in ms; compiler and assembler include the union of concurrent intervals. “Other” is time outside GCC (Thorn, startup, wrapper and file work), not time spent solely checking. Components omit GCC driver overhead and need not sum to the median trace total. Checks in the primary runs were 2.12–2.41 ms for Laps and 2.44–3.29 ms for Pitwall across the six scenarios.

| Release case | Compile + assemble | Link | Other | Trace total | Largest process / sampled tree, MiB³ |
|---|---:|---:|---:|---:|---:|
| Laps first | 1,158 | 17 | 12 | 1,200 | 39.0 / 65.8 |
| Laps warm | 457 | 16 | 6 | 484 | 38.9 / 65.3 |
| Laps unchanged | 0 | 0 | 3 | 3 | 3.8 / — |
| Laps leaf | 453 | 16 | 5 | 479 | 39.0 / 65.9 |
| Laps API + caller | 441 | 16 | 6 | 468 | 38.9 / 66.6 |
| Pitwall first | 1,766 | 14 | 6 | 1,792 | 72.6 / 78.2 |
| Pitwall warm attempt | 1,654 | 16 | 7 | 1,685 | 72.6 / 78.2 |
| Pitwall unchanged | 1,766 | 17 | 6 | 1,799 | 72.6 / 78.2 |
| Pitwall leaf | 1,749 | 15 | 6 | 1,775 | 72.6 / 78.3 |
| Pitwall API + caller | 1,690 | 16 | 6 | 1,718 | 72.8 / 78.4 |

³ Three further runs per case sampled the process group at ~2 ms intervals. RSS sums can double-count shared pages and miss short peaks; a dash means the build was too brief. These figures are **not** the runtime memory of a Thorn program.

- Laps' first build spent ~641 ms compiling the runtime and ~75 ms precompiling its GCC header. On a leaf edit, the helper driver (~206 ms) overlaps the program driver (~456 ms). Serializing those units was slower in all seven blocks. A cached helper alone would not remove that entire interval.
- In Pitwall's unchanged case the generated program alone cost ~1,557 ms in cc1; the host adapter cost ~138 ms. Caching only the host object would leave most of the wait. First measure dependency fingerprints for both inputs, without accepting hits on uncertain inputs.
- The development probe beat release on all seven leaf edits in each app; paired median time ratios were 0.491 (Laps) and 0.288 (Pitwall). It **lost** on all seven Laps no-ops (3.72 vs 2.92 ms). No claim about development binary runtime or a new user-visible option.

## What the three workloads actually measure

Median elapsed ms / peak runtime KiB on large inputs across 13 randomized blocks. The reference-language builds use the repository scorecard flags; Thorn uses its default release path, except for the explicitly labeled disabled view. Matched sources are the separate [#45 controls](data/phase4/), not new official solutions. “Matched” addresses traversal, queue policy or parsing and counters, not identical storage, libraries or generated instructions.

| Workload | Frozen Thorn | Matched Thorn | Rust | C++ |
|---|---:|---:|---:|---:|
| Spiral | 7.66 / 8,956 | 7.92 / 8,444 | 4.76 / 4,680 | 9.82 / 3,512 |
| Shortest Path | 231.32 / 13,548 | 106.46 / 10,220 | 107.00 / 9,032 | 133.16 / 8,348 |
| Log Analyzer | 11.65 / 640 | 16.36 / 640 | 15.08 / 8,276 | 12.78 / 1,664 |

Attribution uses nine stage-timed runs per single-file generated-C variant and separate unoptimized GCC coverage counts. These are **not** the same builds as the release table. Do not subtract one table from the other.

**Spiral.** The source describes 17,954,950 transposed cells, but [Krishna's #42](https://github.com/skylarryan212-maker/Thorn/pull/42) already turns this rectangular case into a view. The native count was 90,000 output-cell writes and **zero** transpose calls, versus 599 calls with the existing view disabled. The same source took 71.90 ms with the view disabled (paired factor 9.38). In the stage probe, walking the grid fell from 63.77 to 1.01 ms; splitting the input took 2.84 ms, including 89,544 `rt_piece` calls in the separate count, and writing/finishing took 1.51 ms. The perimeter control beat the frozen source in only 6/13 blocks (paired ratio 1.002). Do not chase another rotation rewrite. Evaluate borrowed token storage under [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) with the text work coordinated in #10.

**Shortest Path.** [Krishna's #43](https://github.com/skylarryan212-maker/Thorn/pull/43) already uses a packed heap on both paths. Both versions ran 20 searches. The independent replay and the generated-code counts agree: 1,999,860 pushes and pops each in the frozen version versus 797,838 each when only better tentative distances enter the queue. With the source cache retained, the improved algorithm alone took **103.94 ms / 13,164 KiB**. Removing only the cache took **241.35 ms / 10,608 KiB**. This input has no source-reuse advantage. Search plus answer output fell from 230.28 to 94.45 ms in the separate probe; reading, parsing and graph setup were ~10 ms in either. Matching Rust's median to within 1 ms here is not a compiler win or a claim of parity. Keep both controls; no competing heap change.

**Log Analyzer.** [Krishna's #47](https://github.com/skylarryan212-maker/Thorn/pull/47) avoids materializing the closed prefix split and [#49](https://github.com/skylarryan212-maker/Thorn/pull/49) borrows spans for map updates. The apparent 725,586 fields and 26,785 joins are source-level work, not the cost of the optimized binary. The frozen program executed 426,785 span updates and just 36 `rt_piece` calls. Changing only the message parser cost 17.95 ms; changing only the counters cost 13.50 ms, with 640 KiB peak for both. The combined rewrite lost all 13 blocks. In the stage probe the scan was 10.11 vs 13.21 ms, with the tail under 0.04 ms. Coverage counted 323 vs 627,065 `rt_alloc` calls (runtime entry points, not system allocations). This is an interaction between source idiom and code generation, not proof that maps are generally faster or a per-PR speedup.

## Verification and limits

- Verified 44 pinned files, 51/51 fixture runs (17 variants × 3), 221/221 large release executions, 63/63 stage probes and seven coverage executions against frozen output. None changed a milestone score.
- All 15 warm/clean pairs agreed, including byte-identical diagnostics and status for invalid API and generic edits. Seven build blocks checked 231 build/check pairs, including intentional failures, plus separate timing traces and memory runs. All 14 release project integration tests passed, including transitive pins, diamond initialization, callbacks reading globals, changed record fields, panic locations, native header edits and local HTTP. No new correctness mismatch was observed in scope.
- This is one Linux VM, two small real projects, one synthetic graph and three workloads, **not** a full 38-program rerun, Windows/macOS validation, a new CI gate or a large-project study. The scheduler and page cache are not controlled; individual results varied (e.g. Laps leaf 471–549 ms, Pitwall leaf 1,690–1,858 ms). No outliers were removed. The summary includes ranges and paired results.

## Two proposed follow-ups, in order

1. **Prototype an opt-in development build profile.** Keep normal release output and `thorn check` unchanged. Separate artifacts by profile, test alternating profiles and failed edits, and compare full sequences on Laps, Pitwall and a bridge project. Report wall time, peak build memory, binary size, application runtime and diagnostics across Linux, macOS and Windows. A faster compile is not a faster application.
2. **Measure complete native build fingerprints without reusing outputs.** Keep building fresh. Record whether a candidate key covering the native inputs above could have skipped each expensive unit. Compare no-op, generated-program edits, transitive header edits, ABI edits, changed compiler or flags and native library changes. Report key cost, predicted saved time and mismatches against clean results. Do not enable cache hits in this experiment. This is separate from [#39](https://github.com/skylarryan212-maker/Thorn/issues/39).
