# Thorn roadmap after Phase 6

Phases 1–6 and their status live in [AGENTS.md](../AGENTS.md#status). Phase 6 is ready, not started: [phase tracker #56](https://github.com/skylarryan212-maker/Thorn/issues/56), [long-session study #12](https://github.com/skylarryan212-maker/Thorn/issues/12). The [idea catalogue](idea-catalogue.md) is the routing index for all 62 proposals. Neither this roadmap nor that catalogue starts implementation or claims a result.

## How a phase earns its number

A phase delivers a capability people can use, an end-to-end flagship, evidence from a clean checkout, and an explicit scope and review decision. A code port, experiment, or benchmark alone is not a phase. Define the supported targets before implementation. Preserve existing checked semantics unless a separately reviewed language decision changes them. Review high-impact designs and record the actual build, run, and failure-path evidence.

The sequence below is proposed, not a release schedule. Later milestones can move when evidence, dependencies, or contributor interest justify it. Compiler performance continues under [#38](https://github.com/skylarryan212-maker/Thorn/issues/38), and does not acquire a new phase number for each optimization.

## Phase 7: Concurrent services

**Unlock:** Write safe multicore and networked services in Thorn, not just synchronous loopback demos.

**Implementation:** [Worker scopes](tasks.md) and [concurrent Pitwall](../examples/pitwall_pool) with a same-host nginx deployment. [Scope, measurements and review status](decisions/phase-7.md). This work is independent of the Phase 6 study.

- Define task ownership, data sharing, cancellation, shutdown, and bounded queues. Start with explicit concurrency; keep sequential programs predictable.
- Develop a supported service deployment path. Use an established external TLS terminator or library rather than inventing a cryptographic stack.
- **Flagship and done when:** Run a concurrent Pitwall-style service end to end. Demonstrate multiple clients, backpressure, cancellation and graceful shutdown, and useful diagnostics for failure cases. Publish throughput, tail latency and peak memory under a stated load. Document the deployment limits rather than making a blanket production-readiness claim.

**Depends on:** Phase 5 projects and native interfaces. Phase 6 findings can inform tooling; no experimental editing feature is a runtime prerequisite.

## Phase 8: User-facing applications and distribution

**Unlock:** Build and share apps with an actual UI, with documented dependency and deployment workflows.

- Start with a native desktop app through a supported GUI toolkit. Then add a browser target, for example WebAssembly plus a narrow browser API bridge, without assuming desktop and browser share all APIs.
- Support fetching versioned source packages with integrity checking, explicit lock updates, and an offline/vendor path. A hosted public registry is a separate service decision, not a condition for the compiler to build a shareable app. Keep native dependency execution outside the default path.
- **Flagship and done when:** Build and distribute a lap viewer with shared Thorn logic in the supported desktop and browser targets. A second person can install pinned dependencies, build both targets, and run them from clean instructions. Report artifact size, startup latency, portability, and what the toolkit still handles.

**Depends on:** Phase 5 projects, package locking and C interop; reuses Phase 7 where a service is needed. A desktop prototype can begin earlier without claiming the phase is complete.

## Phase 9: Predictable real-time and numerical software

**Unlock:** Run meaningful simulation and audio workloads with a testable hot-path allocation contract.

- Use typed contiguous buffers and suitable math/SIMD support; investigate explicit ownership and layout controls only where profiling justifies them.
- Define a scoped no-allocation guarantee and what external calls it covers. Measure allocation counts and over-budget behavior; don't promise hard deadlines on ordinary desktop OSes.
- **Flagship and done when:** Run a fixed-step simulation and a real-time audio processing example. Verify physics outputs against a reference and document tolerance where floating-point results differ. Report latency distribution, memory use and allocation counts in the marked hot regions.

**Depends on:** Phase 5 project support and measured compiler foundations. Concurrency is useful, but the hot path itself must be independently verifiable.

## Phase 10: Explicit accelerated compute

**Unlock:** Run a meaningful Thorn workload on a GPU through a supported backend, with an explicit CPU fallback.

- Specify buffer layout, ownership, transfers, synchronization, and numeric semantics. Start with explicit dispatch and a narrow kernel API. Automatic offload stays research.
- **Flagship and done when:** Run a particle or grid workload through both paths. Publish output agreement, device and host memory, end-to-end time including transfers, break-even size, and the behavior when the accelerator is unavailable.

**Depends on:** A stable numerical buffer model from Phase 9. Prototype backends can precede the final language design.

## Phase 11: Self-hosting and bootstrap

**Unlock:** Build and maintain Thorn's compiler in Thorn, with a reproducible bootstrap procedure.

- Port and benchmark the lexer as the first issue, then parser, diagnostics and checker/codegen pieces. Evaluate a hybrid compiler only if a port exposes an actual gap. The existing Rust compiler remains the bootstrap seed; this does not require abandoning C output or replacing the system linker.
- **Flagship and done when:** Starting from the pinned seed, a Thorn-built compiler builds the next compiler and the resulting compiler passes the same language, diagnostic and project suites on supported platforms. Verify repeat-build identity where the toolchain allows it and explain remaining differences.

**Depends on:** Enough project, test, diagnostic and performance support for compiler-scale work. The lexer pilot can start much earlier; neither GPU nor a GUI is a technical prerequisite.

## Phase 12: Constrained and freestanding targets

**Unlock:** Build useful Thorn programs that do not assume a desktop OS or a general-purpose heap.

- Define a supported bare-metal target and explicit memory and platform boundaries. Introduce low-level or unsafe primitives only after reviewing and documenting their contracts.
- **Flagship and done when:** Run a freestanding program in a repeatable emulator or on a supported board. Report binary size, peak stack and heap use, and verified behavior when resources are exhausted. OS components and inline assembly are possible extensions, not prerequisites for this first freestanding milestone.

**Depends on:** Clear resource contracts and a portable toolchain. Record hardware claims per target.

## Outside the phase gates

Roadmap gates are not promises of blanket Rust or JavaScript parity. [Bounded research](https://github.com/skylarryan212-maker/Thorn/issues/61) holds ideas such as general optimization search, automatic algorithm replacement, broader proof systems, and a direct native backend. A good experiment can change the roadmap later, but does not become a requirement just because it is listed.
