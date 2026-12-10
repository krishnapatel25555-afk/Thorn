# Phase 3: errors

**Decision.** A function that can fail returns a result `T!E`, `Ok(v)` or `Err(e)`, where `e` is
any type. Postfix `x?` passes an error up; `x??y` replaces it with a fallback, which may also be
`continue`, `break` or `return x`. Results must be used, and so must lists and tuples of them. Bugs
still panic (exit code 101). Bad data (a malformed number, a missing key or index, a failed `read`
or `write`) panics too, unless `?`, `??` or a `match` with `Ok`/`Err` arms takes the expression:
then the failure is an `Err(str)`, which `?` passes up, `??` replaces and `match` inspects. Each
catches only the operation it follows: in `m[k][i]??0`, a missing `k` still panics, and
`(m[k]??[])[i]??0` covers both. A value that is already a result is what they act on: for `rs[i]` on
a list of results, `??` falls back on the stored error, and an index out of range still panics. So a
list or map of results has no lookup that catches a missing index or key; `k in m` tests it first.
Spec v1, Errors section; prototype behind `--v1` (commit `ef13f3d`), with the review's fixes in
`8e0ff6c`, `8378403`, `e042a3e`, `d6d6e48` and `9ec5c1d`.

## What it replaces

v0 could only panic, so a program that had to survive bad input checked it first
(`w.isdigit?int(w):0`) or returned sentinels (`-1`), which nothing forces the caller to check.
Every domain on the roadmap needs recoverable errors: servers, file tools, parsers. The objective
asks for errors caught before the program runs, so failure must be visible in types and at call
sites.

## Alternatives, measured

Mean tokens over the seven pinned tokenizers, from [the syntax probe](../research/syntax-probe.md)
(sections "Phase 3"):

| Task | Thorn v1 | Others |
|---|---:|---|
| pass a parse failure up | `x?` 19.14 | prefix `try` 19.14, Python's implicit exceptions 20.71, Rust 50.43, Go 85.86 |
| use 0 when a number does not parse | `??` 7.29 | `?:` 7.29, Zig `catch` 8.29, method `.or()` 8.43, Rust `unwrap_or` 11.43, Python try/except 17.57 |
| skip lines that do not parse | `??continue` 16.43 | Zig `catch continue` 16.43, Python 26.29, Rust let-else 28.14 |
| replace a failure with a message naming the input | `??return Err(..)` 13.43 | Rust `map_err` 23.29, anyhow `context` 22.29, Python `raise from` 27.29 |
| inspect a failure | `match` `Ok`/`Err` 21.0 | Python try/except 22.14, Rust `match` 30.14 |
| write the type | `int!str` 8.71 | Zig order `str!int` 8.71, `Result[int,str]` 10.14, Rust 15.86 |
| fail with a message | `return Err(..)` 11.57 | a `fail`, `raise` or `throw` keyword or an `err()` call 11.14 |

