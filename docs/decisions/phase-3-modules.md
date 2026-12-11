# Phase 3: modules

**Decision.** A file is a module. `use geo` loads `geo.th` from the main file's folder; `use
util.text` loads `util/text.th`; `use util.text as t` names it `t`. Other files name a module's
things with the module's name: `geo.area(c)`, `geo.Circle(1.0)`, `geo.ORIGIN`. A name that starts
with `_` is private to its module. A module holds definitions and top-level values and runs
nothing else, and its values are constants. They are set before the main file runs, each module
after the modules it uses, and modules cannot use each other in a cycle. The functions of the module
that defines a type are that type's methods everywhere (`c.area`); if the calling file has a
function of the same name, the call is an error. Prototype behind `--v1`, commit `b5ce47c`; the
review's fixes in `40b9792` and `8d15db3`.

## Alternatives, measured

| Alternative (probe: import a module and call one of its functions) | Tokens |
|---|---:|
| `use`, then unqualified names | 9.43 |
| `use`, then qualified names (chosen) | 10.71 |
| Python `import` | 11.57 |
| Python `from … import` | 12.29 |
| Rust `use`, Go `import` | 13.43 |

- **Qualified names** cost about one token more per use than importing names into the file. In
  exchange, two modules can define the same name without a clash, and a reader sees at each use
  which module a name comes from, without searching the `use` lines. Models read code more often
  than they write it, so locality won over the token.
- **Privacy by a `_` prefix** costs 7.86 tokens in the probe, against 8.43 for a `priv` keyword.
  Marking public names with `pub` costs least in the probe (7.43), but only because its snippet
  has no public definition: in a library, where most definitions are public, it costs a token on
  each. Python's `_` convention is also the one models know best.
- **Module bodies that run statements** (Python) would make importing a module do work in an
  order the reader must reconstruct. Only definitions and values are allowed, and values are set
  in dependency order.

## Prototype

A new pass (`compiler/src/modules.rs`) loads the files, gives each module's names its prefix
(`util.text.`), rewrites every reference and merges the files into one program. The checker and
the C backend still see a single program, so a one-file program means exactly what it did before.
Inside a module, every free name resolves to the module's own name or a builtin, never to a name of
the main file. A method call finds its function in the module that defines the receiver's type, and
`match` names an enum's variants without a prefix. In v1, a function whose first parameter has a
written type is a method of that type only, so a module can define `push(&s:Stack,x)` and still call
the builtin `s.items.push(x)`. Runtime errors carry program-wide line numbers, which the runtime maps
back to the module's file and line.

Module values are constants because nothing could change them safely. A module runs no statements
besides its definitions, and functions cannot assign top-level variables, so the module itself never
changes them. The first prototype also let the main file change one through an element, a field, a
mutating method or `&` (`cache.memo[1]=5`); the design review found this, and the checker now refuses
every change to a module's value from outside its definition, through any place. To tell a module's
definition from a later change, the merge records where the main file's statements end.

Tests: `tests/v1/run/modules` (a module in a folder, an alias, methods that travel with a type, a
module's value set from another module's value although the main file uses them in the other
order), twenty fail tests (a cycle, a missing file, a private name, a statement in a module, a
module used as a value, five ways to change a module's value, a module using the main file's names,
a method two functions could answer, unknown names, modules and variants, and a function, value,
type and variant of a used module written without its module's name, for which the error gives the
qualified name, `geo.area` or `g.Dot`) and one panic test (a runtime error reported at the module's
own file and line).

## Known limits

- **Inference crosses module boundaries.** A module's record whose fields its own functions never
  pin down (`type Acc(xs,_secret)` filled only by the main file) needs field types written, or the
  module fails to compile. Ordinary compilation still checks functions on demand. Phase 4 added
  [`check --v1 --library`](../../README.md#checking-library-exports) for public functions with
  declared parameter types. A generic such as `f(s):int!str=Err(5)` still needs a call to decide
  the type of `s`. The check lists it as generic.
- **Privacy covers functions and values, not record fields:** `a._secret`
  is readable and writable from the main file. Types and variants cannot be private, since they must
  start with an uppercase letter.
- **A module's values are computed at load,** before the main file's first line, side effects
  included (a value made by a function that prints prints then), even if the main file never uses
  the value.

## Deferred

- **Separate compilation.** The merge compiles the whole program every time. That is simple and
  keeps whole-program inference, but compile time grows with the program. The Phase 4 architecture
  review decides it, together with whether exported functions must then declare their types
  ([phase-3-types.md](phase-3-types.md)). The `&` rule for top-level variables
  ([phase-3-memory.md](phase-3-memory.md)) is whole-program too: separate compilation would need
  each exported function to say which top-level variables it can reach.
- **Packages**, a manifest, versions and a search path beyond the main file's folder belong to the
  build tool and package manager (Phase 5).

## Costs

- **Spec:** +121 tokens (pinned mean), one section.
- **Run time:** none. The merged program compiles to the same C as one file would.
- **Pilot:** both models split 06-stats-module into the requested module and main file correctly on
  the first try, from the spec alone.
