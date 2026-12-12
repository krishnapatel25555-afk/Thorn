# Thorn v1

Thorn is a statically typed, compiled language designed for AI authors. Programs are dense, types are
inferred, values never alias, and the compiler emits native code through C. This document is the whole
language: an AI that reads it should be able to write correct Thorn. (Until v1 is the default, compile
with `--v1`.)

## Shape of a program

```
# word frequency: top 10
c=stdin.lower.words.freq
for w,n in c.items.sort{(-_[1],_[0])}[:10]:print(w,n)
```

- A file is a list of statements and definitions. Top-level statements run in order; that is the program.
- Functions and types may be used before they are defined.
- Blocks are indented. Write **one space** per level (any consistent indentation is accepted).
- `:` opens a block or a one-line body: `if x>0:print(x)`. `;` separates statements on one line.
- Comments start with `#`.
- Style: no spaces around operators or after commas (`f(a,b)`, `x=a+b*2`), short lowercase names.
  This is the canonical style and the cheapest in tokens.

## Values and types

| type | literal / constructor | notes |
|---|---|---|
| `int` | `42` `-7` `0xff` `1_000` | 64-bit; overflow is a runtime error |
| `float` | `3.14` `1e-9` | 64-bit IEEE |
| `i8` `i16` `i32` `u8` `u16` `u32` `u64` `f32` | `x:u8=200` `u8(n)` | fixed width (`int` is `i64`, `float` is `f64`) |
| `bool` | `true` `false` | |
| `str` | `"hi {name} {x:.2f}"` | UTF-8, immutable; `{expr}` interpolates; a brace that cannot start an expression (`"{"`, `"{}"`, `"}"`) is literal, as are `{{` `}}` |
| `[T]` list | `[1,2,3]` `[]` `[0]*n` | growable |
| `{K:V}` map | `{"a":1}` `{}` | insertion-ordered |
| `{T}` set | `set()` `set(xs)` | insertion-ordered |
| tuple | `(a,b)` | `t[0]` with a literal index |
| record | `type P(x,y)` → `P(1,2)` | fields `p.x`; field types inferred or written `type P(x:float,y:float)` |
| enum | `type E=A(n)\|B` → `A(3)` `B` | variants are capitalised; matched with `match` |
| result `T!E` | `Ok(v)` `Err(e)` | a value or an error; see Errors |
| function `A->R` | `{_*2}` `{a,b->a+b}` `f` | `(A,B)->R` takes two; `()` is "no value"; lambdas capture by value |

Types are inferred everywhere. Annotations are optional (`f(n:int):int=...`, `type P(x:float)`,
`xs:[int]=[]`) and only needed when inference has nothing to go on.

**Values never alias.** Assignment, argument passing, `for` loops and storing copy the *value*;
mutation through one name is never visible through another. Copies are O(1) (reference counted, copy
on write), and a value with a single owner is mutated in place. There is no null, no pointer, no
garbage collector.

**Numbers.** A literal takes the number type it meets and must fit in it (`b:u8=200;b+1`). Stored in a
variable without a type, or returned, it is an `int`, or a `float` once it meets one (`t=0;t+=1.5`).
Mixed types widen to whichever of the two holds every value of both (`u8+i32` is `i32`, `i32*float` and
`int*float` are `float`); other mixes are errors: convert with `T(x)`, which checks the range at run
time (`f32(x)` and `float(x)` round). `sum` adds narrower integers in `int`.

## Operators

From loosest to tightest:

| operators | meaning |
|---|---|
| `c?a:b` | conditional (right-associative); only the selected branch runs, even when neither branch returns a value |
| `\|\|` | logical or (short-circuit) |
| `&&` | logical and |
| `== != < > <= >= in !in` | comparison, membership (`x in xs`, `k in m`, `"ab" in s`) |
| `\|` `^` `&` `<< >>` | bitwise (integers) |
| `+ -` | add, subtract, concatenate (`str`, list) |
| `* / // %` | `/` always gives float; `//` floors; `%` has the divisor's sign; `s*n`, `xs*n` repeat |
| `-x` `!x` | negation, logical not |
| `**` | power (right-associative) |
| `x??y` | `y` when `x` fails (see Errors) |
| `f(x)` `a[i]` `a[i:j]` `a.f` `a.f{...}` `x?` | call, index (negative counts from the end), slice, method, pass an error up |

`==` compares values structurally (lists, tuples, records, enums, results). `<` orders numbers, strings,
tuples and lists lexicographically. Conditions must be `bool`, or a value tested for "non-empty /
non-zero" (`if xs:`, `while n:`).

Integer overflow, a shift past the type's width and division by zero are runtime errors; `+% -% *% <<%`
wrap around instead. For floats, `//` and `%` use a matched quotient and remainder. For example,
`1.0//0.1` gives `9.0`, not the floor of the separately rounded `1.0/0.1`. Checked operations still run
when their result is unused.

## Statements

