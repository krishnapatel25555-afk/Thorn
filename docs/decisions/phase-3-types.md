# Phase 3: types

**Decisions.**
1. Fixed-width numbers `i8` `i16` `i32` `u8` `u16` `u32` `u64` `f32` beside `int` (`i64`) and
   `float` (`f64`), with rules that keep ordinary code unannotated (commit `0aa18ce`).
2. Overflow is checked by default and stops the program. `+% -% *% <<%` wrap (`<<%` by the width
   or more gives 0). Saturating arithmetic is not added yet.
3. Function types `A->R` and `(A,B)->R`, so different functions can share a list, a map, a field
   or a variable. A function that never meets another stays a direct call (commit `872e0ad`).
4. Generic code stays as in v0: a parameter without a type is generic, and each combination of
   argument types gets its own compiled copy. Interfaces are deferred.
5. Signatures are optional everywhere, at module boundaries too, while the compiler sees the whole
   program.

All behind `--v1`; v0 programs mean the same under it ([migration guide](../migration-v1.md)).

## 1. Fixed-width numbers

Systems code, binary formats, hashing, graphics and embedded work need exact widths; v0 had only
64-bit `int` and `float`. The rules aim to stop silent loss of value without making ordinary code
noisy:

- A literal takes the type it meets and must fit it at compile time (`b+300` with a `u8` `b` is an
  error), including an argument whose parameter declares a type, also inside a literal list, tuple,
  map or set (`h(5)` for `h(x:u8)`, `h([1,2])` for `h(xs:[u8])`, `h({1:2})` for `h(m:{u8:int})`; the
  reviews found these missing, fixed in `4356893`, `09ce961` and `9f30b8b`). A literal stored in a
  variable without a type is an `int` or `float`, as in v0, so `s=0;s+=b` sums bytes in an `int`
  instead of overflowing at 255. A literal map key or set element widens to `float` when it meets
  one, as a list element always has (`m={1:2};m[1.5]=3`); v0 refuses that for keys and sets.
- A value converts implicitly only when every value converts exactly (`u8` to `int`, `i16` to
  `f32`). v0's `int` to `float` rule is the one exception. Other mixes are errors whose help names
  the conversion; `T(x)` converts with a range check at run time, which `?`, `??` and `match` can
  catch. The type of a mix is always one of its two types, never a third: `u32+i32` is an error whose
  help says to convert both with `int(x)`, although `int` holds both, and `u64+float` is an error
  although `int+float` is allowed.
- `sum` of narrow integers is an `int`; numpy and Julia also widen sums of small integers to 64 bits.
  Other lists sum in their own type: a `[u64]` in `u64`, since `int` cannot hold every `u64`, and a
  `[f32]` in `f32`.
- `f32(x)` rounds, so a value past `f32`'s range becomes `inf`, as IEEE 754 rounding defines; a
  literal past it is a compile-time error.

The names: `u8 i32 u64 f32` cost 19.0 tokens in the probe's annotation, against 18.43 for
`byte int32 uint64 float32`. The short names won despite costing 0.6 tokens more there. They are
what Rust and Zig write, so models know them, and they are regular: a sign letter and a width. Each
costs one to three tokens, depending on whether a vocabulary splits the digits (Qwen, Mistral and
StarCoder2 do).

## 2. Overflow

| Alternative (probe: one 32-bit FNV-1a step) | Tokens |
|---|---:|
| wrapping by default, Thorn spelling (`h=(h^b)*p` with a `u32` `h`) | 8.0 |
| `*%` (Zig) | 9.0 |
| `&*` (Swift) | 9.0 |
| C unsigned arithmetic | 10.14 |
| method `wmul` | 10.29 |
| v0, 64-bit arithmetic masked with `&0xFFFFFFFF` | 12.0 |
| Rust `wrapping_mul` | 12.57 |
| Python, masked by hand | 15.57 |
| v0, `%4294967296` | 16.0 |

