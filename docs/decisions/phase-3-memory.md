# Phase 3: memory

**Decision.** Values never alias, as in v0. Assignment, argument passing and storing copy a value in
O(1) through a reference count; changing a value that something else also holds copies it first
(copy-on-write); a value with one owner changes in place. There is no null, no pointer and no
garbage collector, and every value is freed when its last owner lets go. v1 adds one way to change a
caller's value, the `&` parameter. Read-only parameters cost no reference counting, as on main.
Shared mutable structures use indexes into lists for now. Allocation control and unsafe code are
deferred, with the constraints below so that they stay possible. Prototype behind `--v1`, commit
`ada14f8`; the review's fixes in `2e132d1`, `73d0720` and `eca23aa`.

## Changing a caller's value: `&` parameters

```
add(&xs,v)=xs.push(v)      # changes the caller's list
add(&ys,1)                 # the call says which variable changes
ys.add(1)                  # the same call, written as a method
move(&ps[i].pos,d)         # any place: a variable, an element, a field
```

v0 had two problems here. A function that changes a parameter changes its own copy, so the change
is silently lost, which is the opposite of what a model used to Python's shared lists expects. The
workaround `xs=add(xs,v)` copied the whole list on every call, because the caller still held it,
so a loop of such calls was quadratic.

The rules keep "values never alias" true, and the compiler enforces all of them with an error that
names the fix (`tests/v1/fail/ref_*`, `lost_change*`, `lost_store*`):

- The call site marks every `&` argument, or uses the method form. Leaving the mark out, or adding it
  where the function changes nothing, is an error.
- The same variable cannot be passed with `&` twice (`swap(&p,&p)`). A function that reads a
  top-level variable, itself or through anything it calls, cannot receive that variable with `&`.
  Functions cannot assign top-level variables at all (a v0 rule), so they cannot pass them with `&`
  either. So the callee never sees a value half-changed: the idea of Swift's exclusivity rule,
  checked entirely at compile time.
