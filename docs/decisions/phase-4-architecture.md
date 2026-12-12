# Compiler architecture before the Phase 5 build tool

**Proposed direction for [#24](https://github.com/skylarryan212-maker/Thorn/issues/24) at
`f5b3050`.** Keep C as the shipping backend and keep whole-program checking. Add an opt-in
check for library exports now. Give the build tool an explicit module graph, then measure
which work can be reused after an edit. Defer a new backend and an independently linkable
module format until a prototype shows what they buy. This is a Codex design review for
maintainer discussion. A later [independent review](phase-4-architecture-review.md) assessed
the Phase 5 implementation and retained C and whole-program checking.

## Which costs would a backend change address?

The [38-task report](../../bench/report/phase4-run-time.md) gives Thorn/Rust geometric
mean ratios of 1.352 for time, 1.003 for peak runtime memory and 0.850 for building
with a warm runtime. The [build report](../../bench/report/phase4-build-time.md)
records the first-build penalty and some small programs slowing down. Neither report
measures the edit loop in a multi-file project.

I compared the frozen solutions with three separate [controls](data/phase4) on the pinned
inputs. All nine fixtures passed byte for byte in both versions. The following are counts
of logical operations on the large inputs, derived from their contents. They do not measure
CPU shares, allocations or speedup.

| Workload | Evidence | Consequence for the next experiment |
|---|---|---|
| [Spiral](data/phase4/spiral.th) | Repeated removal and rotation transposes 17,954,950 cells to output 90,000. The control walks the shrinking perimeter using flat token indexes as Rust does. | Compare the same traversal first. Rust borrows tokens and reserves output capacity, so allocation and parsing still differ. |
| [Shortest paths](data/phase4/shortest-path.th) | The frozen program finalizes distances on pop and caches by source. Rust and C++ track improvements on push and search per query. A replay of both policies gives 20 searches each, with 1,999,860 versus 797,838 heap entries including initial entries. Both reproduce every large answer. | Hold the push policy fixed when testing tuple representation. Otherwise a change in queue traffic can obscure the cost per tuple. |
| [Log analyzer](data/phase4/log-analyzer.th) | 200,000 lines produce 725,586 space-separated fields and 26,785 joins in the frozen source. The control finds the level boundary and slices the message only for errors. It also uses fixed lists for hours and levels. | Separate the split/join change from the counters in any timing experiment. Streaming avoids retaining the full input but still leaves the per-line split in the frozen program. |

Reproduce from the root with Python 3 and a release compiler. Use `thorn.exe` on Windows.
The script prints input hashes and checks both versions against the pinned outputs. The
Python queue replay includes the source cache only for the frozen algorithm.

```sh
python bench/prepare_large.py
cargo build --locked --release -p thorn
python docs/decisions/data/phase4/verify.py target/release/thorn
```

The control programs live outside the corpus. Keep their results separate from the 22-
and 38-task milestone counts. See the [follow-up profiles and paired timings](phase-4-architecture-review.md#what-the-three-workloads-actually-measure)
for the effects of later compiler work and the remaining source-level differences.

## The boundary to build first

1. Preserve source files and import edges from [the loader](../../compiler/src/modules.rs)
   before merging. Give each declaration a module path and a local identity. File offsets,
   numbered type IDs and the order in which function instances are discovered can change
   when another file changes. Keep them local to a compilation. Preserve original spans
   for diagnostics and initialize module values once, in dependency order.
2. For [#25](https://github.com/skylarryan212-maker/Thorn/issues/25), allow a v1 check
   to seed the existing checker with public functions whose argument types are all written,
   including zero-argument functions. Infer a missing return type normally. Use the last
   component of the qualified name for privacy. Report which public names still require
   call-site types. Never guess generic arguments or execute initializers. Keep ordinary
   checking and emission demand-driven. An application that compiles today stays valid.
3. Preserve inference for source dependencies. An independently compiled interface would
   need concrete parameter, return and field types, `&` modes, exported values, methods and
   the layouts of reachable types. Record derived signatures only when they are stable
   without client inference. Export generic bodies for specialization at the use site or
   rebuild them from source. A successful library check alone cannot establish binary
   compatibility.
4. Keep [global access analysis](../../compiler/src/check.rs) across the program.
   Direct calls, captures, callbacks and function values affect which global a call can
   read while an `&` argument is live. Before independent compilation, summarize transitive
   reads and indirect-call requirements per export and resolve them at link time. An unknown
   summary requires rechecking the combined program. Preserve the current diagnostic path.
   Likewise compute whole-program facts such as single-use stdin after assembly.
5. Test two independent clients with different generic specializations, a diamond import
   with a visible initializer, a changed record field and a callback that reads a global.
   Compare clean and incremental diagnostics, output, panic locations and exit status.
   Add no mandatory annotations or package syntax on the strength of this review.

## Build strategy

* First cache parsing by source content, language mode and compiler revision. Rebuild the
  import graph if a dependency changes or disappears. Recheck the whole graph until inferred
  exports and effect summaries are stable. A changed public signature, inline body, generic
  dependency, initialization order or global-read summary must invalidate its consumers.
* For a debug prototype compare whole-file C at `-O0 -g` against the current `-O2` path.
  Retain checked semantics and source locations. Record time to first diagnostic separately
  from time to a runnable binary. Keep `thorn check` free of C compiler work.
* Partition C by explicit generated definitions and references. Use the existing
  [two-file split](../../compiler/src/parts.rs) as a control. It moves some helpers after
  lowering and is independent of Thorn module boundaries. Compile ready objects with a
  bounded worker pool, link only after all succeed, and keep a whole-file fallback.
  Include generated content, target, compiler identity and version, flags, ABI and runtime
  text in object keys. Keep debug and release artifacts separate.
* Measure a cold first build, warm runtime with empty program cache, no change, a private
  body edit, a signature edit and a generic body edit. Record rebuilt units, median and tail
  wall time, peak memory of the build process tree and output equivalence. Run serial and
  bounded parallel builds in shuffled order on the same idle host. Count runtime RSS
  separately. The current scorecard cannot answer the incremental or build-memory questions.

## IR and backend decision

The current typed tree already resolves specializations. Keep it as the source of type and
span information. Prototype a per-function control-flow graph only where several passes need
the same dataflow facts. Start with scalar loops and explicit blocks for branch, return,
break, continue and error propagation. Put scalar temporaries in SSA with block arguments
at joins. Represent calls, checked arithmetic, indexing, writes and releases as ordered
operations carrying source spans. Keep aggregates as places first. Require a verifier for
types, dominating definitions and consistent block arguments. Round-trip through C with
optimizations off before attempting any new optimization. Unsupported functions stay on
the current emitter. The four cases in [#44](https://github.com/skylarryan212-maker/Thorn/pull/44)
are useful checks of operand order, nested expression state and literal handling.

| Candidate | Decision and evidence needed |
|---|---|
| Existing C | Reference for portability and semantics. Measure structured partitioning before changing the toolchain. |
| LLVM | Consider a release-only experiment if profiles still point to generated arithmetic or layout after matching algorithms. Include the cost of tooling, bindings, runtime ABI, source mapping and the compile step in the comparison. |
| Cranelift | Consider a debug-only object emitter if C compilation dominates the measured edit loop. Require the same checks, calls, source locations, linking and target coverage. Include object generation and linking in latency. |

Neither alternative was timed. Both would add integration work and require a dependency
decision. Compare each against the same C release or debug workload. Reject a prototype
that changes observable behavior. Bring measured tradeoffs back for review before committing
to a new IR, separate compilation or backend.
