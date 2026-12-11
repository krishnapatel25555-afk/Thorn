# Phase 3: semantics v1

Phase 3 had to decide the memory model, types, errors, modules and concurrency that the whole
roadmap rests on, without losing v0's density or safety. Each topic has its own record with the
alternatives, the prototype and the measurements:

| Topic | Decision | Spec tokens | Run time vs the v0 code it replaces | Record |
|---|---|---:|---|---|
| Errors | `T!E` results, `x?` passes an error up, `x??y` falls back (also `??continue`, `??break`, `??return`), `match` inspects; bugs still panic | +397 | 0.67 to 0.81 where v1 does less work; 1.20 through eight real calls | [errors](phase-3-errors.md) |
| Memory | values never alias; `&` parameters change the caller's variable in place; tuple assignment into places | +112 | 1.00, and v0's `xs=f(xs)` is no longer quadratic | [memory](phase-3-memory.md) |
| Types | `i8`…`u64`, `f32`; checked overflow with `+% -% *% <<%`; function types `A->R`; interfaces deferred | +224, +145 | 0.80 (wrapping); 1.01 to 1.42 (function values) | [types](phase-3-types.md) |
| Modules | a file is a module: `use a.b as c`, `geo.name`, `_` private, values are constants, no cycles | +121 | none (one merged program) | [modules](phase-3-modules.md) |
| Concurrency | race freedom from value semantics; Lean 4-style shared reference counts (provisional); not prototyped | 0 | +0.7% for the count check (up to +6.1% on one program), against +13.0% for always-atomic counts | [concurrency](phase-3-concurrency.md) |

The spec costs are pinned-tokenizer means against the v0 spec; another 22 tokens went to edits
outside these topics.

## What exists

- **Spec v1** in [spec/thorn.md](../../spec/thorn.md): 3,857 tokens (pinned mean), up from 2,835
  (+1,021, +36.0%). The pilot read an earlier version, 3,766 tokens and 5,151 Claude-native, before
  the review's fixes added 90. Every v1 example in the spec runs in the golden test
  `tests/v1/run/spec_examples.th`.
- **Prototypes behind `--v1`** in the compiler, with golden tests in `tests/v1/` (20 run, 101 fail,
  12 panic). Every v0 golden test and benchmark solution also runs under `--v1` and must give the
  same result.
- **A migration path**: [docs/migration-v1.md](../migration-v1.md). All 22 benchmark solutions and
  every golden and example program behave the same under `--v1`. Five things v0 accepted are
  compile errors in v1, each with its fix in the error; two spellings that no working v0 program
  can use, `(int)` and names such as `u8`, now mean something. v1 is not the default yet; making it
  so is a change to the driver and the spec's first paragraph, which is the owner's call.

## Evidence

- **Tokens.** The [syntax probe](../research/syntax-probe.md) measured every syntax choice against
  its alternatives with the seven pinned tokenizers. Each record cites its rows. The probe compares
  spellings. Semantic alternatives are argued in the records, not measured. The
  [memory](phase-3-memory.md) record sets second-class `&` parameters against Rust's borrowing and
  a shared reference type, and exclusivity per variable against Swift's disjoint fields; the
  [errors](phase-3-errors.md) record sets results against Zig's inferred error sets.
- **Run time.** [phase3-runtime.md](../../bench/report/phase3-runtime.md): the 22 benchmark programs
  run at main's speed in v0 and v1 mode (geometric means 1.005 and 1.003). Where the v1 code does
  less work, it is faster: `int(w)??0` 0.67, `u32` hashing with `*%` 0.80, results within inlined
  calls 0.81. Two features cost time: calls through function values, 1.42 when the calls are
  independent (1.01 in a chain of dependent calls), and results passed up through eight real
  calls, 1.20, half of it from the stack protector that Ubuntu's GCC adds. Measuring found two more
  costs in results, a CPU stall on their tag and error messages built for `??` to drop; both were
  removed.