```
x=1                      # define or assign a local
x+=2                     # also -= *= /= //= %=
a,b=b,a%b                # tuple assignment
xs[i],xs[j]=xs[j],xs[i]  # places too
n,w=line.split           # unpack a list (it must hold exactly that many items)
p.x=3;xs[0]=4;m[k]+=1    # assign into a record, list or map (m[k] op= v starts from 0, "", [] ...)
if x>0:print("pos")
elif x<0:print("neg")
else:print("zero")
while n>1:n//=2
for x in xs:print(x)     # also over a range, a string (its characters), a set, a map (its keys)
for i,x in xs.enumerate:print(i,x)
break;continue;return x
```

Operands are evaluated left to right. `target=value` evaluates the value before the target. A compound
assignment reads the target first, then the right-hand side, then writes the result back using the
same path. Subscript expressions run once, from the root outward.

A variable is created by its first assignment and lives until the end of the function. Inside a
function, top-level variables can be read but not assigned. Names bound only by a top-level pattern
are local to the program body; pass their values as arguments.

## Functions

```
sq(x)=x*x                          # one-line body: an expression or a statement
gcd(a,b)=                          # block body: its last expression is the result
 while b:a,b=b,a%b
 a
fib(n:int):int=n<2?n:fib(n-1)+fib(n-2)
add(&xs,v)=xs.push(v)              # changes the caller's list: add(&ys,1) or ys.add(1)
```

Parameters without annotations are generic: each distinct combination of argument types gets its own
compiled copy (no runtime cost). Arguments are values, so a function changes only its own copy. A `&`
parameter changes the caller's variable in place instead; its argument is a variable or part of one,
marked `&` (`add(&p.xs,1)`, `swap(&a,&b)`) or written before the method (`ys.add(1)`). `xs=f(xs)` also
can hand over a uniquely owned local used only as that argument. A top-level variable read by a
function is not handed over: its old value remains visible until the call returns.

**Method syntax.** `a.f(b)` means `f(a,b)`, and `a.f` means `f(a)` when `f` is not a field of `a`.
A trailing lambda is the last argument: `xs.map{_*2}` is `map(xs,{_*2})`, `xs.fold(0){a,x->a+x}` is
`fold(xs,0,{a,x->a+x})`. Chains read left to right: `stdin.lines.map{int(_)}.sum`.
In a mutating method such as `rows[i()].push(value())`, the receiver indexes run once, from left
to right, before the method arguments.