- **Unchecked exceptions** (Python, C++, Java's unchecked kind) cost about the same tokens to
  propagate, but failure is invisible: nothing at a call site or in a signature says that a call can
  fail, so nothing checks that a failure is handled. Rejected. Swift's `throws` and `try` make them
  visible, which is the design chosen here with other spellings.
- **Multiple returns** (Go) cost 4.5 times the tokens of `?`. Rejected.
- **Rust's `Result` and `?`**: v1 takes the mechanism with shorter spellings, and leaves out
  `Option`, `map_err` and the `From` conversions. `T!()` with `Err(())` marks a missing value, `??`
  gives defaults, and `??return Err(..)` changes the error, so they cost no extra spec tokens.
- **Zig's error unions** are the closest design, but Zig's errors are names without data; v1's
  can be any value, usually a message. Zig also infers a function's error set from the errors it can
  return, so `try` composes across functions with different errors. v1 does not infer error types:
  a set of names cannot hold a message, and a function's error type stays visible to the reader. The
  cost is the composition problem listed under "Not decided here". Zig writes `E!T`; v1 writes `T!E`, which costs the same
  tokens and reads like Rust's `Result<T,E>`, which models have seen far more often. Zig's `catch`
  became `??`, one token cheaper.
- **A `fail`, `raise` or `throw` keyword** would save 0.4 tokens per early failure, but `Err` is
  needed anyway to build and match results, and as a function's last expression it needs no
  `return`. A keyword would be a second spelling of the same thing.
- **Separate safe APIs** (`get` beside `[]`, `try_int` beside `int`) would add a name per
  operation. v1 reuses the expression: `xs[i]` panics as before, `xs[i]?` and `xs[i]??0` recover.
  A bad `int(s,base)` base stays a panic, because that is a bug in the program, not bad data.

Two details came from writing the spec. A plain value returned from a fallible function means
`Ok`, so the happy path is written as in v0. `x?` is the error pass-up only when the next token
cannot start an expression; otherwise `?` begins `c?a:b`, as in v0, so no v0 program changes
meaning. `f(x)?-1` therefore starts a conditional, and without its `:` it is a compile error whose
help says to write `(f(x)?)-1` (`tests/v1/fail/ternary_needs_colon`).

## Prototype and tests

Results are C structs held by value: a tag and a union of the two payloads. `?` leaves through the
function's ordinary return path, which releases every live reference. Golden tests
`tests/v1/run/errors`, `error_paths` (early exits with live temporaries, checked by the debug
allocator for leaks), `quiet_fallbacks` (every recoverable failure under `??` and under `match`),
`match_failures`, `conversions_fallible` and `stored_results`. Fail tests cover an ignored result or
list of results, `?` on a plain value, mismatched error types, a non-exhaustive match, a fallible
lambda used as a sort key, a name bound to `()` (`Ok(c)` on a `()!str`), a result as the fallback for
a stored result (`m[k]??Err(..)`) and a function declared `()!str` that ends with a value; panic tests
cover the bugs that stay panics, `?` at top level (exit code 1) and an index past the end of a list
of results.

**A wrong meaning, found when the design reviewer checked the fixes.** Letting `match` catch the
failure of the operation it follows (`8378403`) made `match xs[0]:` on a list of results match the
index, so a stored `Err` took the `Ok` arm; `?` and `??` had the same problem all along, where it
showed as type errors. `e042a3e` makes all three act on a stored result, as described above. It
decided on the first pass that saw the index, so a list whose element type only later code gives
(`rs=[]`, then `rs[0]??0`, then `rs.push(Err("x"))`) took the catchable path and failed to compile;
the checker now waits until the type is known (`d6d6e48`). The reviewer's second check found that
the spec did not say that the index then panics; it does now (`9ec5c1d`).

**A memory bug, found by the design review.** `x=f(k)??continue` in a loop, after an iteration that
succeeded, released the value's temporary a second time: the earlier success had moved its
reference into `x` without clearing it, and the `continue` path released every live temporary. For
a string, list, map or record, `x` then shared or held freed memory. The same happened in v0 when a
`match` arm left the loop, so main has the bug too. Every `??continue` test bound an `int`, which
has nothing to release, so no test saw it. A moved temporary is now cleared as its reference moves
out (`8e0ff6c`); `diverging_fallbacks` and `tests/run/match_diverging` cover strings, lists, maps,
records and tuples in every position, and fail on main.

## Costs

- **Spec:** +397 tokens (pinned mean), the largest of the v1 features: the type row, the `??` and
  `x?` operators and the Errors section. The pilot read the first 335; the review's fixes added 62,
  saying that `match` catches failures too, that each operator catches only the operation it
  follows or the error of a stored result, where a bad index panics, and that a list of results
  cannot be ignored.
- **Run time** ([phase3-runtime.md](../../bench/report/phase3-runtime.md)):
  - Through two calls that the C compiler inlines, results take 0.81 times as long as v0's sentinel
    code (`results`), and `int(w)??0` 0.67 times as long as `w.isdigit?int(w):0` (`parse`).
  - Through eight real recursive calls, results take 1.20 times as long as sentinels
    (`results_deep`). An `int!str` is 16 bytes and comes back in two registers, but every call also
    clears a 16-byte temporary on the stack (the generated C zeroes temporaries with `memset`). Taking
    the temporary's address for that gives the function a stack-protector check, which Ubuntu's GCC
    adds by default; the v0 version gets neither. Without the stack protector the ratio is 1.10.
    Clearing only the temporaries that a later path could release, without taking their address, is
    Phase 4 work.
  - `small_results` (0.66) mixes results with narrow types and wrapping, so it isolates neither.
  - The first measurement found two hidden costs. A one-byte tag followed by padding made the CPU
    stall on every result, and `??` built error messages that it then dropped. Before the fixes
    (commit `338e520`), at the sizes now used, `results` took 5.5 times and `small_results` 7.2 times
    as long as the sentinel code, and `int(w)??0` 1.7 times as long as the v0 check
    ([phase3-compare-fixes.json](../../bench/report/phase3-compare-fixes.json)).

## Evidence from the pilot

None of the 8 failed attempts in [the pilot](../../bench/report/phase3-pilot.md)'s 56 trials came
from a v1 feature. On 07-expressions, a parser whose errors pass through every level, v1 programs were 19.5%
(Haiku) and 14.3% (Sonnet) shorter than v0 programs. `??` appeared in 4 of the 14 v1 answers, and
`?` in both 07 answers. One sample per cell, on tasks written to need these features and not held
out from their design; these are signs, not proof.

## Not decided here

- Shorter ways to add context to an error, and stack traces. `??return Err("bad port {s}")` covers
  the common case, a message that names the input; keeping the original message as well takes a
  `match` today.
- **Errors across modules.** `?` needs the same error type on both sides, and the only conversion is
  `??return Err(..)`, which drops the original error. An enum works within a program; conventions
  and conversions belong to the standard library (Phase 5).
- **Builtin failures are English strings** (`"key not found: 'q'"`). Programs that match on them would
  break when a message changes; typed builtin errors come with the standard library.
- **Some bad data has no recoverable form:** unpacking a list of the wrong length (`n,w=line.split`),
  `pop` on an empty list, `ord("")`, `min([])`. They panic, with or without `?`.
- **A result stored and never read** (`r=f(x)` alone) is not an error; only a result used as a
  statement is. Unused variables are not checked yet.
- Isolating a panic, for example one request in a server (Phase 7). Panics stop the program.
