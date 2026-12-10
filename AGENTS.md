# Working on Thorn

This is the handoff file for anyone who works on Thorn, AI agent or person. It covers what the project is for, what exists, how we work and what to do next. Read all of it before changing anything. Then read [spec/thorn.md](spec/thorn.md), the whole language in about 2,800 tokens, and [docs/decisions/](docs/decisions), which records why the language is the way it is.

**Keep this file true.** When you finish a roadmap item, change a rule or learn something the next person needs, update this file in the same pull request. Tick the item's box and link the evidence.

## Status

| Phase | Goal | Status |
|---|---|---|
| 1. First working Thorn | Compiler, benchmark corpus, token and speed evidence | **Done**, merged 2026-12-09 |
| 2. Can models write Thorn? | Measure tokens per correct finished task on held-out work | **In progress; [protocol](eval/README.md), no scored results yet** |
| 3. Semantics v1 | Memory model, types, errors and modules for the whole roadmap | Planned, with review checkpoint |
| 4. Compiler v1 | Optimizing middle end, backend choice, Rust-level speed | Planned, review checkpoint at the start |
| 5. Usable | Standard library in Thorn, C interop, build tool, formatter, language server | Planned |
| 6. AI learnability at scale | The headline claim, measured on realistic multi-file work | Planned, with review checkpoint |
| 7+. Domains | Servers, web, desktop, real time, GPU, embedded, operating systems; self-hosting | Planned |

