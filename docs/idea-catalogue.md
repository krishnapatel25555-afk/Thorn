# Thorn idea catalogue

All 62 original ideas have a stable catalogue ID below. IDs in the first column are **not GitHub issue numbers**. This is a placement index, not a list of active assignments. A phase link gives the capability milestone; an issue link gives the implementation or research tracker. Where both appear, scope a concrete deliverable in the issue before coding. Research entries do not become phase gates without evidence and review.

Phase 6's existing baseline is tracked in [#56](https://github.com/skylarryan212-maker/Thorn/issues/56) and [#12](https://github.com/skylarryan212-maker/Thorn/issues/12). The two tooling prototypes below are separate treatments, not conditions for finishing that baseline. Measure correctness and total session tokens before treating a prototype as an AI-efficiency gain. See the [capability roadmap](roadmap.md) for the proposed Phase 7–12 sequence.

## Agent interface

| ID | Idea | Home | First useful scope |
| --- | --- | --- | --- |
| 1 | Semantic editing | Phase 6 experiment, [#58](https://github.com/skylarryan212-maker/Thorn/issues/58) | Preview a resolved rename, validate it, and compare with text edits before adding general structure editing. |
| 2 | Semantic compiler queries | Phase 6 experiment, [#57](https://github.com/skylarryan212-maker/Thorn/issues/57) | Expose bounded inspect, references and impact results against a known snapshot. |
| 3 | Automatic dependency analysis | Phase 6 experiment, [#57](https://github.com/skylarryan212-maker/Thorn/issues/57) | Report known dependents; explicitly mark dynamic or unresolved edges as incomplete. |
| 4 | Partial-program compilation | Tooling follow-ups, [#60](https://github.com/skylarryan212-maker/Thorn/issues/60) | Distinguish definite errors in incomplete input from missing context; never call a partial program valid. |
| 5 | Machine-readable diagnostics | Phase 6 experiment, [#57](https://github.com/skylarryan212-maker/Thorn/issues/57) | Extend existing JSON with exact locations and type facts instead of replacing the schema. |
| 6 | Semantic project maps | Phase 6 experiment, [#57](https://github.com/skylarryan212-maker/Thorn/issues/57) | Derive a queryable project map from compiler facts; do not dump a whole graph into prompts. |
| 7 | Transactional semantic edits | Tooling follow-ups, [#60](https://github.com/skylarryan212-maker/Thorn/issues/60) | After idea 1, preview and validate related edits against one snapshot; no implicit commit. |
| 8 | Concurrent agent editing | Tooling follow-ups, [#60](https://github.com/skylarryan212-maker/Thorn/issues/60) | Start with Git worktrees and claim tracking. Add semantic conflict reporting only for demonstrated gaps. |
| 9 | Standard AI development protocol | Phase 6 experiment, [#57](https://github.com/skylarryan212-maker/Thorn/issues/57) | Use one query engine through CLI first, LSP or MCP adapters when justified. |

## Correctness and constraints

| ID | Idea | Home | First useful scope |
| --- | --- | --- | --- |
| 10 | Explicit effect constraints | [Phase 7](roadmap.md#phase-7-concurrent-services), [Phase 9](roadmap.md#phase-9-predictable-real-time-and-numerical-software) | Start with one checkable effect; review calls and external boundaries rather than trusting annotations. |
| 11 | Resource constraints | [Phase 9](roadmap.md#phase-9-predictable-real-time-and-numerical-software), [Phase 12](roadmap.md#phase-12-constrained-and-freestanding-targets); Research, [#61](https://github.com/skylarryan212-maker/Thorn/issues/61) | Prototype practical memory/stack limits. Hard elapsed-time budgets are research. |
| 12 | Compile-time invariants | Research, [#61](https://github.com/skylarryan212-maker/Thorn/issues/61) | Pick a property a checker can actually establish. Do not promise general proof of arbitrary programs. |
| 13 | Property-based testing | Compiler quality, [#59](https://github.com/skylarryan212-maker/Thorn/issues/59) | Test stated properties with pinned input generators and an independent oracle where practical. |
| 14 | Automatic fuzz testing | Compiler quality, [#59](https://github.com/skylarryan212-maker/Thorn/issues/59) | Exercise valid compiler behavior and ordinary edge cases; retain reproducible seeds. |
| 15 | Differential testing | Compiler quality, [#59](https://github.com/skylarryan212-maker/Thorn/issues/59) | Compare checked vs. optimized behavior or independent implementations. |
| 16 | Counterexample minimization | Compiler quality, [#59](https://github.com/skylarryan212-maker/Thorn/issues/59) | Shrink failures while retaining the original failure predicate and oracle. |
| 17 | Regression detection | Tooling follow-ups, [#60](https://github.com/skylarryan212-maker/Thorn/issues/60) | Pair with idea 43: select likely tests without weakening full CI. |
| 18 | Stronger static guarantees | [Phase 7](roadmap.md#phase-7-concurrent-services), [Phase 9](roadmap.md#phase-9-predictable-real-time-and-numerical-software), [Phase 12](roadmap.md#phase-12-constrained-and-freestanding-targets) | Open a scoped issue per enforceable guarantee. Broader proof experiments live in the research tracker. |
| 19 | Deterministic replay | [Phase 7](roadmap.md#phase-7-concurrent-services) | Start with reproducible test schedules. Full OS or external I/O replay is not a phase gate. |

## Compiler performance

| ID | Idea | Home | First useful scope |
| --- | --- | --- | --- |
| 20 | Automatic algorithm replacement | Research, [#61](https://github.com/skylarryan212-maker/Thorn/issues/61) | Try a narrow recognized pattern with equivalence reasoning and a checked fallback. |
| 21 | Memory-layout optimization | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Choose a measured locality or memory-footprint problem and evaluate small and large inputs. |
| 22 | Allocation elimination | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Target profiled temporary allocations; use the existing storage only with justified lifetime and ownership. |
| 23 | Copy elimination | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Avoid copies only when aliases and observers cannot distinguish the change. |
| 24 | SIMD | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38); [Phase 9](roadmap.md#phase-9-predictable-real-time-and-numerical-software) | Make ordinary loops vectorizable through the C toolchain first. Keep exact arithmetic rules. |
| 25 | Automatic parallelization | Research, [#61](https://github.com/skylarryan212-maker/Thorn/issues/61); follows [Phase 7](roadmap.md#phase-7-concurrent-services) | Only after explicit concurrency; start with independent pure work and check overhead. |
| 26 | Cache locality | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Group with idea 21 when layout causes the misses. Compare process time and memory, not counters alone. |
| 27 | Inlining decisions | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Investigate actual hot paths and regressions, including code size and compile cost. |
| 28 | Loop optimizations | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Track named loop opportunities and prove behavior on guard and fallback paths. |
| 29 | Profile-guided optimization | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Use a scoped existing-toolchain experiment with separate training and held-out workloads. |
| 30 | Automatic implementation benchmarking | Research, [#61](https://github.com/skylarryan212-maker/Thorn/issues/61) | Compare bounded alternatives and don't select a default on one workload. |
| 31 | Compile-time computation | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Start with safe constant evaluation. User-programmable compile-time execution needs separate design. |
| 32 | Automatic GPU offload | Research, [#61](https://github.com/skylarryan212-maker/Thorn/issues/61); follows [Phase 10](roadmap.md#phase-10-explicit-accelerated-compute) | Land explicit dispatch first. Include transfer overhead and CPU fallback. |
| 33 | Specialization | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Target a measured workload; report compile cost and generated code size as well as runtime. |
| 34 | Redundant computation elimination | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Start with repeated work proven free of relevant side effects. |
| 35 | Bounds-check optimization | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Extend narrow proofs against a checked baseline, including edge cases. |
| 36 | Memory-access optimization | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Group with layout or loop tickets when they fix the same measured bottleneck. |
| 37 | Instruction selection | Architecture, [#24](https://github.com/skylarryan212-maker/Thorn/issues/24) | Leave it to GCC/Clang for now. Revisit only for a measured backend gap. |

## Tooling and ecosystem

| ID | Idea | Home | First useful scope |
| --- | --- | --- | --- |
| 38 | Machine-readable API definitions | Phase 6 experiment, [#57](https://github.com/skylarryan212-maker/Thorn/issues/57) | Expose the actual installed signatures, types and versioned declarations. |
| 39 | Dependency introspection | Phase 6 experiment, [#57](https://github.com/skylarryan212-maker/Thorn/issues/57) | Read exact dependency versions and pins from project metadata, not model memory. |
| 40 | Automatic API migration | Tooling follow-ups, [#60](https://github.com/skylarryan212-maker/Thorn/issues/60) | After safe edits, try one version transition with previews, validation and diagnostics. |
| 41 | Incremental project indexing | Tooling follow-ups, [#60](https://github.com/skylarryan212-maker/Thorn/issues/60) | Measure repeated editor query work first; keep invalidation separate from native builds. |
| 42 | Incremental compilation | Architecture, [#24](https://github.com/skylarryan212-maker/Thorn/issues/24) | Measure warm edits against a clean whole-program build. Cache invalidation must preserve behavior. |
| 43 | Incremental testing | Tooling follow-ups, [#60](https://github.com/skylarryan212-maker/Thorn/issues/60) | Same scope as idea 17: measure safe test selection while keeping the full CI gate. |
| 44 | AI-oriented execution tracing | Tooling follow-ups, [#60](https://github.com/skylarryan212-maker/Thorn/issues/60) | Start with bounded opt-in traces mapped back to source. |
| 45 | Automatic debugging assistance | Tooling follow-ups, [#60](https://github.com/skylarryan212-maker/Thorn/issues/60) | Build on small minimized examples and targeted traces, not general automatic repair. |
| 46 | Multi-agent project coordination | Tooling follow-ups, [#60](https://github.com/skylarryan212-maker/Thorn/issues/60) | Same area as idea 8. Track ownership and dependencies in GitHub before inventing a coordination protocol. |

## Runtime and hardware

| ID | Idea | Home | First useful scope |
| --- | --- | --- | --- |
| 47 | Multiple levels of hardware abstraction | [Phase 9](roadmap.md#phase-9-predictable-real-time-and-numerical-software), [Phase 10](roadmap.md#phase-10-explicit-accelerated-compute), [Phase 12](roadmap.md#phase-12-constrained-and-freestanding-targets) | Expose low-level controls when a real flagship requires them; keep the safe default. |
| 48 | Zero-allocation regions | [Phase 9](roadmap.md#phase-9-predictable-real-time-and-numerical-software) | Prove a scoped region cannot allocate; reject unverified external calls rather than promising hard deadlines. |
| 49 | Explicit memory budgets | [Phase 9](roadmap.md#phase-9-predictable-real-time-and-numerical-software), [Phase 12](roadmap.md#phase-12-constrained-and-freestanding-targets); Research, [#61](https://github.com/skylarryan212-maker/Thorn/issues/61) | Start with a measured allocator/arena cap and defined exhaustion behavior. |
| 50 | Deterministic memory behavior | [Phase 9](roadmap.md#phase-9-predictable-real-time-and-numerical-software) | Define what is predictable for a real-time execution mode, not for arbitrary libraries and platforms. |
| 51 | Compact data representations | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Pair with idea 21 and measure packing overhead, peak memory and correctness. |
| 52 | Specialized runtime representations | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Pair with idea 33 and verify widening or fallback preserves behavior. |
| 53 | Minimal runtime overhead | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Standing goal; create tickets from measured startup, allocation or binary-size costs. |
| 54 | Native machine-code backend | Architecture, [#24](https://github.com/skylarryan212-maker/Thorn/issues/24); Research, [#61](https://github.com/skylarryan212-maker/Thorn/issues/61) | Keep C unless a comparable pilot makes an evidence-backed case for another backend. |

## Compiler evolution

| ID | Idea | Home | First useful scope |
| --- | --- | --- | --- |
| 55 | Self-hosting compiler | [Phase 11](roadmap.md#phase-11-self-hosting-and-bootstrap) | Port the lexer first, then build toward a compiler large enough to maintain itself. |
| 56 | Compiler bootstrapping | [Phase 11](roadmap.md#phase-11-self-hosting-and-bootstrap) | Use a pinned seed and verify the self-built compiler can build the next compiler and pass the same tests. |
| 57 | Rust-versus-Thorn compiler benchmarks | [Phase 11](roadmap.md#phase-11-self-hosting-and-bootstrap) | Benchmark equivalent lexer components first. Report results separately from the bootstrap gate. |
| 58 | Hybrid compiler architecture | [Phase 11](roadmap.md#phase-11-self-hosting-and-bootstrap) | Choose after the port and measurements; retaining a specific Rust component is an option, not a requirement. |
| 59 | Compiler optimization verification | Compiler quality, [#59](https://github.com/skylarryan212-maker/Thorn/issues/59); Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Standing review rule: justify equivalence; exercise optimized and checked paths with deterministic regressions. |
| 60 | Automated compiler optimization search | Research, [#61](https://github.com/skylarryan212-maker/Thorn/issues/61) | Share the bounded experimental setup with idea 30, including held-out workloads and resource tradeoffs. |
| 61 | Compiler performance profiling | Continuous Phase 4, [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) | Standing measurement practice: split Thorn frontend, C compile and link costs. |
| 62 | Reproducible builds | Tooling follow-ups, [#60](https://github.com/skylarryan212-maker/Thorn/issues/60); [Phase 11](roadmap.md#phase-11-self-hosting-and-bootstrap) | Pin inputs and toolchains; check repeat builds per platform and document known differences. |