**Lambdas.** `{_*2}` takes one argument named `_` (the innermost lambda's). `{a,b->a+b}` names its
parameters. `{print(1)}` takes none. A named function can be passed directly: `xs.map(sq)`. Any
function value can be called: `mk(2)(7)`, `fs[0](x)`, `{_(10)}`, and `b.on(x)` calls the function in
field `on` of `b`.

**Function values.** Functions with the same parameter and result types share one type, so different
functions can share a list, map, field or variable: `ops={"+":{a,b->a+b},"-":{a,b->a-b}}` then
`ops[op](x,y)`. Write the type when nothing else shows the parameters: `fs:[int->int]=[]`,
`type Btn(label,on:str->())`. A function that never meets another is called directly.

## Types and matching

```
type Pt(x,y)
type Shape=Circle(r)|Rect(w,h)|Dot
area(s)=match s:
 Circle(r):3.14159*r*r
 Rect(w,h):w*h
 Dot:0.0
```

`match` arms are `pattern:expr` or `pattern:` followed by a block. Patterns: a variant with
sub-patterns `Rect(w,_)` or `Ok(v)`, a literal (`0`, `"add"`, `true`), alternatives `"+"|"-"` (without
names), a tuple `(a,b)`, a list of exactly that many items `["go",d]`, a name (binds anything), or `_`.
A match over an enum or result must cover every variant; other matches need `_`.
`match` and `if/else` blocks produce a value when used as a function's last statement or as the right
side of an assignment.

## Modules

```
use geo                  # geo.th, next to the main file
use util.text as t       # util/text.th
print(geo.area(geo.Circle(1.0)),t.shout("hi"))
```

A module holds only definitions and top-level values, named outside it as `geo.area`, `geo.Circle`.
Names starting with `_` are private, and a module's values are constants. Functions of the module
that defines a type are methods of that type everywhere (`c.area`). Modules cannot use each other in a
cycle.

### Project imports

A [`thorn.toml` project](../docs/projects.md) selects v1. Its import root
is `src/`, independent of the directory from which the tool was invoked.
The reserved project names `std` and `pkg` select bundled modules and
declared source dependencies: `use std.json` and `use pkg.units` bind
`json` and `units` unless aliased. A dependency exports its `src/lib.th`;
ordinary imports in a package resolve within that package. The same
visibility, initialization, generic specialization and whole-program
checking rules apply. A project can opt into `use native` to call typed
[bridge functions](../docs/projects.md#native-c-bridge). These are project
resolutions, not new keywords, and do not alter standalone v0 or v1 files.

**Project workers.** [`std.tasks`](../docs/tasks.md) runs
`tasks.map(texts,workers,queue,timeout_ms,work)?` in a bounded scope. Each
worker receives and returns copied text (`str` or `str!str` result); the owner
joins and gets an ordered list or an error. Concurrent
`http.serve(limit,workers,queue,timeout_ms,handler)?` dispatches independent
requests. Use exact functions or unmanaged captures only. The checker
rejects global state, process I/O, native calls, dynamic dispatch, explicit
exit/panic, implicit list unpacking checks and nested scopes in worker call
graphs. Cancellation is cooperative; checked runtime traps remain fatal.

## Built-in functions

All are called as functions or methods. `xs` list, `s` string, `m` map, `st` set, `f` lambda.

| area | functions |
|---|---|
| I/O | `print(a,b,...)` (space-separated, newline), `stdin` (all of standard input), `args`, `read(path)`, `write(path,s)`, `exit(code)`, `panic(msg)` |
| conversion | `int(x)` (parses str, truncates float), `int(s,base)`, `float(x)`, `u8(x)` and the other number types, `str(x)`, `ord(s)`, `chr(n)` |
| math | `abs` `min(a,b)` `max(a,b)` `sqrt` `floor` `ceil` `round` `sin` `cos` `atan2` `exp` `log` `pi` |
| list | `len` `push(x)` `pop` `pop(i)` `insert(i,x)` `sum` `min` `max` `sort` `rev` `range(n)` `range(a,b)` `range(a,b,step)` `enumerate` `zip(ys)` `join(sep)` `find(x)` `count(x)` `uniq` `flat` `transpose` `heappush(x)` `heappop` (min-heap) |
| with a lambda | `map{f}` `filter{f}` `fold(init){a,x->..}` `any{f}` `all{f}` `count{f}` `sum{f}` `min{f}` `max{f}` (element with the smallest/largest key) `sort{key}` `group{key}` (map key → list) `find{f}` (index or -1) |
| counting | `freq` (map value → count, in first-seen order) |
| string | `len` `split` (whitespace) `split(sep)` `lines` `words` (runs of letters) `trim` `upper` `lower` `replace(a,b)` `starts(p)` `ends(p)` `find(sub)` `count(sub)` `chars` `rev` `isdigit` `isalpha` `isalnum` `isspace` `isupper` `islower` |
| map | `m[k]` `get(k,default)` `keys` `values` `items` (list of pairs) `pop(k)` `len` |
| set | `add(x)` `remove(x)` (a missing element is ignored) `len`, `x in st`, iteration |

`sort`, `rev`, `map`, `filter` and friends return new values; `push`, `pop`, `insert`, `add`,
`remove`, `heappush` and `heappop` change the list, map or set they are called on, which must be a
variable, field or element. A missing map entry used as a target starts empty: `m[k]+=1`,
`m[k].push(x)` and `m[a][b]+=x` work on a new key.
Sorting is stable. `sort{key}` sorts by `key(x)`; use a tuple key for several criteria and negate
numbers for descending order: `sort{(-_.score,_.name)}`.

Format specs inside `{}` follow Python: `{x:.2f}` `{n:>5}` `{n:05}` `{n:x}` `{n:,}` `{s:<10}` `{s:.3}`.
`str()` and `print` render floats in the shortest form that round-trips (`0.1`, `2.0`), booleans as
`true`/`false`, and lists, maps and tuples as `[1, 2]`, `{'a': 1}`, `(1, 'x')`.

## Errors

A function that can fail returns a result `T!E`: `Ok(v)` or `Err(e)`, where the error `e` is any type,
often `str` or an enum. A plain value returned from it means `Ok`.

```
port(s)=
 n=int(s)?                       # an Err here is returned from port at once
 n<1||n>65535?Err("port {n} out of range"):n
p=port(a)??80                    # 80 if port(a) fails
for w in ws:
 n=int(w)??continue              # also ??break, ??return x
match port(s):
 Ok(v):print(v)
 Err(e):print("bad:",e)
```

`?`, `??` and `match` also catch these failures, as `Err(str)`: the conversions `int` `float` `u8`...,
`xs[i]` `s[i]` `m[k]` out of range or missing, and `read` `write`. Each catches only the operation it
follows (`(m[k]??[])[i]??0`), or the error of a stored result (`rs[i]??0`; a bad `i` panics). A
result, or a list of them, cannot be ignored (write `f(x)?`). A `break` or `continue` cannot jump
from a `while` condition; put the jump in the loop body or use a fallback value.
`?` in top-level code stops the program with exit code 1. Write `f(s):int!str=...` when inference
cannot tell, and `()!str` when there is no value.

Without `?`, `??` or `match`, those failures stop the program with a message and exit code 101, as
bugs do: division by zero, integer overflow, `pop` from an empty list, `panic(msg)`. These failures are
defined by the language rather than left to the C compiler. The test suite exercises this contract; it
is not a proof that the implementation has no bugs.

Compile-time errors (unknown names, type mismatches, wrong argument counts, non-exhaustive `match`,
mutation of a temporary) name the file, line and column and say how to fix it.