- **Memory safety.** Every golden program, benchmark solution (with the generated large inputs) and
  feature pair, 276 builds in v0 and v1 mode, ran clean under GCC's AddressSanitizer and
  UndefinedBehaviorSanitizer (which, in GCC, does not check float-to-int conversions), with the
  expected output and exit code, last at `646d08b`, after the max-effort review's fixes. The golden
  part of that check is one command ([AGENTS.md](../../AGENTS.md#commands)), and the golden suite
  also runs every program under the debug allocator; a script outside the repository runs the large
  inputs and the feature pairs. This shows that these programs are clean, not that the compiler is:
  the max-effort review found memory errors in other programs, and four kinds are still open
  ([its section](#a-max-effort-review-stopped-early)).
- **Learnability.** [phase3-pilot.md](../../bench/report/phase3-pilot.md): Claude Haiku 5.5 and
  Sonnet 5.5 wrote programs for seven tasks with each spec, from the spec alone. Sonnet passed all
  of them on the first try; Haiku passed 6 of 7 on the first try with each spec. No failure came
  from a v1 feature: in the main run, every failure was a Python spelling (`and`/`or`,
  `a if c else b`), and parse errors now name the Thorn spelling of each. v1 programs were shorter
  mainly on 07-expressions, the parser whose errors pass through every level (by 19.5% and 14.3%);
  without it, they were 3.3% longer for Haiku and 1.3% shorter for Sonnet. The 14 v1 answers used
  `??` 4 times, `?` and modules twice, fixed-width numbers and `&` once, and function types never,
  so the pilot says little about those three. The tasks were written by the features' author and
  are not held out. The pilot also measured Claude's tokenizer for the first time: Thorn uses 41.8%
  fewer tokens than Python and 62.0% fewer than Rust.

## The main open risk: the spec

The v1 spec the pilot read cost 1,330 more native tokens per task to read than v0. On the pilot's
short tasks, v1's shorter programs and shorter reasoning did not win that back. For Sonnet, which
solved every task with both specs, tokens per correct program rose 18.8%: that is the spec's cost.
Haiku's rose 19.7%, but mostly because it solved one task fewer with v1; its task tokens rose 2.6%.
This is the pattern Phase 2 found for v0 against other languages. The spec is a fixed cost per
session, so it pays off only on longer work, which the
[long-session study](https://github.com/skylarryan212-maker/Thorn/issues/12) is meant to measure.
Each feature's spec tokens are listed above so they can be weighed against its use. Two ways to cut
the cost are worth measuring next. One is a core spec with sections a model reads only when a task
needs them, since most tasks use one or two v1 features. The other is the cheaper ways to learn that
Phase 6 lists.

## Deferred, and to which phase

| Question | Where it is decided |
|---|---|
| Removing the remaining reference counting of locals and loop variables (Perceus, borrow inference) | Phase 4 |
| Clearing only the temporaries that need it, without taking their address (the `results_deep` cost) | Phase 4 |
| Separate compilation; whether exported functions then declare their types and the top-level variables they reach | Phase 4 architecture review |
| Checking functions that nothing calls, so a library can be checked alone | Phase 4 architecture review |
| Interfaces and user-defined places (`for x in tree`, `t[k]+=1`, `&t[k]` on a library's own collection) | before Phase 5's standard library |
| Errors across modules, typed builtin errors, recoverable forms of `pop` on empty and wrong-length unpacking | Phase 5 standard library |
| Unsafe code, raw pointers, C interop; record layout, fixed-size arrays, bytes, a pointer-sized integer | Phase 5 |
| Packages and a manifest | Phase 5 |
| A check for changes to a loop variable or `match` binding that nothing reads afterwards | Phase 5 tooling, with unused variables |
| A message for stack overflow (today the program dies of a signal; `thorn run` exits 1) | Phase 5 |
| Reference types for shared mutable structures with identity, and closures with changing state | when a flagship program needs them; revisits `&` exclusivity and concurrency |
| Threads, tasks, channels, asynchronous I/O; the shared path of the count design, biased counting | Phase 7, concurrent servers |
| Arenas, allocators, a no-allocation mode (copy-on-write counts as allocating) | Phase 7, real-time and embedded |
| Saturating arithmetic; `+%=` and other compound wrapping assignments | when a program needs them |

## Review

AGENTS.md requires an independent review of the memory model and type system before spec v1 is
merged. Two reviews by Fable 5.2 (`claude-fable-5-2`) were given the code, the data and the
reproduction commands, not the records' conclusions, and asked to attack the design, the evidence
and the fairness of the comparisons. Both reached **approve after fixes**. Everything they found
was fixed or answered on this branch. A third review, by one reviewer at its maximum effort, was
stopped early and left findings open; the last section below lists what it fixed, what it did not,
and what it never reviewed.

### Design and soundness

The reviewer tested about 90 aliasing programs, about 150 arithmetic cases across all widths (288
wrapping results against an independent 128-bit reference), function values, errors, modules and 54
differential v0 programs, under ASan, UBSan and the debug allocator. The rules of `&`, results,
fixed-width numbers and function values held. The findings:

| Finding | Severity | What was done |
|---|---|---|
| `x=f(k)??continue` (also `??break`, `??return`, and a v0 `match` arm that leaves the loop) released a moved temporary a second time, so a string, list or record variable shared or held freed memory. Main has the v0 form of the bug. | blocking | fixed in `8e0ff6c`; tests with strings, lists, maps, records and tuples fail on main |
| The main file could change a module's value through an element, field, method or `&` | should fix | module values are constants, `40b9792` |
| A `&` argument that needed a wider number type crashed the compiler | should fix | an error naming both types, `2e132d1` |
| A literal argument did not take its parameter's declared type (`h(5)` for `h(x:u8)`) | should fix | fixed, `4356893`; inside literal lists, tuples and maps, `09ce961` |
| `?` and `??` catch only the operation they follow, which the spec did not say; `match int(s):` gave a confusing error | should fix | a spec sentence; `match` with `Ok`/`Err` arms catches failures, `8378403`; on a stored result all three act on the result, `e042a3e` |
| Errors for other languages' spellings (`try`, `.unwrap()`, `import`, `&mut`, `geo::area`, `Result<..>` and more) and some misleading messages | should fix | each names the Thorn spelling, `e662cee` and `87fdebf`; a one-line body may be a statement, `inc(&n)=n+=1`, `eca23aa` and `9830e8d` |
| `&` exclusivity is per variable, so swapping two elements took three statements | design | tuple assignment into places, `xs[i],xs[j]=xs[j],xs[i]`, `eca23aa`; disjoint fields stay refused ([memory](phase-3-memory.md)) |
| The `&global` rule blamed the wrong function, and it is whole-program | design | the error names the reader and the path, `73d0720`; separate compilation deferred to the Phase 4 review |
| Closures cannot hold changing state; a reference type is undecided | design | recorded as the open question in [memory](phase-3-memory.md) and [concurrency](phase-3-concurrency.md) |
| Interfaces and user-defined places are needed before the standard library; uncalled functions are not checked | design | deadline set to before Phase 5 ([types](phase-3-types.md)) |
| Errors do not compose across modules; builtin errors are English text; some bad data cannot be caught | design | deferred to the standard library ([errors](phase-3-errors.md)) |
| Layout, arrays, bytes and pointer-sized integers unsettled; copy-on-write allocates unseen | design | deferred to Phase 5; copy-on-write listed with the allocating operations |
| Main's function silently beat a module's method of the same name | minor | an error, `8d15db3`; the spec examples test had relied on it unknowingly |
| `<<%` stopped the program at a count of the width or more | minor | gives 0, the wrapped result, `3790d6d` |
| `u8("x")` reported `int()`; `float(n)??0.0` passed but `int(b)??0` did not for a `u8` `b` | minor | parse errors name the type, `3790d6d`; every conversion can be caught, `8378403` |
| A list of results used as a statement passed | minor | an error, `8378403` |
| `sum` of `[u64]` and `[f32]`, and loop variables as copies, differed from the spec | minor | the spec says both |
| `_` does not hide record fields; module values run at load; no `+%=`; `u32+i32` and `u64+float` are errors; `f32(1e300)` is `inf`; a stored result may go unread; `&` on a loop copy; `&m[k]` inserts `k`; stack overflow has no message | minor | recorded in the records as known limits, and in the table above |

The reviewer also found claims the evidence did not support, now corrected: "every early exit" in
the errors record, "only the module can change its values" in the spec and the modules record, "an
error that names the fix" for every `&` rule, "a literal takes the type it meets", "constrained
generic code works" without the whole-program caveat, "without redesign" for concurrency, and
"except four cases" for the migration. AGENTS.md's rule that generated C has no undefined behavior
was broken by the use-after-free until `8e0ff6c`; the sanitizer run above is the evidence that it
holds now.

### Checking the fixes

Each reviewer then checked the branch at `6e9c750` against its own findings, with its own
reproducers and reruns rather than this record's account.

**Evidence: approve.** Every archived number recomputes. Rerunning all nine pairs gave ratios within
0.01 of the archived ones, apart from `inplace`, whose time is mostly start-up. The reviewer found
three minor errors, now corrected:
- The pairs' token counts included their header comments, which flipped two statements.
- The pilot report gave a stale spec figure.
- 7.24 was rounded to 7.3.

It also noted two things the records now disclose. The per-topic spec costs come from a hand
attribution of the spec diff; the total is exact, and the reviewer's own attribution of four topics
came within 12 tokens of each. And only the golden part of the sanitizer sweep has an archived command.

**Design: approve after fixes.** Every first-review finding is fixed or documented:
- 30 routes to change a module's value are refused.
- 22 variants of the use-after-free run clean under the sanitizers and the debug allocator.
- 288 wrapping results still match a 128-bit reference.
- 72 differential programs show v0 mode unchanged from main.

But one fix had introduced a wrong meaning, and the reviewer found smaller gaps:

| Finding | Severity | What was done |
|---|---|---|
| `match xs[0]:` on a list of results matched the index, so a stored `Err` took the `Ok` arm (from `8378403`); `?` and `??` had the same problem, seen as type errors | should fix | all three act on a stored result, `e042a3e` |
| `Ok(c)` on a `()!str` produced C that did not compile | minor | an error that suggests `Ok(_)`, `fd18563` |
| Literals inside a list, tuple or map argument did not take the declared types | minor | they do, `09ce961` |
| The spec allows a statement as a one-line body, but `return` and `for` did not parse | minor | any statement a line can hold, `9830e8d` |
| `f(x)=y=x+1` compiled and did nothing | minor | an error for a function that ends by setting its own variable, `03730cc`; the migration guide lists it |
| Tuple assignment's evaluation order was not written down | minor | the memory record states it; `assign_places` tests it |
| Messages still generic for `try:`, `catch`, `int?`, `int\|None`, `fn(int)->int`, `xs:&[int]`, `.wrapping_add`, `.into()` and a bare module name | minor | each names the Thorn form, `87fdebf` |
| Semantic alternatives were not argued in the records | minor | the memory record already argued two: second-class `&` parameters against Rust's borrowing and a reference type, and exclusivity per variable against Swift's disjoint fields; the errors record now argues the third, Zig's inferred error sets |

**Second check, of `d5d8710`.** Both reviewers then checked the branch with these fixes. The
evidence review approved; its one note, that its own spec attribution covered four of the five
topics, is now said above (`4a86951`). The design review approved: every finding in the table above
is fixed. Its attacks on the new rules found no wrong meaning: 33 programs on the order in which the
checker learns an element type, 32 on the lost-store error, and the new hints on programs that use
names such as `try`, `fn` and `def` as their own. 97 golden, example and benchmark programs ran clean
under the sanitizers, and 71 differential programs showed v0 mode unchanged from main, apart from a
help line ("this program is Thorn v1") added to two errors. It reported five minor points, all fixed
since:

| Finding | What was done |
|---|---|
| A list or map of results has no lookup that catches a missing index or key, which the spec did not say; `m[k]??Err("missing")` gave a bare type error | the spec says that a bad index panics (8 tokens); the error explains the rule and suggests `k in m`, `9ec5c1d` |
| The lost-store error refused a check that ends with `n=int(s)?` | allowed in a function declared to return no value; the help names both fixes, `d4f4fb3` |
| Literal map keys and `set(...)` did not take declared types | they do, and a literal key widens to `float` as a list element does, `9f30b8b` |
| A one-line body could not hold `;` or a block statement | `;` separates statements there too, `fddae7b`; a block statement still starts its own line, as everywhere |
| Still generic: an inline `catch`, `let`, `fn`, `def`, and a bare type or variant of a used module | each names the Thorn form, `cf78b65` |

While the reviewers worked, one more problem in `e042a3e` turned up: it decided on the first pass
that saw the index, so a list whose element type only later code gives failed to compile
(`rs[0]??0` before `rs.push(Err("x"))`). The checker now waits until the type is known (`d6d6e48`).
And several hints for other languages' spellings name a form that only v1 has; in v0 mode, the
default, they now say to compile with `--v1` (`1e2fefe`).

### Evidence and fairness

| Finding | What was done |
|---|---|
| The `wrapping` pair's v0 code used `%4294967296`, slower than the `&0xFFFFFFFF` a v0 programmer writes (blocking) | v0 uses the mask; the ratio is 0.80, not 0.51 |
| "No v1 feature is slower" did not generalize: independent calls through function values and results through real calls cost more (blocking) | new pairs `dispatch_calls` (1.42) and `results_deep` (1.20); the claim is replaced by the measured costs |
| The pairs ran for 2 to 11 ms, about 2 ms of it process start-up | resized to 0.15–0.5 s, sizes read at run time, outputs checked against Python |
| `small_results` mixes results with narrow types | said wherever it is cited |
| Haiku's +19.7% tokens per correct program comes mostly from one fewer correct answer | the pilot report and this record say so |
| "5% shorter" rests on one task; no evidence on `&`, function types or fixed width | stated with the per-task numbers and feature counts |
| The concurrency measurement had no control, no archived rounds, 11-spiral dominating the atomic mean, and only the unshared path; biased counting and the allocator were not considered | remeasured with an identical-program control and every round archived; decision 2 is provisional; alternatives and gaps listed |
| Probe gaps: v0's mask and concatenation spellings, wrapping by default | added to the probe; the records cite them |
| Provenance: pilot tasks not held out; unarchived checks; an idle threshold exceeded; spec tokens not summing | each stated or removed; the idle figures are from the archived runs |

### A max-effort review, stopped early

After both reviewers approved, the owner asked for one more review of the whole branch by a single
Fable 5.2 reviewer at its maximum effort, which would also fix what it found. The reviewer split the
work among seven helper agents of its own. A usage limit stopped them after about half an hour, when
only the one on the memory model had finished. Resumed alone, the reviewer fixed five findings, and
the owner then asked it to stop and report. The review is therefore partial: by its own verdict,
the branch does not yet count as reviewed by it. The working model (Claude Opus 5.5) checked its
fixes and ran its findings again at `646d08b`; no second reviewer has looked at the fixes.

**Fixed**, each with golden tests that fail before the fix and pass after it (the `s+=s` test fails
only under the sanitizers):

| Finding | Severity | Commit |
|---|---|---|
| A function changed its caller's value, or corrupted the heap, through a plain parameter: the backend's list of the parameters a function changes missed changes in an index, a loop header or a nested block. Also on main. | blocking | `8950268` |
| A type used only in a nested block was never declared, so the C did not compile | should fix | `8950268` |
| `xs=add(xs,int(w)??continue)` emptied `xs`: the value was handed over before a later argument left the statement | blocking | `9037b1e` |
| `s+=s`, and the same for an element, a map value or a field, read freed memory. Also on main. The debug allocator, which missed it, now always moves a block that grows and poisons the old one. | blocking | `4478ac2` |
| A pattern that stores into the matched variable (`match t:` with an arm `Node(t,v,_)`) bound the later names from the new value or from freed memory. Also on main. | blocking | `43ff5e0` |
| A top-level pattern name that a function reads became a hidden second variable; it is now an error, as it already was for a loop variable. Also on main. | should fix | `646d08b` |

**Found but not fixed.** The review stopped before their turn. Each still happens at `646d08b`; the
security issue was found by reading the code, not by an exploit. The last column says where each is
tracked.

| Finding | Severity | Issue |
|---|---|---|
| An operand evaluated first is read after a later operand's side effects. In v1, six programs such as `m[drop(&xs)]+=xs[0]` use freed memory. In v0, also on main, `for i in range(xs.len,xs.pop())` and `ys[ys.len-2:ys.pop()]` give wrong results, and `ms[i()][k()]=5` calls `k()` before `i()`. | blocking | [#16](https://github.com/skylarryan212-maker/Thorn/issues/16) |
| A list's allocation size overflows: `xs=[0]*(1<<61)` writes past its buffer, and so does `range(1<<62).map{_}`. Also on main. | blocking | [#17](https://github.com/skylarryan212-maker/Thorn/issues/17) |
| `"{x:.100f}"` with `x=1e308` reads past a stack buffer in the runtime's float formatting. Also on main. | blocking | [#17](https://github.com/skylarryan212-maker/Thorn/issues/17) |
| Indexing a string that ends in a broken UTF-8 lead byte reads past its end: `s[-1].len` gives 3, or 2 under the sanitizers, instead of 1. Also on main. | should fix | [#17](https://github.com/skylarryan212-maker/Thorn/issues/17) |
| `??continue` and `??break` in a `while` condition: the checker treats the condition as outside the loop and the backend as inside it, so `while (int(w)??continue)>n:` inside a `for` never ends, and `??break` leaves only the `while` | should fix | [#20](https://github.com/skylarryan212-maker/Thorn/issues/20) |
| A security issue in the driver. Also on main. | should fix | reported privately, as [SECURITY.md](../../SECURITY.md) asks |
| A pattern name used before its variable's first assignment gives "unknown name" in the function that reads it, with an unrelated suggestion. Also on main. | minor | [#20](https://github.com/skylarryan212-maker/Thorn/issues/20) |
| `x=f(x)` hands the value over only for a local: when a function also reads a top-level `x`, a call to an `f` that changes its argument copies `x` first, so a loop of such calls takes quadratic time. The spec says that `xs=f(xs)` works in place whenever the caller's copy is the only one. | minor | [#20](https://github.com/skylarryan212-maker/Thorn/issues/20) |

**Suspected by the review, then confirmed** by the working model at `646d08b`, which also graded
them:

| Finding | Severity | Issue |
|---|---|---|
| `thorn build prog`, for a source file without an extension, writes the executable over the source. Also on main. | should fix | [#18](https://github.com/skylarryan212-maker/Thorn/issues/18) |
| `hash_float` converts to `int64_t` before its range test, so a float key of 2^63 or more, NaN or infinity in a set or map is undefined behavior; `1e300` trips GCC's `-fsanitize=float-cast-overflow`. Also on main. | should fix | [#19](https://github.com/skylarryan212-maker/Thorn/issues/19) |
| GCC's `-fsanitize=undefined` leaves out `float-cast-overflow`, so the sanitizer runs in this record do not check float-to-int conversions | should fix | [#19](https://github.com/skylarryan212-maker/Thorn/issues/19) |
| Floats do not always print in the shortest form that round-trips, as the spec says they do: 2^-24 prints as `5.9604644775390625e-08`, where `5.960464477539063e-08` round-trips. Also on main. | should fix | [#19](https://github.com/skylarryan212-maker/Thorn/issues/19) |
| A `u64` shift count of 2^63 or more panics with the count printed as a negative number | minor | [#19](https://github.com/skylarryan212-maker/Thorn/issues/19) |
| An empty `THORN_CACHE` makes `thorn run` fail. Also on main. | minor | reported with the security issue |

**Suspected but not checked at the original stopping point** ([#21](https://github.com/skylarryan212-maker/Thorn/issues/21)):
- Which of two panics in one C call is reported may depend on the order in which the C compiler evaluates arguments.
- Speed: `operands` rescans the remaining operands for each one, which may be quadratic on long literals; `fold` copies an accumulator that its lambda changes; and `function()` searches the functions linearly on every lookup.

The review also suspected that AGENTS.md and this record disagree on the spec's size; they do not
(3,857 in both).

The [bounded follow-up review](phase-3-followup-review.md) records the subsequent checklist, fixes, before/after counts, two-compiler replay and remaining limits. The list below is the historical stopping point of the original review.

**Since then:** [#22](https://github.com/skylarryan212-maker/Thorn/pull/22) fixed the findings tracked in #16 to #20. For the last row of the first table it documents the limit on handing over top-level values instead of removing it. [#23](https://github.com/skylarryan212-maker/Thorn/pull/23) closed #21. The tables above are left as the review found them.

**Not reviewed**, so unconfirmed issues may remain in each ([#21](https://github.com/skylarryan212-maker/Thorn/issues/21)):
- **Checker:** about 3,900 of `check.rs`'s 5,186 lines.
- **Not read at all:** `check_builtins.rs`, `types.rs`, `modules.rs` (including path traversal through `use`), the lexer, the parser, `diag.rs` and `format.rs`.
- **Python tooling:** `bench/` and `eval/phase3/`.
- **Documents:** the reports and the other decision records.
- **Earlier fixes:** the fixes for the earlier reviews were not checked again.
- **Read but not tested:** the backend, the runtime, the driver and the spec were read in full, but only the memory model was tested systematically. Errors as values, numbers and formatting, functions, types and modules, compiler robustness, and the tooling and evidence claims were not fuzzed.

**Checks after the fixes**, at `646d08b`:
- fmt, clippy (also against the minimum Rust version), and the release and debug test suites pass, and each of the five commits passes on its own.
- Under AddressSanitizer and UndefinedBehaviorSanitizer, the golden suite passes with all 197 builds instrumented. The wider sweep of every golden program, benchmark solution with its large inputs, and feature pair ran clean in all 276 builds.
- The fixes change the C of the timed programs slightly; [phase3-runtime.md](../../bench/report/phase3-runtime.md) says how.
- The pilot's 62 answers grade the same as with `1e2fefe`.