- A function that changes a plain parameter it never reads, and returns nothing, is an error ("the
  change is lost"), with the `&` fix. So is a function whose last statement sets one of its own
  variables or a plain parameter (`sq(x)=y=x*x`): nothing can read that value (`03730cc`, found when
  the design reviewer checked the fixes). A function declared to return no value may end that way,
  as a check does: `v(s):()!str=` ending with `n=int(s)?` (`d4f4fb3`).
- A function with `&` parameters cannot be a function value, because a call through a function
  value would have to check these rules at run time.

Under these rules a `&` parameter behaves as copy-in, copy-out (Swift's `inout`, Hylo's mutable value
semantics), but it is implemented as an update in place.

The design review tested about 90 aliasing programs under ASan, UBSan and the debug allocator and
found the rules sound, but two errors fell short of naming the fix. A `&` argument whose variable had
a narrower number type than the parameter crashed the compiler; it is now an error that names both
types (`2e132d1`). And the top-level-variable error said the called function read the variable
itself when the reader was a function it reaches through calls or a function value; it now names
the reader and how it is reached (`73d0720`).

Two properties of the rules matter later:

- **Exclusivity is per variable.** `swap(&xs[i],&xs[j])` and `swap(&p.a,&p.b)` are refused although
  the places may not overlap: two indexes cannot be proved different at compile time in general.
  Swift accepts disjoint stored fields, which Thorn could follow for fields. The common case,
  swapping two elements, is a tuple assignment into places, `xs[i],xs[j]=xs[j],xs[i]` (`eca23aa`).
  As in Python, the right side is computed first, then each target is assigned in order, its index
  evaluated when it is assigned: `i,xs[i]=2,9` sets `xs[2]` (`tests/v1/run/assign_places`).
  In the pilot, before this was allowed, Haiku wrote exactly that swap and failed to compile.
- **The top-level-variable rule is whole-program.** A function that calls a function value may run
  any function made into one anywhere in the program, so adding a lambda in one place can refuse a
  `&` call in another. Separate compilation would need each exported function to declare which
  top-level variables it can reach; that belongs to the Phase 4 architecture review.

| Alternative (probe: change the caller's list through a helper) | Tokens |
|---|---:|
| `&` parameter, method call | 14.86 |
| `&` parameter, `&` argument | 15.71 |
| `mut` parameter, plain call | 16.14 |
| `inout` parameter, `&` argument | 16.71 |
| v0, concatenate and reassign (`add(xs,v)=xs+[v]`) | 16.86 |
| Python, reference semantics | 19.0 |
| v0, push, return and reassign | 19.71 |
| Swift `inout` | 29.29 |
| Rust `&mut` | 32.14 |

Against v0's shortest spelling, concatenating and reassigning, `&` saves 1 to 2 tokens; its main
gain is not tokens but a change that the call shows and that is made in place. A `mut` parameter with a
plain call costs only 0.4 tokens more than `&`, but the call would not show which variable
changes. A reader of the call, model or person, would have to look up the callee. Rust's
ownership and borrowing would give the strongest guarantees without counting, but at about twice
the tokens here. It would also bring lifetimes and borrow-checker errors into the spec and into
repairs, a cost this phase did not measure. It was not taken for v1; Phase 4 may still use its
analyses inside the compiler.

## Reference counting that the code does not ask for

- **Read-only parameters are borrowed,** as main's compiler already did: a call passes the caller's
  reference without counting it, and the callee releases nothing (see the generated C for any
  function). New in this phase, a parameter that the function changes receives a reference of its
  own. The max-effort review found that the backend's list of changed parameters missed changes in
  an index, a loop header or a nested block, so such a parameter was borrowed and the caller's value
  changed with it; main had part of this bug (fixed in `8950268`).
- **`x=f(..x..)` hands the value over** when `x` is used once in the call, v0 included, so the
  callee owns the only reference and changes it in place. Returned calls such as
  `f(xs,n)=...f(xs,n-1)` do the same, and returning an owned local moves it out. Only a local is
  handed over: when a function also reads a top-level `x`, a call that changes `x` copies it
  first. The max-effort review found this limit, and it is not fixed.

Measured on the `inplace` pair in [phase3-runtime.md](../../bench/report/phase3-runtime.md):
building a 20,000-item list through a helper took 173.3 ms with main's compiler (v0, quadratic),
1.60 ms with this branch (v0) and 1.63 ms with `&` (v1). At a size worth timing (`inplace_large`,
500,000 lists of 1,000 items), `&` runs at 0.997 times the time of v0's `xs=add(xs,v)`. Measuring this also found a bug: a copied
string grew its capacity on every copy, and failed with "out of memory" after about 100 copies
(fixed in `5426034`).

Locals and loop variables still count: `for w in ws` takes a reference to each string. Removing
that traffic is Phase 4 work, with the candidates in the roadmap: precise counting and reuse in
place (Koka's Perceus) and inferring which references can be borrowed (Lean 4).

## Shared mutable structures

A graph, a scene or an entity list whose parts refer to each other is written as records in lists
with integer indexes into them, the arena pattern common in Rust. With `&` places, such a structure
is changed in place: `&g.nodes[i].edges`. v1 adds no reference type. A shared mutable box would
break "values never alias", needs weak references or a cycle collector, and must come with the
concurrency rules for sharing ([phase-3-concurrency.md](phase-3-concurrency.md)). It is deferred
until a flagship program needs identity that indexes cannot express, such as a GUI widget tree
with parent links.

Without a reference type, closures capture values and cannot keep changing state: a callback
`on:str->()` can only do I/O, and an event handler is written as `(State,Event)->State`. Whether a
reference type will ever exist is the open question behind this deferral. The `&` exclusivity
checks and the concurrency design both assume none does, so adding one means revisiting both.

Two consequences of copying that Python habits do not expect:

- A `for` loop variable and a `match` binding are copies: `for x in xs:app(&x)` changes the copy,
  and the change is lost. The spec says that `for` loops copy. A check for changes that nothing
  reads afterwards needs an analysis of statement order, and is deferred.
- `f(&m[k])` with a missing `k` inserts it with an empty value, as `m[k]+=1` does, even if `f` never
  writes.

## Deferred, with constraints

- **Allocation control** (arenas, allocator parameters as in Zig, a no-allocation mode) belongs to
  the real-time and embedded domains (Phase 7). What keeps it possible, as theory: memory is
  allocated only by known operations, all visible in the typed IR, and every free is deterministic.
  The operations are constructors, the collection and string builtins, and copy-on-write: changing
  a value that something else also holds (`xs[i]=v` on a shared list) copies it first, an allocation
  and an O(n) copy that the code does not spell out. So a checker could reject the allocating
  operations in a no-allocation mode, counting every change of a value that may be shared. An arena
  could free its contents at once if no value escapes it; checking that is the hard part, and it is
  not designed yet.
- **Unsafe code and raw memory** come with C interop (Phase 5): raw pointers inside an `unsafe`
  boundary, with the rest of the language unchanged. Nothing in v1 reserves syntax for them yet.

## Costs

- **Spec:** +112 tokens (pinned mean). The pilot read the first 82, for `&`; the review's fixes
  added 30, for tuple assignment into places, statement bodies such as `inc(&n)=n+=1`, and saying
  that `for` loops copy.
- **Run time:** none measured beyond noise. The 22 benchmark programs run at main's speed (geometric
  means 1.005 in v0 mode and 1.003 in v1 mode), and the v0 idiom that `&` replaces became linear.
- **Pilot:** `&` was used once, by Haiku on 07-expressions, for the parser's cursor, correctly.
  Sonnet passed the cursor by value and returned it beside each parsed value.