- **Wrapping by default** (Java, Go, C's unsigned types, and Rust in release builds) is the cheapest
  spelling, one token less per wrapping operation, but it hides overflow bugs everywhere else,
  against objective 4.
- **Checked by default, wrapping where written** keeps v0's guarantee and makes the intent visible
  at the operator, for one token per wrapping operation. Zig's `*%` and Swift's `&*` cost the same;
  `&` is already the parameter mark, so `%` won. Against the way a v0 programmer keeps a hash in 32
  bits, a mask, `*%` saves 3 tokens.
- **Saturating operators** (Zig's `+|`) wait for a program that needs them; adding them later
  costs one table row and breaks nothing.

On the `wrapping` pair, `u32` with `*%` takes 0.80 times as long as v0's checked 64-bit arithmetic
masked with `&0xFFFFFFFF` ([phase3-runtime.md](../../bench/report/phase3-runtime.md)). The first
version of the pair compared against `%4294967296`, a slower spelling that a v0 programmer writing
for speed would not choose, and reported 0.51; the evidence review caught it.

## 3. Function values

Each lambda had a type of its own in v0, so `[{_+1},{_*2}]` failed with "expected function but
found function". Callbacks, dispatch tables, event handlers and strategy objects all need different
functions in one place. A function type holds any function with those parameter and result types,
and the checker infers it: a function stays exact, free to pass and call, until it meets a
different function. Only then does it become a function value: a pair of code and captured values,
reference counted, called indirectly.

| Alternative (probe: annotate an empty list of int-to-int functions) | Tokens |
|---|---:|
| `int->int` | 7.14 |
| `(int)->int` | 8.14 |
| `fn(int)->int`, `fn(int):int` | 8.29 |
| Python `Callable` | 12.29 |
| TypeScript | 14.14 |
| Rust `Box<dyn Fn>` | 22.57 |

Function values pay for open sets, such as callbacks stored in records (`type Btn(label,on:str->())`,
called as `b.on(x)`: 14.14 tokens against 27–28 for Python and Rust). For a closed set they do not:
choosing among operations by name costs 38.57 tokens with a map of lambdas, against 31.57 for v0's
`match` on the name. Python's `operator` module is cheapest there (28.0), because Python's operators
are already functions; making Thorn's operators usable as function values is an idea to test, not
part of v1. In the pilot, neither model used function values on 05-events, the task written for
them: both dispatched with `match`, which the probe says is cheaper for that task.

A call through a function value is indirect, and the C compiler cannot inline it. How much that
costs depends on the code around the call ([phase3-runtime.md](../../bench/report/phase3-runtime.md)).
On the `dispatch` pair, where each call takes the previous call's result, a list of function values
runs at 1.01 times the time of v0's branch on an operation code: the chain of dependent calls hides
the indirect call. With independent calls (`dispatch_calls`), it takes 1.42 times as long. A
parameter written with a function type always receives a function value, so writing the type is not
free.

`b.on(x)` meant `on(b,x)` in v0. When both a field and a function named `on` exist, v1 reports
the ambiguity and shows both spellings instead of silently changing the meaning.

## 4. Interfaces: deferred

Constrained generic code works today without interfaces, within a whole program. An unannotated
parameter is generic, every instantiation is type-checked, and an operation that a type lacks is an
error at the call that needs it, as with C++ templates or Zig's `comptime`. The other side of this:
a generic function that nothing calls is never checked (`f(s):int!str=Err(5)` passes).
The [Phase 4 library check](../../README.md#checking-library-exports) covers public functions
with declared parameter types and reports generics separately. Dynamic dispatch has two forms: an enum for a
closed set of cases, and records of function values for an open one. Interfaces (traits, protocols)
would add spec tokens for three things not needed yet: errors reported at the definition instead of
the use, separate compilation of generic code, and collections of different types behind one
interface.
Phase 4's architecture review (separate compilation) and Phase 5's standard library are the points
to decide them, with measurements of how often models hit errors at instantiation. The design review
made the second point a deadline: a standard library written in Thorn needs interfaces and
user-defined places to offer `for x in tree`, `t[k]`, `t[k]+=1` or `&t[k]` for its own collections,
so they must be decided before Phase 5 starts.

## 5. Signatures at module boundaries: optional

The modules prototype merges a program's files and infers types across them
([phase-3-modules.md](phase-3-modules.md)), so a signature at a module boundary is documentation, not
a necessity. Requiring signatures would cost tokens on every exported function. It would buy
separate compilation and error messages that stop at the boundary. Both questions belong to the
Phase 4 compiler architecture review, which can require signatures on exports if separate
compilation is chosen.

## Costs

- **Spec:** fixed-width numbers and wrapping +224 tokens; function values +145 (pinned mean).
- **Run time:** 32-bit hashing with `u32` and `*%` takes 0.80 times as long as masked v0 code, and
  `small_results`, which mixes results with narrow types and wrapping, 0.66 times. Function values
  cost nothing measurable in a chain of dependent calls (1.01) and 1.42 times as long in
  independent ones.
- **Pilot:** Haiku used `u32` and wrapping on 03-checksums, correctly. Sonnet solved the same task
  with `int` and masks. Neither model used fixed-width numbers on 04-ipv4, or function values
  anywhere.
