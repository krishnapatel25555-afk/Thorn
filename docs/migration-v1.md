# Moving a program from Thorn v0 to v1

v1 is v0 plus fixed-width numbers, errors as values, `&` parameters, function values and modules
([spec](../spec/thorn.md)). Until it becomes the default, compile with `--v1`:

```sh
thorn run --v1 prog.th
```

**Most v0 programs need no change.** Measured on this repository (compiler at the Phase 3 branch):

| programs | result under `--v1` |
|---|---|
| 22 benchmark solutions, 44 fixtures, and the generated large inputs | same output |
| 16 golden programs and 2 examples | same output |
| 28 runtime-error tests | same exit code and message |
| 26 compile-error tests | same message |

When v0 rejects a program that v1 accepts, the error ends with "this program is Thorn v1: compile it
with `--v1`".

## What v1 rejects or reads differently

Each case below is a compile error in v1, never a silent change. Each error message says what to do.

| v0 program | v1 | change it to |
|---|---|---|
| a type with a variant named `Ok` or `Err` | error: they are built in | use the built-in results (`T!E`), or rename the variants |
| a function that changes a parameter it never reads, such as `add(xs,v)=xs.push(v)` | error: the change was lost in v0 too | declare `add(&xs,v)` and call `add(&ys,1)`, or return the new value |
| a function whose last statement sets one of its variables, such as `sq(x)=y=x*x` | error: the value was lost in v0 too | end with the value itself: `sq(x)=x*x` |
| `b.on(x)` where `b` has a field `on` holding a function and a function `on(b,x)` also exists | error: v0 called the function, v1 would call the field | `(b.on)(x)` for the field, `on(b,x)` for the function, or rename one |
| a float literal beyond the type's range, such as `1e400` | error (v0 gave infinity) | `float("inf")` |

Two v0 spellings change meaning without breaking working programs. `(int)` in a type is now
grouping; in v0 it was a one-item tuple type, which no value could have. Names such as `u8` and `i32`
are now types and conversions, but a program's own function or variable of that name still wins.

## Adopting v1 features

Nothing below is required; each replaces a v0 workaround with fewer tokens or fewer failure modes.

| v0 | v1 |
|---|---|
| `xs=add(xs,v)` with `add` returning its changed copy | `add(&xs,v)=xs.push(v)`, called as `xs.add(v)` |
| checking `s.isdigit` before `int(s)` | `int(s)??0`, `int(s)??continue`, or `int(s)?` in a function that returns a result |
| `panic(...)` for bad input | `Err(...)`, handled by the caller with `match`, `?` or `??` |
| `h=((h^b)*p)&0xFFFFFFFF` to keep a hash in 32 bits | `h:u32`, then `h=(h^u32(b))*%16777619` |
| `t=xs[i]`, `xs[i]=xs[j]`, `xs[j]=t` to swap two elements | `xs[i],xs[j]=xs[j],xs[i]` |
| a `match` choosing among lambdas that cannot share a list | a list or map of functions: `fs:[int->int]=[]` |
| one long file | `use` modules: one file per area, `_`-prefixed helpers stay private |