**Next step:** the first unticked item in [Phase 2](#phase-2-can-models-write-thorn).

The first plan agreed with the owner had seven phases: 0 Measure, 1 Syntax, 2 Semantics, 3 Compiler v0, 4 Usable, 5 AI test, 6+ Domains. Phase 1 delivered the first two, plus first versions of the semantics and the compiler, so the rest were renumbered as above. The AI test moved forward because the main metric is still unmeasured.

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
4. Open a pull request to `main` with the evidence: test output, numbers, links. Write it in plain language: lead with what changed and what it means, then the details.
5. Update this file in the same pull request.

Never push to `main` directly or rewrite its history.

### Review checkpoints

The working model does the building. Hard decisions that are expensive to undo also get an independent review by **Fable 5.2** (`claude-fable-5-2`):

| Checkpoint | When | Status |
|---|---|---|
| Syntax choice and token results | End of Phase 1 | Done: [docs/decisions/phase-1.md](docs/decisions/phase-1.md) |
| AI-learnability results | End of Phase 2; final results in Phase 6 | Pending |
| Memory model and type system | Phase 3 | Pending |
| Compiler architecture | Start of Phase 4 | Pending |
| Any result that looks too good | Any time | As needed |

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
- Generated C has no undefined behavior: arithmetic is checked, indexes are bounds-checked and evaluation order is defined. Runtime errors exit with code 101.
- The compiler has no Cargo dependencies. Adding one needs a decision record.
- The spec is the price of teaching Thorn to a model, about 2,800 tokens today. A feature must earn its spec tokens.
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
  src/check.rs         type inference and monomorphization (check_builtins.rs, types.rs)
  src/tir.rs           typed IR handed to the backend
  src/codegen/         C emission; templates.rs holds the per-type list, map and set code
  src/format.rs        format specs such as {x:.2f}; diag.rs renders diagnostics
  src/driver.rs        finds a C compiler (THORN_CC, clang, gcc, cc, Zig) and caches builds
  runtime/thorn_rt.h   C runtime: strings, checked math, panics, debug allocator
  tests/golden.rs      runs everything in tests/ and every benchmark solution
spec/thorn.md          the language reference: what a model reads to learn Thorn
tests/                 golden tests: run/, panic/, fail/
examples/              small example programs
bench/                 benchmark corpus and tools
  tasks/NN-name/       task.md, tests/*.in and *.out, sol.{py,js,rs,cpp,jelly,th}
  run.py               build, check and time solutions; derive outputs by consensus
  measure.py           paired, randomized timing; summarize_timings.py renders it
  tokens/              tokenizer registry, counter, report generator, syntax probe
  report/              published evidence: tokens, timings, Jelly outcomes
  gen_inputs.py        deterministic test inputs
  prepare_large.py     fetches the large fixtures (release phase-1-fixtures-v1) and checks their SHA-256
  jelly_utf8.py        runs the pinned Jelly interpreter with UTF-8 output on every OS
  test_harness.py      tests for the benchmark tools themselves
docs/decisions/        decision records
docs/research/         syntax probe measurements
```

### The language today (v0)

- Statically typed with full inference. Parameters without annotations are generic: each combination of argument types gets its own compiled copy.
- Python-like meaning with dense syntax: one-space indentation, `f(x)=...` definitions, `c?a:b`, brace lambdas `{_*2}`, method chains where `a.f(b)` means `f(a,b)`, and records and enums with exhaustive `match`.
- Lists, maps, sets, tuples and strings, with a large builtin vocabulary (`freq`, `group`, `sort{key}`, `heappush`, `transpose` and more).
- Values never alias. Assignment copies a value in O(1) through reference counting and copy-on-write, and a value with a single owner is changed in place. There is no null, no pointer and no garbage collector.
- `int` is 64-bit with checked overflow and `float` is 64-bit. Indexes are bounds-checked. Runtime errors stop the program with exit code 101.
- A program is one file. It reads stdin, its arguments and files, and prints or writes files.

### How the compiler works

`source → lexer → parser (AST) → checker → typed IR → C → C compiler → native executable`

- The checker runs soft passes, which defer anything not yet known, then a hard pass that reports errors.
- The C backend specializes every operation for its concrete types. Values are reference counted; temporaries belong to scope frames and are released when their scope ends.
- `thorn run` caches builds by a hash of the generated C, the options and the C compiler.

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

- **The main metric is unmeasured.** No model has been asked to write Thorn yet. Phase 1 measured source tokens and speed only.
- **The spec is a fixed cost.** At about 2,800 tokens, it is nearly as large as all 22 Thorn programs together.
  - Thorn saves about 100 tokens per program against Python, so the spec pays for itself only when a session reads or writes much more code than one small program.
  - The evaluation must therefore include large and multi-step work.
  - Making models learn Thorn more cheaply is part of the problem.
- **Risk of overfitting.** Some builtins (`heappush`, `heappop`, `transpose`) were added while solving the measured tasks.
- **Not measured:** memory use, compile time and Claude's tokenizer, which needs an API key for the token-counting endpoint.
- Hosted CI status is visible on pull requests; see [the workflow](.github/workflows/ci.yml).
- **Missing from the language:**
  - modules: a program is one file
  - recoverable errors: there are only panics
  - number types other than 64-bit `int` and `float`
  - interfaces and concurrency
  - C interop, unsafe code and raw memory
  - a standard library beyond the builtins
- **Performance:** nothing removes reference-counting or copy-on-write work yet (no elision, uniqueness analysis or borrowing). There is no optimizing IR between the typed IR and C.

## Roadmap

### Phase 2: Can models write Thorn?

**Why now.** The main metric, tokens per correct finished task, has never been measured. Every later phase adds language, and without this measurement nobody can tell whether an addition helps. The Phase 1 review reached the same conclusion: validate the next decision on held-out work.

**Goal.** Measure the total tokens a model spends to reach a correct program in Thorn, Python, JavaScript, Rust and C++ on tasks the language was not tuned for, then turn the failures into fixes.

- [x] **CI.** [GitHub Actions](.github/workflows/ci.yml) on Linux, Windows and macOS that runs `cargo fmt --check`, clippy with `-D warnings` and `cargo test --workspace`. On Linux it also runs `bench/test_harness.py` and `bench/tokens/report.py --check`.
- [ ] **Freeze the language.** With the owner's OK, tag the version under test, for example `v0.1.0`. Every evaluation result records the version, and changes made during Phase 2 go into a new one.
- [x] **Held-out tasks.** [30 frozen tasks, three-reference consensus, 20/10 split](eval/README.md#frozen-inputs). The private pack is sealed until the final evaluation.
  - Cover algorithms, text and data processing, numeric code, and small applications such as parsers, state machines and simulations.
  - Include maintenance tasks that change or fix an existing program of a few hundred lines.
  - Use the `bench/tasks` format, with consensus outputs from at least three independent implementations.
  - Split the tasks up front into a development set and a confirmation set. Add no builtins for them.
- [x] **Agent harness**, in [`eval/`](eval/README.md), with offline protocol tests and a disposable native judge preflight. Live model enrollment/calibration is separate. For each task, language and model:
  1. Give the model the task, plus the spec for Thorn.
  2. Compile and run its program on the visible example, then return the errors or the output difference.
  3. Repeat up to a fixed number of attempts, the same for every language.
  4. Grade the final program on the hidden tests.

  Log every request and response, with the token usage the API reports, cached tokens included.
- [ ] **Models.** Use at least one frontier model through an API and two open-weight code models served locally. Pin model versions and sampling settings, and repeat runs to measure variance. Estimate the cost before any paid run and get the owner's OK.
- [ ] **Report** in `bench/report/agent-eval.md`, with the raw data. Give confidence intervals, per model and per task category, for:
  - first-try success rate, and success within the attempt budget
  - total input and output tokens to the first correct program: the headline number
  - the spec's share of those tokens, with and without prompt caching
  - attempts used, and failures by class: syntax, type, runtime, wrong output
- [ ] **Review checkpoint** on the results, with Fable 5.2.
- [ ] **Fix the top failure classes**, such as error messages, spec wording or confusing syntax, then confirm the fixes on the confirmation set.

**Done when** the report and its review are merged. The report must state, per model, whether Thorn lowers tokens per correct finished task against each baseline, and what changes next if it does not.

### Phase 3: Semantics v1

**Goal.** Decide the memory model, type system, error handling and module system that the whole roadmap can rest on, including operating systems, embedded and GPU code, without losing v0's density or safety. Write one decision record per topic in `docs/decisions/`. Each lists the alternatives, the prototypes and the measurements: token cost through the Phase 2 harness, runtime cost through the benchmarks.

Open questions:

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

**Goal.** Match the speed of C++ and Rust on the benchmark set when the algorithms are the same, with competitive memory use and no loss of safety. The proposed target is a geometric mean of at least 0.9× the faster of the two.

- [ ] **Architecture review first** (review checkpoint), covering:
  - an optimizing middle-level IR between the typed IR and the backends (control-flow graph, SSA)
  - which backends: C stays for portability; evaluate LLVM and Cranelift, which would add dependencies
  - fast debug builds, incremental and parallel compilation, and programs of several files
- [ ] **Measure more.**
  - Add peak memory and compile time to `bench/measure.py`.
  - Add matched-algorithm variants where solutions differ, such as 11-spiral.
  - Profile every slow task before optimizing it.
- [ ] **Optimize, guided by the profiles.** Candidates:
  - reference-count elision and in-place reuse, as in Koka's Perceus
  - uniqueness inference to drop copy-on-write checks
  - bounds-check elimination and inlining
  - unboxed records and tuples, string views or a character type, faster hash maps

  Phase 1 suspects: character-by-character string work (05, 09), word splitting and maps (13, 15), and the heap of tuples in Dijkstra (20).
- [ ] **Report** speed, memory and compile time against the Phase 1 numbers, on one idle machine.

### Phase 5: Usable for real software

- [ ] A standard library written in Thorn: collections, strings and Unicode, files and paths, processes, time, JSON, networking (HTTP client and server) and math.
- [ ] C interop, the fastest route to every existing library.
- [ ] Tooling:
  - `thorn new`, `build`, `test` and `fmt`
  - a project manifest and a package manager
  - a formatter that prints the canonical, token-minimal style
  - machine-readable (JSON) diagnostics for agents
  - a language server
- [ ] Flagship programs chosen by the owner, such as a command-line tool and a web server, built in Thorn and measured against equivalents in other languages.

### Phase 6: AI learnability at scale

- [ ] Run the Phase 2 harness on realistic multi-file projects: build, extend, debug and refactor. This also measures debugging and maintenance efficiency.
- [ ] Add more models, and account for prompt caching and long sessions.
- [ ] Find ways for models to learn Thorn more cheaply than reading the spec every session, such as fine-tuning open models on Thorn code.
- [ ] Hold the **review checkpoint** on the final learnability results: the claim the project rests on.

### Phase 7 and later: domains and self-hosting

Each domain gets one flagship program and one measurement, roughly in this order:
1. concurrent servers
2. WebAssembly and web frontends
3. desktop apps, through C interop with GUI toolkits
4. game and audio engines: real time, no hidden allocation, SIMD
5. physics simulation
6. GPU kernels
7. embedded systems, with no allocator and no OS
8. operating-system work: freestanding code, unsafe code, inline assembly

**Self-hosting** comes when the language can carry it. Write a Thorn compiler in Thorn, compile it with the Rust compiler, let it compile itself, and check that both builds behave identically.

## Ideas to test, not decisions

- **Closer to Jelly's density:** tacit (point-free) chains, implicit arguments beyond `_`, vectorized arithmetic on lists, short aliases for common builtins. Adopt only what the Phase 2 harness shows models use correctly.
- **Numeric code**, where n-body loses to minified Python: vector or array arithmetic, shorter field access.
- **Claude's token counts**, from the token-counting API once a key is available.
- **One canonical, token-minimal layout** enforced by a formatter, so models and tools agree.

## Commands

```sh
cargo build --release
cargo run --release -- run examples/squares.th     # also: build, check, emit-c
cargo fmt --all && cargo clippy --all-targets -- -D warnings && cargo test --workspace

# Benchmarks, in a Python virtual environment:
python -m pip install -r bench/requirements.txt
python bench/prepare_large.py                      # download and verify the large fixtures
python bench/run.py check -l th --large            # Thorn against every fixture
python bench/test_harness.py
python bench/tokens/report.py --check              # the token report still matches the sources
python bench/run.py check -l jelly --large         # slow; exits nonzero when a fixture times out
python bench/measure.py --rounds 7 --output bench/.work/local-timings.json   # idle machine only
```

Thorn needs a C compiler: `clang` or `gcc` on PATH, or `python -m ziglang cc` from the benchmark requirements. `THORN_CC` picks one explicitly, and `THORN_CACHE` moves the build cache.
