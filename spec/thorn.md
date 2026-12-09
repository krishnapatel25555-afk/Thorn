# Thorn v0

Thorn is a statically typed, compiled language designed for AI authors. Programs are dense, types are
inferred, values never alias, and the compiler emits native code through C. This document is the whole
language: an AI that reads it should be able to write correct Thorn.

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
| `bool` | `true` `false` | |
| `str` | `"hi {name} {x:.2f}"` | UTF-8, immutable; `{expr}` interpolates; a brace that cannot start an expression (`"{"`, `"{}"`, `"}"`) is literal, as are `{{` `}}` |
| `[T]` list | `[1,2,3]` `[]` `[0]*n` | growable |
| `{K:V}` map | `{"a":1}` `{}` | insertion-ordered |
| `{T}` set | `set()` `set(xs)` | insertion-ordered |
| tuple | `(a,b)` | `t[0]` with a literal index |
| record | `type P(x,y)` → `P(1,2)` | fields `p.x`; field types inferred or written `type P(x:float,y:float)` |
| enum | `type E=A(n)\|B` → `A(3)` `B` | variants are capitalised; matched with `match` |
| function | `{_*2}` `{a,b->a+b}` `f` | lambdas capture by value |

Types are inferred everywhere. Annotations are optional (`f(n:int):int=...`, `type P(x:float)`,
`xs:[int]=[]`) and only needed when inference has nothing to go on.

**Values never alias.** Assignment, argument passing and storing copy the *value*; mutation through
one name is never visible through another. Copies are O(1) (reference counted, copy on write), and a
value with a single owner is mutated in place. There is no null, no pointer, no garbage collector.

An integer literal becomes a `float` if it meets one (`t=0;t+=1.5` makes `t` a float). `int` mixed
with `float` in arithmetic gives `float`.

## Operators

From loosest to tightest:

| operators | meaning |
|---|---|
| `c?a:b` | conditional (right-associative); only the selected branch runs, even when neither branch returns a value |
| `\|\|` | logical or (short-circuit) |
| `&&` | logical and |
| `== != < > <= >= in !in` | comparison, membership (`x in xs`, `k in m`, `"ab" in s`) |
| `\|` `^` `&` `<< >>` | bitwise (ints) |
| `+ -` | add, subtract, concatenate (`str`, list) |
| `* / // %` | `/` always gives float; `//` floors; `%` has the divisor's sign; `s*n`, `xs*n` repeat |
| `-x` `!x` | negation, logical not |
| `**` | power (right-associative) |
| `f(x)` `a[i]` `a[i:j]` `a.f` `a.f{...}` | call, index (negative counts from the end), slice, method |

`==` compares values structurally (lists, tuples, records, enums). `<` orders numbers, strings,
tuples and lists lexicographically. Conditions must be `bool`, or a value tested for "non-empty /
non-zero" (`if xs:`, `while n:`).

For floats, `//` and `%` use a matched quotient and remainder. For example, `1.0//0.1` gives
`9.0`, not the floor of the separately rounded `1.0/0.1`. Checked operations still run when
their result is unused.

## Statements

```
x=1                      # define or assign a local
x+=2                     # also -= *= /= //= %=
a,b=b,a%b                # tuple assignment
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

A variable is created by its first assignment and lives until the end of the function. Inside a
function, top-level variables can be read but not assigned.

## Functions

```
sq(x)=x*x                          # one-line body
gcd(a,b)=                          # block body: its last expression is the result
 while b:a,b=b,a%b
 a
fib(n:int):int=n<2?n:fib(n-1)+fib(n-2)
```

Parameters without annotations are generic: each distinct combination of argument types gets its own
compiled copy (no runtime cost). Arguments are values; to change a caller's variable, return the new
value (`xs=add(xs,v)`), which is done in place when the caller's copy is the only one.

**Method syntax.** `a.f(b)` means `f(a,b)`, and `a.f` means `f(a)` when `f` is not a field of `a`.
A trailing lambda is the last argument: `xs.map{_*2}` is `map(xs,{_*2})`, `xs.fold(0){a,x->a+x}` is
`fold(xs,0,{a,x->a+x})`. Chains read left to right: `stdin.lines.map{int(_)}.sum`.
In a mutating method such as `rows[i()].push(value())`, the receiver indexes run once, from left
to right, before the method arguments.

**Lambdas.** `{_*2}` takes one argument named `_` (the innermost lambda's). `{a,b->a+b}` names its
parameters. `{print(1)}` takes none. A named function can be passed directly: `xs.map(sq)`. Any
function value can be called: `mk(2)(7)`, `fs[0](x)`, `{_(10)}`.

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
sub-patterns `Rect(w,_)`, a literal (`0`, `"add"`, `true`), alternatives `"+"|"-"` (without names), a
tuple `(a,b)`, a list of exactly that many items `["go",d]`, a name (binds anything), or `_`. A match over an enum must cover every variant; other matches need `_`.
`match` and `if/else` blocks produce a value when used as a function's last statement or as the right
side of an assignment.

## Built-in functions

All are called as functions or methods. `xs` list, `s` string, `m` map, `st` set, `f` lambda.

| area | functions |
|---|---|
| I/O | `print(a,b,...)` (space-separated, newline), `stdin` (all of standard input), `args`, `read(path)`, `write(path,s)`, `exit(code)`, `panic(msg)` |
| conversion | `int(x)` (parses str, truncates float), `float(x)`, `str(x)`, `ord(s)`, `chr(n)` |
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

Compile-time: unknown names, type mismatches, wrong argument counts, non-exhaustive `match`, mutation of
a temporary. Each error names the file, line and column and says how to fix it.

Run-time (the program stops with a message and exit code 101): index out of range, missing map key,
invalid number in `int()`/`float()`, division by zero, integer overflow, `pop` from an empty list.
These failures are defined by the language rather than left to the C compiler. The test suite exercises this contract; it is not a proof that the implementation has no bugs.
