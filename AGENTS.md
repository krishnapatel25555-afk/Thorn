# Working on Thorn

This is the handoff file for anyone who works on Thorn, AI agent or person. It covers what the project is for, what exists, how we work and what to do next. Read all of it before changing anything. Then read [spec/thorn.md](spec/thorn.md), the whole language in about 3,800 tokens, and [docs/decisions/](docs/decisions), which records why the language is the way it is.

**Keep this file true.** When you finish a roadmap item, change a rule or learn something the next person needs, update this file in the same pull request. Tick the item's box and link the evidence. At phase closeout, reconcile the roadmap, report, and tracking issue; record deferred work separately and clear stale claim labels.

## Status

| Phase | Goal | Status |
|---|---|---|
| 1. First working Thorn | Compiler, benchmark corpus, token and speed evidence | **Done**, merged 2026-12-09 |
| 2. Can models write Thorn? | Measure tokens per correct finished task on held-out work | **Done in the revised Sol-only scope**, [report](bench/report/agent-eval.md) |
| 3. Semantics v1 | Memory model, types, errors and modules for the whole roadmap | **Done behind `--v1`**, [decisions](docs/decisions/phase-3.md), [reviewed](docs/decisions/phase-3.md#review); the bugs a partial max-effort review left open were fixed in [#22](https://github.com/skylarryan212-maker/Thorn/pull/22), and [#23](https://github.com/skylarryan212-maker/Thorn/pull/23) finished its checklist ([follow-up](docs/decisions/phase-3-followup-review.md)) |
| 4. Compiler v1 | Optimizing middle end, backend choice, Rust-level speed | **Ongoing, no longer the priority** (since 2026-12-11): continuous work listed in [#38](https://github.com/skylarryan212-maker/Thorn/issues/38). 12 of 22 tasks at or below C++ in time and peak memory ([report](bench/report/phase4-cpp-parity.md), [#30](https://github.com/skylarryan212-maker/Thorn/pull/30)), and 11 of 22 at or below Rust, with six larger tasks and build times added ([report](bench/report/phase4-rust-parity.md), [#33](https://github.com/skylarryan212-maker/Thorn/pull/33)); builds at or below C++ on 38 of 38 tasks and Rust on 27 of 38, with ten more tasks ([report](bench/report/phase4-build-time.md), [#36](https://github.com/skylarryan212-maker/Thorn/pull/36)); run time 1.35× Rust's over the 38 tasks (from 1.45×) and 12 tasks at or below Rust in time and memory ([report](bench/report/phase4-run-time.md), [#37](https://github.com/skylarryan212-maker/Thorn/pull/37)); [architecture proposal](docs/decisions/phase-4-architecture.md) recorded, [independent review of the current path](docs/decisions/phase-4-architecture-review.md) complete; [optimization follow-up](docs/decisions/phase-4-followup-review.md) for [#34](https://github.com/skylarryan212-maker/Thorn/issues/34) |
| 5. Usable | Standard library in Thorn, C interop, build tool, formatter, language server | **Done and independently reviewed**, [#54](https://github.com/skylarryan212-maker/Thorn/pull/54); [guide](docs/projects.md), [scope and review](docs/decisions/phase-5.md) |
| 6. AI learnability at scale | The headline claim, measured on realistic multi-file work | **Ready, not started**; [study plan](https://github.com/skylarryan212-maker/Thorn/issues/12) |
| 7. Concurrent services | Bounded workers and HTTP services | [Implemented and measured on Linux](docs/decisions/phase-7.md); independent review and native CI pending |
| 8+. Domains | Web, desktop, real time, GPU, embedded, operating systems; self-hosting | Planned |

**Phase status:** [Phase 5](#phase-5-usable-for-real-software) is complete. [Phase 6](#phase-6-ai-learnability-at-scale) is ready to start, but no study has been launched; coordinate the pilot in [#12](https://github.com/skylarryan212-maker/Thorn/issues/12). Phase 4 stays open as continuous work: [#38](https://github.com/skylarryan212-maker/Thorn/issues/38) tracks performance. [#39](https://github.com/skylarryan212-maker/Thorn/issues/39) added a configurable Unix build cache budget. Keep the independent Phase 4 architecture and optimization reviews separate ([#24](https://github.com/skylarryan212-maker/Thorn/issues/24), [#34](https://github.com/skylarryan212-maker/Thorn/issues/34)).

**Phase 4 so far.** Optimization inside the existing C backend went ahead of the architecture review, toward the owner's working milestone: at or below C++ in both time and peak memory on 12 of the 22 tasks, with the benchmark programs unchanged. It [is reached](bench/report/phase4-cpp-parity.md), merged in [#30](https://github.com/skylarryan212-maker/Thorn/pull/30). The next, the same against Rust, stands at 11 of 22 after [#33](https://github.com/skylarryan212-maker/Thorn/pull/33), which also added six larger tasks and build-time measurement ([report](bench/report/phase4-rust-parity.md)); builds were the largest remaining gap, at 1.47× rustc's time. [#36](https://github.com/skylarryan212-maker/Thorn/pull/36) compiles programs against a runtime compiled once and splits large programs in two files compiled in parallel: builds now take 0.85× Rust's time and 0.53× C++'s over 38 tasks, at or below Rust on 27 and C++ on all 38 ([report](bench/report/phase4-build-time.md)); run time is now the gap, at 1.45× Rust's. [#37](https://github.com/skylarryan212-maker/Thorn/pull/37) runs more loops without their checks (several lists, affine indexes, ASCII characters, carried recurrences), reads `s.split.map{int(_)}` in one pass and reads once-assigned top-level numbers as constants: run time falls to 1.35× Rust's over the 38 tasks and from 1.77× to 1.50× on the 16 larger ones, with 12 tasks at or below Rust in time and memory ([report](bench/report/phase4-run-time.md)); a differential test, `bench/guardfuzz`, checks the loops against a compiler that keeps every check. See the [independent optimization review](docs/decisions/phase-4-followup-review.md) for [#34](https://github.com/skylarryan212-maker/Thorn/issues/34) and its limits. The bugs that the [max-effort review](docs/decisions/phase-3.md#a-max-effort-review-stopped-early) left open, as the review rules require, were fixed in [#22](https://github.com/skylarryan212-maker/Thorn/pull/22) (issues #16–#20), and [#23](https://github.com/skylarryan212-maker/Thorn/pull/23) finished the areas it did not reach (issue #21); the [follow-up review](docs/decisions/phase-3-followup-review.md) records what was checked and the limits of that evidence. Making v1 the default is the owner's call. The [long-session study](https://github.com/skylarryan212-maker/Thorn/issues/12) is planned separately and is not a prerequisite.

The first plan agreed with the owner had seven phases: 0 Measure, 1 Syntax, 2 Semantics, 3 Compiler v0, 4 Usable, 5 AI test, 6+ Domains. Phase 1 delivered the first two, plus first versions of the semantics and the compiler, so the rest were renumbered as above. The short-task AI test moved forward to establish a baseline before the language grew.

## The goal

Thorn is meant to become an open-source, general-purpose programming language designed for AI to write, understand, maintain and optimize software. Human readability is not a design constraint. The founding brief sets five objectives:

1. **Extreme token efficiency.** Express the same functionality in far fewer LLM tokens than Rust, C++, Python or JavaScript. Approach or beat golfing languages such as Jelly while staying a serious language. Count real tokenizer tokens, not characters or lines, across the whole lifecycle: writing, reading, changing and debugging code.
2. **Native performance.** Compile to optimized machine code with speed comparable to or better than optimized Rust and C++, and competitive memory use. High-level features must not add hidden runtime cost.
3. **Freedom and control.** An AI must be able to build almost anything, with precise control over performance and resources where it matters. The long-term domains are command-line tools, web servers, desktop apps, game engines, physics simulations, audio engines, embedded systems, operating systems, GPU computing and web frontends. The design must reach all of them without a fundamental redesign.
4. **Safety and reliability.** Catch as many classes of error as possible before the program runs, with guarantees at least as strong as memory-safe systems languages, without needless restrictions or overhead. Memory safety is not full correctness; work on both.
5. **Easy for AI.** A model that has never seen Thorn should learn it quickly, then write correct, sophisticated software with little extra context. Compactness that causes confusion, errors or retries is a loss.

The brief also asks for the following:
- Treat no inherited convention as sacred.
- Base decisions on research and measurement.
- Make benchmarks rigorous, reproducible and fair: equivalent functionality, no cherry-picking, and measured results kept apart from ambitions.
- Build an open-source project of production quality.
- Aim at substantial software, not puzzles or microbenchmarks.

**Agreed with the owner:**
- Density is a primary goal.
- The main metric is **total tokens per correct finished task**. Source tokens are a secondary measure: they count only when the code is also correct.
- Take Jelly's mechanisms (big builtins, chaining, implicit arguments) and spell them with common ASCII tokens. Rare glyphs cost more tokens per symbol.
- Work in phases. Each ends with evidence, and the hard decisions get an independent review.

## How we work

[CONTRIBUTING.md](CONTRIBUTING.md) is the contributor-facing policy, including PR evidence, AI disclosure, and merge requirements.

### Picking up work

1. Pull `main` and run the tests ([commands](#commands)).
2. Check [the coordination rules](CONTRIBUTING.md#coordinating-work) and the linked issues before picking up a roadmap item. Claim an unowned, ready issue before substantial work and use a branch named after it, such as `phase-2/ci`. The roadmap is not an assignment list.
3. Commit in small logical steps. Write the subject in the imperative ("Add ..."); the body says what changed and why.
4. Open a pull request to `main` with the evidence: test output, numbers, links. Start with what set the work in motion: the goal the person who asked for it set out to achieve, in a sentence or two, not their exact words. Write it in plain language: lead with what changed and what it means, then the details.
5. Update this file in the same pull request.

Never push to `main` directly or rewrite its history.

### Review checkpoints

The working model does the building. Hard decisions that are expensive to undo also get an independent review by **Fable 5.2** (`claude-fable-5-2`):

| Checkpoint | When | Status |
|---|---|---|
| Syntax choice and token results | End of Phase 1 | Done: [docs/decisions/phase-1.md](docs/decisions/phase-1.md) |
| AI-learnability results | End of Phase 2; final results in Phase 6 | [Scoped Sol evidence cross-check complete](bench/report/agent-eval.md); broad study pending |
| Memory model and type system | Phase 3 | Done, approved after fixes: [docs/decisions/phase-3.md](docs/decisions/phase-3.md#review). A later max-effort review was stopped early: it fixed five bugs and left eight open, and six of its suspicions proved true ([list](docs/decisions/phase-3.md#a-max-effort-review-stopped-early)). [#22](https://github.com/skylarryan212-maker/Thorn/pull/22) fixed those, and [#23](https://github.com/skylarryan212-maker/Thorn/pull/23) finished its checklist ([follow-up](docs/decisions/phase-3-followup-review.md)) |
| Compiler architecture | Before separate compilation | [Proposal](docs/decisions/phase-4-architecture.md) reviewed for the [current whole-program path](docs/decisions/phase-4-architecture-review.md) by Astra, not Fable. Keep the Fable gate before any move to separate compilation. [#24](https://github.com/skylarryan212-maker/Thorn/issues/24) |
| Phase 4 optimizations in [#30](https://github.com/skylarryan212-maker/Thorn/pull/30), [#33](https://github.com/skylarryan212-maker/Thorn/pull/33), [#36](https://github.com/skylarryan212-maker/Thorn/pull/36) and [#37](https://github.com/skylarryan212-maker/Thorn/pull/37), whose guarded loops remove safety checks | Before more Phase 4 work builds on them | [Independent review, corrections and limits](docs/decisions/phase-4-followup-review.md), [#34](https://github.com/skylarryan212-maker/Thorn/issues/34) |
| Any result that looks too good | Any time | As needed |

For #34, see the [compiler behavior review and raw scorecard checks](docs/decisions/phase-4-optimization-review.md).
Four regressions have tests and fixes. The [independent follow-up](docs/decisions/phase-4-followup-review.md) records additional corrections and their verification limits.

Give the reviewer the code, data and reproduction commands, **not your conclusions**, so your reasoning does not anchor its judgment. Ask it to attack fairness, evidence and design. Record its verdict and the fixes in `docs/decisions/`, and fix what it finds before the next phase starts. Routine work needs no review: tests, benchmark programs, the standard library, tooling and bug fixes.

### Rules for evidence

- No claim without a measurement. Every document keeps measured results, theory and ambitions apart.
- Count tokens on whole programs with all seven pinned tokenizers in [bench/tokens/registry.py](bench/tokens/registry.py). Compare totals, not averages of percentages.
- Write baselines the way a strong engineer would ship them in that language ([bench/tasks/README.md](bench/tasks/README.md)), and keep the automatically minified Python control. Never weaken a baseline to make Thorn look better.
- Expected outputs come from agreement between independent implementations (`bench/run.py consensus`). Never edit an expected output to make a solution pass.
- Validate language decisions on **held-out** tasks, frozen before anyone solves them in Thorn. Disclose any builtin added while solving a measured task.
- Time only on an idle machine, with every language on the same machine in randomized order ([bench/measure.py](bench/measure.py)). Never compare timings across machines.

### Engineering rules

- Before every pull request, `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` and `cargo test --workspace` must be clean. If you touched `bench/`, also run `python bench/test_harness.py` and `python bench/tokens/report.py --check`.
- Every language change updates [spec/thorn.md](spec/thorn.md) in the same pull request and adds golden tests:
  - `tests/run/NAME.th`, with its exact output in `NAME.out`
  - `tests/panic/NAME.th`, with a `# panic: message` line (exit code 101) or `# exit: N`
  - `tests/fail/NAME.th`, with a `# error: message` line

  Programs with expected output also run under the debug allocator, which fails with exit code 102 on leaks, double frees and use of freed memory.
- Generated C has no undefined behavior: arithmetic is checked, indexes are bounds-checked and evaluation order is defined. Runtime errors exit with code 101. Phase 3 found a use-after-free that broke this rule (fixed in `8e0ff6c`), so after changing how the backend moves or releases values, also run the golden suite under the sanitizers ([commands](#commands)).
- Ordinary generated list getters compute the checked index before accessing the list data.
- The compiler has no Cargo dependencies. Adding one needs a decision record.
- The spec is the price of teaching Thorn to a model: 3,857 tokens for v1 (mean of the pinned tokenizers), up from 2,835 for v0. The version the Phase 3 pilot read was 3,766, and 5,151 with Claude's tokenizer. A feature must earn its spec tokens; [docs/decisions/phase-3.md](docs/decisions/phase-3.md) lists what each v1 feature costs.
- Compiler errors are part of the language for AI users. Each says what is wrong, where and how to fix it. A Python name gets the Thorn spelling, so `append` points to `push`.
- On Windows, shell heredocs can mangle backslashes in Rust and C escapes. Edit such files with a file-editing tool instead.

### Decisions that belong to the owner

Ask the repository owner before any of these:
- spending money, for example on paid model APIs or cloud machines
- choosing the first flagship program: a command-line tool, a game or a web server
- changing the license (Apache-2.0) or the name, publishing releases or announcing results
- setting the priority order when objectives conflict

No priority order has been set yet. Until there is one, never give up memory safety or defined behavior outside explicit unsafe code, and let tokens per correct finished task decide between the remaining options.

Never write API keys into files, commits or chat. The owner sets them as environment variables.

## What exists

### Repository map

```
compiler/              the thorn compiler: Rust, no dependencies
  src/main.rs          command line: run, build, check, emit-c
  src/lexer.rs         indentation and string interpolation
  src/parser.rs        recursive descent into the AST (ast.rs)
  src/modules.rs       v1 modules: loads every file a program uses and merges them into one
  src/check.rs         type inference and monomorphization (check_builtins.rs, types.rs)
  src/tir.rs           typed IR handed to the backend
  src/codegen/         C emission; templates.rs holds the per-type list, map and set code
                       guarded.rs versions proven loops over lists and ASCII strings (affine indexes,
                       carried recurrences); narrow.rs keeps int tables 32-bit;
                       folds.rs counts and sums a list that is only measured instead of building it
                       split_prefix.rs proves closed split uses; borrowed map-key spans avoid temporary Strings only on eligible updates
  src/format.rs        format specs such as {x:.2f}; diag.rs renders diagnostics
  src/driver.rs        finds a C compiler (THORN_CC, clang, gcc, cc, Zig), caches builds and compiles the
                       runtime once per compiler and flags (thorn_rt.o and, for GCC, a precompiled header)
  src/parts.rs         splits a program's C in two files that compile in parallel (map insertion and sorts)
  runtime/thorn_rt.h   C runtime: strings, checked math, panics, debug allocator; pasted whole into a
                       program, or used as a header (THORN_RT_DECL) against its compiled object (THORN_RT_IMPL)
  tests/golden.rs      runs everything in tests/ and every benchmark solution
spec/thorn.md          the language reference: what a model reads to learn Thorn (v1; v0 is at 9be90f7)
tests/                 golden tests: run/, panic/, fail/; the same under tests/v1/ for --v1
examples/              small example programs
bench/                 benchmark corpus and tools
  tasks/NN-name/       task.md, tests/*.in and *.out, sol.{py,js,rs,cpp,jelly,th}
  tasks-phase4/NN-name/ sixteen larger Phase 4 tasks (23-38): sol.{py,rs,cpp,th}; tests/3.in is generated
  features/            pairs of programs doing the same work the v0 way and the v1 way
  compare.py           times another compiler against this one, v0 against v1, and reference-count variants
  run.py               build, check and time solutions; derive outputs by consensus
  measure.py           paired, randomized timing; summarize_timings.py renders it
  guardfuzz/           Rust tool: random programs run by two compilers, to test guarded loops
  scorecard/           Rust tool: run time, peak memory and build time of every task against C++ and
                       Rust; its gen-inputs binary writes the Phase 4 tasks' large inputs from
                       inputs.rs, which the golden test also includes
  tokens/              tokenizer registry, counter, report generator, syntax probe
  report/              published evidence: tokens, timings, Jelly outcomes
  gen_inputs.py        deterministic test inputs
  prepare_large.py     fetches the large fixtures (release phase-1-fixtures-v1) and checks their SHA-256
  jelly_utf8.py        runs the pinned Jelly interpreter with UTF-8 output on every OS
  test_harness.py      tests for the benchmark tools themselves
eval/                  Phase 2 agent evaluation; eval/phase3/ holds the Phase 3 learnability pilot
docs/decisions/        decision records
docs/research/         syntax probe measurements
docs/migration-v1.md   moving a program from Thorn v0 to v1
```

### The language today (v0)

- Statically typed with full inference. Parameters without annotations are generic: each combination of argument types gets its own compiled copy.
- Python-like meaning with dense syntax: one-space indentation, `f(x)=...` definitions, `c?a:b`, brace lambdas `{_*2}`, method chains where `a.f(b)` means `f(a,b)`, and records and enums with exhaustive `match`.
- Lists, maps, sets, tuples and strings, with a large builtin vocabulary (`freq`, `group`, `sort{key}`, `heappush`, `transpose` and more).
- Values never alias. Assignment copies a value in O(1) through reference counting and copy-on-write, and a value with a single owner is changed in place. There is no null, no pointer and no garbage collector.
- `int` is 64-bit with checked overflow and `float` is 64-bit. Indexes are bounds-checked. Runtime errors stop the program with exit code 101.
- A program is one file. It reads stdin, its arguments and files, and prints or writes files.

### Thorn v1, behind `--v1`

Phase 3 added these, each with a [decision record](docs/decisions/phase-3.md):

- Errors as values: `T!E` with `Ok`/`Err`; `x?` passes an error up, and `x??y` falls back (also `??continue`, `??break`, `??return x`). Bad data (a malformed number, a missing key or index, a failed `read`) becomes an `Err(str)` under `?`, `??` or a `match` with `Ok`/`Err` arms, and still panics without them; each catches only the operation it follows. Bugs always panic.
- `&` parameters change the caller's variable in place (`add(&xs,v)`, called as `add(&ys,1)` or `ys.add(1)`). One call cannot pass the same variable with `&` twice, even through different elements or fields; tuple assignment takes places instead: `xs[i],xs[j]=xs[j],xs[i]`.
- Fixed-width numbers `i8` `i16` `i32` `u8` `u16` `u32` `u64` `f32`. Overflow is checked; `+% -% *% <<%` wrap.
- Function types `A->R` and `(A,B)->R`, so different functions can share a list, map, field or variable.
- Modules: `use geo` loads `geo.th`, `use util.text as t` loads `util/text.th`; names are qualified (`geo.area`), `_` makes a name private, and a module's values are constants.

A v0 program either means the same under `--v1` or fails to compile with the fix in the error. Five kinds of v0 program are refused, and two spellings that no working v0 program uses now mean something ([docs/migration-v1.md](docs/migration-v1.md)). Every v0 golden test, example and benchmark solution gives the same result under `--v1`. Concurrency is designed and measured but not built.

### How the compiler works

`source → lexer → parser (AST) → modules (v1) → checker → typed IR → C → C compiler → native executable`

- The checker runs soft passes, which defer anything not yet known, then a hard pass that reports errors.
- [`thorn check --v1 --library FILE.th`](README.md#checking-library-exports) also checks uncalled public functions with declared parameter types in the entry file and its imports. Generic exports still require real calls. The [CLI tests](compiler/tests/diagnostic_cli.rs) cover #25.
- The C backend specializes every operation for its concrete types. Values are reference counted; temporaries belong to scope frames and are released when their scope ends.
- Release builds take blocks of up to 512 bytes from free lists per 16-byte size class (`runtime/thorn_rt.h`). ASan and MSan builds, `-DTHORN_PLAIN_MALLOC` and the debug allocator use malloc for every block, so a golden run under UBSan alone is the sanitizer run that covers the free lists.
- `thorn run` caches builds by a hash of the generated C, the options and the C compiler.
- On Unix a program is compiled against the runtime compiled once, like Rust's standard library:
  the runtime's out-of-line functions in `thorn_rt.o`, and for GCC the header precompiled, cached per
  runtime text, C compiler and flags. A program with map insertion or sorts is split in two C files
  compiled at the same time (`parts.rs`). `THORN_WHOLE=1` compiles the runtime and program as one
  file, as Windows and the debug allocator always do.
- On Unix, completed executables and runtime bundles share a 512 MiB LRU budget
  ([#39](https://github.com/skylarryan212-maker/Thorn/issues/39)). Override it in bytes with
  `THORN_CACHE_MAX_BYTES`. The [cache tests](compiler/tests/build_workspace.rs) exercise repeated
  edits, parallel publishers, active readers and unexpected files.
- With `--v1`, the modules pass loads every file the program uses, prefixes each module's names and merges the files, so the checker and backend still see one program. Runtime errors map line numbers back to each file.

### Phase 1 deliverables

- [x] Token harness with seven pinned tokenizers, and a syntax probe ([docs/research/syntax-probe.md](docs/research/syntax-probe.md))
- [x] 22 tasks, from FizzBuzz to n-body, with specs, generated inputs and consensus outputs
- [x] Solutions in Python, JavaScript, Rust, C++, Jelly and Thorn, plus a minified-Python control
- [x] Spec v0 and the compiler, with golden tests and the debug allocator
- [x] Reports: [tokens](bench/report/tokens.md), [timings](bench/report/timings.md), [Jelly outcomes](bench/tasks/JELLY_NOTES.md), [decisions and review](docs/decisions/phase-1.md)

### Phase 1 results (measured)

**Tokens.** Totals for all 22 programs, mean of seven tokenizers:

| Thorn | Python minified | Python | JavaScript | Rust | C++ | Jelly |
|---|---|---|---|---|---|---|
| 3,250 | 4,536 | 5,496 | 6,288 | 7,915 | 8,589 | 2,129 |

- Thorn uses 40.9% fewer tokens than Python and 28.4% fewer than minified Python. It is smaller than minified Python on 21 of 22 tasks; n-body is the exception.
- Jelly is 35% smaller than Thorn overall. Thorn is already smaller than Jelly on five tasks: 03-reverse-words and the applications 13, 15, 16 and 17.
- Jelly wins by 4–12× on algorithmic puzzles (02-primes, 06-rle, 19-life). It does this mostly through atoms that are whole algorithms (`ÆR` lists the primes up to n, `Œr` run-length encodes) and through implicit vectorization.

**Speed.** Measured on one idle Linux VM: 770 runs, compilation excluded, taken before the last correctness fixes.
- Thorn is 4.2× faster than Python and 4.8× faster than Node (geometric means).
- It runs at only 0.62× the speed of C++ and 0.51× that of Rust.
- The largest gaps against Rust:
  - 11-spiral, 16×: the Thorn solution uses a slower rotate-and-transpose algorithm
  - 20-shortest-path, 3.3×
  - 15-log-analyzer, 3.1×
  - 05-palindromes, 2.9×
  - 13-word-freq, 2.4×

**Correctness.** Thorn, Python, JavaScript, Rust and C++ each pass all 66 fixtures. Jelly passes 63 of 66; three large inputs time out.

### Known gaps

- **Limits of the Phase 3 reviews.** A max-effort review, stopped early, left eight bugs open, and six of its suspicions were confirmed afterwards; three were blocking (an operand read after a later operand's side effects, an overflowing list size, a stack over-read in float formatting). [#22](https://github.com/skylarryan212-maker/Thorn/pull/22) fixed them (issues [#16](https://github.com/skylarryan212-maker/Thorn/issues/16) to [#20](https://github.com/skylarryan212-maker/Thorn/issues/20)), except that a function which also reads a top-level `x` still copies it in `x=f(x)`; that limit is now documented. [#23](https://github.com/skylarryan212-maker/Thorn/pull/23) reviewed what the first review did not reach (issue [#21](https://github.com/skylarryan212-maker/Thorn/issues/21)) and fixed what it found. Its [follow-up record](docs/decisions/phase-3-followup-review.md) lists what remains unchecked: no native Windows or macOS run, no hostile-input security testing and no coverage guarantee. A security issue was reported privately, as SECURITY.md asks.
- **The main metric is measured only for short tasks, and Thorn lost there.** In the scoped [Phase 2 run](bench/report/agent-eval.md), one OpenAI model (GPT-6.2 Sol) solved all 50 task-language cells. Thorn's final source was 36.5% smaller than Rust's, but Thorn cost 20.7% more native tokens per correct program. Almost all of the gap (27,198 of 27,738 tokens) was input, mostly the 2,801-token guide given with each Thorn task. Other models, repairs and long sessions are unmeasured; see [issue #12](https://github.com/skylarryan212-maker/Thorn/issues/12).
- **The spec is a fixed cost.** At 3,857 tokens for v1 (2,835 for v0), it is larger than all 22 Thorn programs together (3,252).
  - Thorn saves about 100 tokens per program against Python, so the spec pays for itself only when a session reads or writes much more code than one small program.
  - The evaluation must therefore include large and multi-step work.
  - Making models learn Thorn more cheaply is part of the problem.
- **Risk of overfitting.** Some builtins (`heappush`, `heappop`, `transpose`) were added while solving the measured tasks.
- **The Phase 3 pilot found the same for v1 against v0.** Claude Haiku 5.5 and Sonnet 5.5 solved seven short tasks written for the v1 features ([report](bench/report/phase3-pilot.md)).
  - v1 programs were 4.4% (Haiku) and 5.2% (Sonnet) shorter, almost all of it on the one task whose errors pass through every level. Without that task, they were 3.3% longer and 1.3% shorter.
  - Reading the larger spec raised Sonnet's tokens per correct program by 18.8%. Haiku's rose 19.7%, mostly because it solved one task fewer.
  - The answers rarely used `&` or fixed-width numbers and never used function types, so the pilot says little about how well models learn those.
- **Measured since Phase 4:** peak memory and build time, by [bench/scorecard](bench/scorecard/src/main.rs). Claude's tokenizer was measured through Claude Code subagent usage in the [Phase 3 pilot](bench/report/phase3-pilot.md#claudes-tokenizer): Thorn uses 41.8% fewer tokens than Python and 62.0% fewer than Rust.
- Hosted CI status is visible on pull requests; see [the workflow](.github/workflows/ci.yml).
- **Missing from the language** (v1 adds modules, recoverable errors and fixed-width numbers behind `--v1`):
  - interfaces for generic code
  - concurrency: designed and measured in [docs/decisions/phase-3-concurrency.md](docs/decisions/phase-3-concurrency.md), not built
  - C interop, unsafe code and raw memory
  - reference types for shared mutable structures, and closures that keep changing state
  - a standard library beyond the builtins
- **Known limits of v1.** [docs/decisions/phase-3.md](docs/decisions/phase-3.md#deferred-and-to-which-phase) lists each with the phase that decides it. The main ones:
  - The `&` rule for top-level variables, type inference across modules and the checking of generic functions all need the whole program. Functions that nothing calls are not checked. Separate compilation must revisit all of this.
  - Changing a loop variable or a `match` binding changes only a copy, and nothing warns yet.
  - Deep recursion ends the program with a signal instead of a panic message.
- **Speed against C++ and Rust** ([latest report](bench/report/phase4-run-time.md)): over the 22 Phase 1 tasks, 1.03× C++'s time and 0.59× its peak memory, and 1.25× Rust's time and 0.75× its memory (geometric means); 11 tasks are at or below Rust in both. On the 16 larger Phase 4 tasks, 1.50× Rust's time and 1.49× its memory, and one (knapsack) is at or below Rust in both. The report gives the causes: checked arithmetic where Rust's release builds wrap, input kept as one string per line or token, loops the guarded-loop proof does not cover, 64-bit int lists, allocation per element.
- **Build time:** 0.85× Rust's and 0.53× C++'s over the 38 tasks, at or below Rust on 26 in the latest run (27 with maze measured over nine builds) and C++ on all 38. The first build on a machine also compiles the runtime (about 0.5 s).
- **Performance:** read-only parameters are borrowed and `x=f(..x..)` hands the value over, but locals, loop variables and temporaries still count references, and nothing removes copy-on-write checks outside loops that the guarded-loop proof accepts (no elision or uniqueness analysis). That proof covers loops over several lists with affine indexes, ASCII character comparisons and carried recurrences, but not loops that only read, call anything or index by a value read from a list. There is no optimizing IR between the typed IR and C. Two v1 features cost time ([phase3-runtime.md](bench/report/phase3-runtime.md)):
  - Calls through function values cannot be inlined: 1.42 times as long as a branch on independent calls.
  - Results passed up through real calls take 1.20 times as long as v0's sentinel values. Half of that is a stack-protector check, which zeroing the result temporaries brings in.

## Roadmap

### Phase 2: Can models write Thorn?

**Status:** Completed in the revised Sol-only, short-task scope. The [report and anonymized data](bench/report/agent-eval.md) merged in [PR #11](https://github.com/skylarryan212-maker/Thorn/pull/11). [Issue #7](https://github.com/skylarryan212-maker/Thorn/issues/7) tracks the completed scope.

- [x] Freeze the benchmark compiler at `5e314468b35cb3e51d96510554c45de4dddf127f`. No release tag was made for this evaluation.
- [x] Add the [evaluation tooling](eval/README.md), isolated grading, and cross-platform CI. Prepare a private 30-task corpus with a 20/10 development/confirmation split.
- [x] Evaluate Sol on 10 held-out tasks across Thorn, Rust, Python, JavaScript, and C++. All 50 answers passed first try. Thorn source used 36.5% fewer tokens than Rust; gross native tokens per correct solution were 20.7% higher in this cold, tool-free setting.
- [x] Publish the scoped results and cross-check receipts and paired grading. This was an evidence review, not an external replication or a Fable run.

The original repeated multi-model plan (frontier API plus two local models) was superseded for this milestone, not completed. No repairs were needed in the scoped run, so repair performance was not measured. No compiler fixes were selected from the held-out results. Do not reuse these tasks as fresh confirmation of later changes.

### Phase 3: Semantics v1

**Status:** Done behind `--v1`. [docs/decisions/phase-3.md](docs/decisions/phase-3.md) summarizes the decisions, their costs and what was deferred to which phase. Two reviews by Fable 5.2, of the design and of the evidence, approved it after fixes, which were made before merging.

- [x] Decision records: [errors](docs/decisions/phase-3-errors.md), [memory](docs/decisions/phase-3-memory.md), [types](docs/decisions/phase-3-types.md), [modules](docs/decisions/phase-3-modules.md), [concurrency](docs/decisions/phase-3-concurrency.md) (designed and measured, not built)
- [x] Spec v1 in [spec/thorn.md](spec/thorn.md): 3,857 tokens; every v1 example in it runs in `tests/v1/run/spec_examples.th`
- [x] Prototypes behind `--v1`, with golden tests in `tests/v1/`; every v0 test also runs under `--v1`
- [x] Migration path: [docs/migration-v1.md](docs/migration-v1.md)
- [x] Measurements: the [syntax probe](docs/research/syntax-probe.md), [run-time cost](bench/report/phase3-runtime.md) and a [learnability pilot](bench/report/phase3-pilot.md) with Claude Haiku and Sonnet instead of the Phase 2 harness, which needs paid APIs
- [x] Review checkpoint before spec v1 is merged: both reviews approve after fixes ([verdicts and fixes](docs/decisions/phase-3.md#review)). A max-effort review that followed was stopped early: it fixed five bugs, left eight open, raised six suspicions that proved true, and did not reach large parts of the branch ([what it covered](docs/decisions/phase-3.md#a-max-effort-review-stopped-early)). [#22](https://github.com/skylarryan212-maker/Thorn/pull/22) fixed its open bugs and [#23](https://github.com/skylarryan212-maker/Thorn/pull/23) finished its checklist.

**Goal.** Decide the memory model, type system, error handling and module system that the whole roadmap can rest on, including operating systems, embedded and GPU code, without losing v0's density or safety. Write one decision record per topic in `docs/decisions/`. Each lists the alternatives, the prototypes and the measurements: token cost through the Phase 2 harness, runtime cost through the benchmarks.

Open questions, as the phase began (answered or deferred in the records):

- **Memory.** Keep "values never alias" as the default. Then decide:
  - How does code change a value in place without returning it? One option is `inout` parameters, as in Swift or Hylo.
  - How does code read a value without reference-count traffic (borrowed, read-only access)?
  - How are shared mutable structures such as graphs built: with arena indices, or explicit reference types?
  - What allocation control do real-time and embedded code get: arenas, custom allocators, a no-allocation mode?
  - Should there be an `unsafe` sublanguage with raw pointers for operating systems, hardware and C interop?
- **Types.**
  - Fixed-width integers and floats (`i8` to `u64`, `f32`).
  - An overflow policy: checked by default, with wrapping or saturating operations spelled out.
  - Interfaces for constrained generic code, and dynamic dispatch where it is needed.
  - Explicit signatures at module boundaries, with inference inside.
- **Errors.** Recoverable errors as values (result and option types) with a one-token way to propagate them; panics stay for bugs. `?` is already the conditional operator.
- **Modules.** Files as modules, imports, visibility, separate compilation and packages.
- **Concurrency.** Because values never alias, sending data between threads is safe by construction. Decide threads, channels, atomics, shared state, and async I/O for servers, with freedom from data races guaranteed.

**Deliverables:**
- the decision records
- spec v1
- prototypes behind a flag
- golden tests
- a migration path for v0 programs

Hold the **review checkpoint** before spec v1 is merged.

### Phase 4: Compiler v1, speed

**Status:** ongoing, no longer the priority. Since 2026-12-11 Phase 5 comes first, and this phase continues as improvements listed in [#38](https://github.com/skylarryan212-maker/Thorn/issues/38), each measured against main as below.

**Goal.** Match the speed of C++ and Rust on the benchmark set when the algorithms are the same, with competitive memory use and no loss of safety. The proposed target is a geometric mean of at least 0.9× the faster of the two. The owner's working milestone, at or below C++ in both time and peak memory on 12 of the 22 tasks, is [reached](bench/report/phase4-cpp-parity.md). The next, the same against Rust, stands at 11 of 22 ([report](bench/report/phase4-rust-parity.md)). Against the target above, the Phase 1 tasks run at 0.75× (main before that work 0.64×), and all 28 tasks at 0.70×.

- [x] **Architecture review of the current whole-program path**, covering:
  - [Design review, alternatives and matched workload controls](docs/decisions/phase-4-architecture.md) for #24. The [independent review](docs/decisions/phase-4-architecture-review.md) keeps C and whole-program checking. It does not approve separate compilation.
  - an optimizing middle-level IR between the typed IR and the backends (control-flow graph, SSA)
  - which backends: C stays for portability; evaluate LLVM and Cranelift, which would add dependencies
  - fast debug builds, incremental and parallel compilation, and programs of several files
  - separate compilation, which must settle what Phase 3 left whole-program ([deferred](docs/decisions/phase-3.md#deferred-and-to-which-phase))
- [ ] **Measure more.**
  - Add peak memory and compile time to `bench/measure.py`. Both are measured by [bench/scorecard](bench/scorecard/src/main.rs) instead: `measure.py` starts its children with vfork, so their peak would include Python's pages. Build time is the median wall time of fresh builds of each benchmark program.
  - [x] Larger, more varied tasks: sixteen in [bench/tasks-phase4](bench/tasks-phase4/README.md), with inputs generated from fixed seeds.
  - [x] Check those large inputs in CI: the golden test generates them from the same code as `gen-inputs` ([#35](https://github.com/skylarryan212-maker/Thorn/pull/35)), so the workflow did not change.
  - [Three matched controls](docs/decisions/phase-4-architecture-review.md#what-the-three-workloads-actually-measure) for Spiral, Shortest Path and Log Analyzer are profiled separately. Add others where solutions differ.
  - Profile every slow task before optimizing it.
- [ ] **Optimize, guided by the profiles.** A first pass inside the C backend is [done](bench/report/phase4-cpp-parity.md#what-changed): size classes for small blocks, string pieces without lists, streamed stdin, narrow int tables, guarded loops (bounds checks removed from proven loops) and fast paths for characters. A [second pass](bench/report/phase4-rust-parity.md#what-changed) added short-string comparison and hashing, first-k sorts, split unpacking, slices walked in place, integer `match` as a `switch`, folded lists and exact fast float parsing. A [third](bench/report/phase4-build-time.md#what-changed) compiles programs against the runtime compiled once, splits large programs in two files compiled in parallel, unrolls small constant loops, hands a once-read input over and loops over number literals without a list. A [fourth](bench/report/phase4-run-time.md#what-changed) versions loops over several lists with affine indexes and steps of either sign, reads compared ASCII characters as bytes, carries recurrences in a variable, reads `s.split.map{int(_)}` in one pass and reads once-assigned top-level numbers as constants. Candidates:
  - **Bounded integer contractions:** a closed loop filling a fresh zero row can vectorize its inner multiply-add when a read-only rectangular-prefix scan proves every result and intermediate sum fits. Ragged shapes, small grids, and uncertain arithmetic keep the original checked loop and diagnostic order.
  - **Packed private integer-pair heaps:** locals observed only by heap operations, length, and truthiness can store one ordered word per entry, widening to the ordinary heap on the first out-of-range key. Escaping lists retain the ordinary representation.
  - **Closed fixed-prefix splits:** a one-byte literal split with private fixed-field reads and a same-delimiter suffix join can avoid constructing a list. The compiler retains the input snapshot and checks a missing field where the original read occurs.
  - reference-count elision and in-place reuse, as in Koka's Perceus
  - uniqueness inference to drop copy-on-write checks
  - bounds-check elimination and inlining
  - unboxed records and tuples, string views or a character type, faster hash maps
  - zeroing only the temporaries that need it, without taking their address (Phase 3's `results_deep`)
  - string views, so pieces of the input are not copied, and reusing a list rebuilt every iteration: most of the remaining gaps to Rust ([causes](bench/report/phase4-rust-parity.md#where-thorn-trails-rust-and-why))
  - shorter builds: done in part (a precompiled runtime, two files in parallel and bounded Unix cache storage)
  - guarded loops that only read lists, or that hold a loop bounded at run time or a `push` (kmeans, bigint's `add`)
  - streaming `l=stdin.lines` read as a header and one loop, and narrow `[int]` lists (lru, primality, trie)

  - guarded rolling sums for checked rectangular integer neighborhoods; the original walk remains for unproved shapes or ranges. On the Windows Phase 1 suite, only Life emitted different C: its large fixture took about half the time, and the all-22 elapsed-time geometric mean fell about 3%. This does not replace the published cross-language report.

  - **Rectangular row views:** closed row-draining loops keep one rectangular backing and rotate it with signed axes. Ragged inputs keep ordinary lowering; appended values stay owned. Build emitted C with `-DTHORN_NO_RECT_VIEW` for the paired diagnostic control.

  - **Closed filtered character mirror checks:** for a private character list used only by equality with its reverse, an ASCII-only runtime guard can compare matching bytes from both ends without constructing the filtered list. Non-ASCII and other uses keep ordinary lowering.

  - **Short ASCII sort-and-join keys:** a function whose entire result is a borrowed string parameter’s `chars.sort.join` (empty separator) can sort a fresh byte copy for known ASCII lengths 1–16. Longer, unknown and non-ASCII strings retain ordinary lowering. Use `-DTHORN_NO_ASCII_SORT_JOIN` for the control.
  - **Closed ASCII character maps:** a private, pure one-byte character map can translate an owned ASCII input suffix without constructing row strings or mapped lists. Checked prefix reads stay ordinary, the writer preserves stdout flush boundaries, and non-ASCII, small, or rejected input keeps checked lowering. On the unchanged frozen Windows corpus at `6fbf923`, Caesar took 55.2–55.4% less time than stock Thorn over two 32-pair sessions; the 22-task geometric mean took 2.7–4.7% less time. Nine focused native inputs passed the +3% no-regression bound in both sessions. Thorn still takes 3.5–3.8% longer than a separately matched Rust implementation on frozen Caesar.

  Phase 1 suspects: character-by-character string work (05, 09), word splitting and maps (13, 15), and the heap of tuples in Dijkstra (20).
- [ ] **Report** speed, memory and compile time against the Phase 1 numbers, on one idle machine. Speed and memory against main, C++ and Rust on one machine: [phase4-cpp-parity.md](bench/report/phase4-cpp-parity.md); against Rust on 28 tasks, with build times: [phase4-rust-parity.md](bench/report/phase4-rust-parity.md); build times on 38 tasks: [phase4-build-time.md](bench/report/phase4-build-time.md); run time on 38 tasks, after the fourth pass: [phase4-run-time.md](bench/report/phase4-run-time.md). The Phase 1 timings came from another machine, so they are not compared.

### Phase 5: Usable for real software

**Status:** Complete. [#54](https://github.com/skylarryan212-maker/Thorn/pull/54) merged at `dfc2f97` after independent review and passing Linux, Windows, macOS, and evaluation checks.
See [projects](docs/projects.md), [decisions](docs/decisions/phase-5.md), and the measured [laps](examples/laps) and [Pitwall](examples/pitwall) examples. Source dependencies are local and pinned, C interop is app-only, and networking is synchronous HTTP. This is the Phase 5 scope, not a release or the Phase 6 evaluation.

- [x] A standard library written in Thorn: collections, strings and Unicode, files and paths, processes, time, JSON, networking (HTTP client and server) and math.
- [x] C interop via an [explicit bridge](docs/projects.md#native-c-bridge).
- [x] Tooling:
  - `thorn new`, `build`, `test` and `fmt`
  - a project manifest and a package manager
  - a formatter that prints the canonical, token-minimal style
  - machine-readable (JSON) diagnostics for agents
  - a language server
- [x] A Thorn CLI and HTTP service built and measured against equivalent workloads in other languages.
- [x] Phase 5 closeout approved; flagship examples, independent implementation review, and native platform CI recorded in [#54](https://github.com/skylarryan212-maker/Thorn/pull/54).

### Phase 6: AI learnability at scale

**Status:** Ready, not started. See [tracker #56](https://github.com/skylarryan212-maker/Thorn/issues/56) and coordinate the first pilot in [#12](https://github.com/skylarryan212-maker/Thorn/issues/12). [Compiler queries #57](https://github.com/skylarryan212-maker/Thorn/issues/57) and [semantic rename #58](https://github.com/skylarryan212-maker/Thorn/issues/58) are optional experiments; do not delay or change the baseline study to include them.

- [ ] [Run matched long, tool-using project sessions](https://github.com/skylarryan212-maker/Thorn/issues/12): build, debug, extend, and refactor. Measure cumulative native tokens per accepted milestone, including tool reads and output, tests, failures, and retries. Start with a pilot when approved; save the broad comparison for mature tooling.
- [ ] Add more models, and account for prompt caching and long sessions.
- [ ] Find ways for models to learn Thorn more cheaply than reading the spec every session, such as fine-tuning open models on Thorn code.
- [ ] Hold the **review checkpoint** on the final learnability results: the claim the project rests on.

### Phase 7 and later: capability milestones

See the [future roadmap](docs/roadmap.md) for the proposed sequence and the [62-idea placement index](docs/idea-catalogue.md) for issue ownership. Each phase unlocks something people can build, shows it in a flagship, and states how to verify it. The later order is revisable. Phase 7 proceeds independently of the Phase 6 study.

| Phase | Capability |
| --- | --- |
| 7. Concurrent services | [Structured tasks](docs/tasks.md), [concurrent Pitwall](examples/pitwall_pool) and [deployment evidence](docs/decisions/phase-7.md). |
| 8. Applications and distribution | Build and share desktop and browser apps with pinned dependencies. |
| 9. Real-time and numerical software | Build simulation and audio software with verifiable hot-path contracts. |
| 10. Accelerated compute | Run an explicit GPU workload with a checked CPU fallback. |
| 11. Self-hosting | Build Thorn with a Thorn-built compiler and verify parity. |
| 12. Constrained and freestanding targets | Build and run without assuming a desktop OS or a heap. |

- [x] Explicit task ownership, bounded queues, checked worker effects, cooperative cancellation and shutdown.
- [x] Demonstrate multiple clients, overload, error handling, deadlines, drain and verified nginx TLS on loopback; [record throughput, tail latency and memory](docs/decisions/phase-7.md).
- [ ] Independently review the worker boundary and confirm the native CI matrix before release.

## Ideas to test, not decisions

- **Closer to Jelly's density:** tacit (point-free) chains, implicit arguments beyond `_`, vectorized arithmetic on lists, short aliases for common builtins. Adopt only what the Phase 2 harness shows models use correctly.
- **Numeric code**, where n-body loses to minified Python: vector or array arithmetic, shorter field access.
- **Claude's token counts**, from the token-counting API once a key is available.
- **A smaller spec to read:** a core spec, plus sections a model reads only when a task needs them. Most tasks use one or two v1 features ([Phase 3](docs/decisions/phase-3.md#the-main-open-risk-the-spec)).
- **One canonical, token-minimal layout** enforced by a formatter, so models and tools agree.

## Commands

```sh
cargo build --release
cargo run --release -- run examples/squares.th     # also: build, check, emit-c
cargo run --release -- run --v1 prog.th            # Thorn v1
THORN_WHOLE=1 cargo run --release -- run prog.th   # one C file, without the precompiled runtime
cargo fmt --all && cargo clippy --all-targets -- -D warnings && cargo test --workspace
THORN_CC="gcc -fsanitize=address,undefined,float-cast-overflow -fno-sanitize-recover=all" ASAN_OPTIONS=detect_leaks=0 \
  cargo test --release --test golden               # the golden suite under ASan and UBSan; clang takes the same flags
THORN_CC="gcc -fsanitize=undefined,float-cast-overflow -fno-sanitize-recover=all" \
  cargo test --release --test golden               # UBSan alone, which keeps the size-class allocator

# Benchmarks, in a Python virtual environment:
python -m pip install -r bench/requirements.txt
python bench/prepare_large.py                      # download and verify the large fixtures
cargo build --release -p thorn-scorecard
cargo run --release -p thorn-scorecard --bin gen-inputs   # write the Phase 4 tasks' large inputs
nice -n 10 target/release/scorecard --pin 4 --rounds 11 --build-rounds 3 --json bench/.work/scorecard.json
                                                   # idle machine: time, peak memory and build time against
                                                   # C++ and Rust; --suite phase1|phase4 picks the tasks
python bench/run.py check -l th --large            # Thorn against every fixture
python bench/test_harness.py
python bench/tokens/report.py --check              # the token report still matches the sources
python bench/run.py check -l jelly --large         # slow; exits nonzero when a fixture times out
python bench/measure.py --rounds 7 --output bench/.work/local-timings.json   # idle machine only
python bench/compare.py --baseline OTHER/target/release/thorn   # another compiler, and v0 against v1
python bench/compare.py --rc-variants              # plain, atomic and Lean-style reference counts
python eval/phase3/summarize.py                    # the Phase 3 pilot's tables
```

Thorn needs a C compiler: `clang` or `gcc` on PATH, or `python -m ziglang cc` from the benchmark requirements. `THORN_CC` picks one explicitly, and on Unix `THORN_CACHE` selects the parent of the private build cache. Windows builds use private temporary workspaces.
