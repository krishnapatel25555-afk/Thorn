# Thorn projects

From a checkout with Rust, Cargo and a C compiler ([setup](../README.md#try-it)):

```sh
cargo install --locked --path compiler
thorn new race-day
cd race-day
thorn check --library --diagnostic-format=json
thorn test
thorn run -- Vega
thorn build
thorn fmt --check
```

The result is `Hello, Vega!`. Run `target/race_day` (`target\race_day.exe` on Windows)
without Thorn installed. The compiler embeds the standard library. There is
no global package installation step, C compiler at runtime or remote dependency fetch.

**Project or file?** With no file argument, commands look in the current
directory and its parents for `thorn.toml`. A project opts into v1. From a
subdirectory, `thorn run -- path` still resolves the argument in the project root.
`thorn run file.th` remains a standalone file command; it does *not* load a
project. File commands default to v0 unless passed `--v1`. `emit-c` is a file command.

## Runnable examples

Run these from the checkout after installing the tool:

| Directory | Try | What to inspect |
|---|---|---|
| [laps](../examples/laps) | `thorn test`, `thorn run -- fixtures/laps.csv` | Validated synthetic records, stable JSON summaries, recoverable errors |
| [pitwall](../examples/pitwall) | `thorn test`, `thorn run -- 0 2` | The actual port printed first, then two HTTP requests on loopback |
| [pitwall_pool](../examples/pitwall_pool) | `thorn test`, `thorn run -- 0 3 4 32 2000` | Concurrent requests, lap summaries, overload and drain counters |
| [bridge](../examples/bridge) | `thorn deps`, `thorn test`, `thorn run -- Vega` | Vendored source library and app-owned C bridge |

See [the comparison](../examples/compare/README.md) for reproducible tests
against other languages. They are application workloads, not the 38-task suite.

## Manifest and commands

A strict TOML subset: `[package]`, optionally `[dependencies]` last; one
double-quoted string per key, no escapes, no inline tables. Blank lines and
`#` comments are fine. Lowercase package names start with a letter and may use
digits and underscores; use three decimal integers for a version.

```toml
[package]
name = "bridge"
version = "0.1.0"
edition = "v1"
native = "bridge-v1" # omit unless you supply native/bridge.c and native/bridge.abi

[dependencies]
units = "vendor/units"
```

- `thorn new NAME` creates a *new* directory. Hyphens in its name become
  underscores in the package name. An application starts at `src/main.th`.
  Modules start in `src/`: `use track.timing` loads `src/track/timing.th`.
  `std`, `pkg` and `native` are reserved project namespaces.
- `thorn new --lib units` creates a source package with `src/lib.th` instead.
  `thorn build` checks its exported functions; no binary interface or executable
  is implied. Use `thorn test` to instantiate generics. Ordinary application
  builds put the binary in `target/`. Build artifacts are disposable.
- `thorn test` checks the application builds and runs every `tests/*.th` as an
  independent program with the same source graph, in filename order. No
  discovery by function name. `panic("reason")` and nonzero exits fail a test.
  Empty suites fail. Tests and programs run with your operating system account.
- `thorn check` loads and checks the whole import closure without running
  initializers, C or tests. `--library` includes publicly named functions with
  typed parameters, and reports unresolved generics separately. See
  [coverage](../README.md#checking-library-exports). `--diagnostic-format=json`
  emits one versioned report to stdout, with a path and 1-based Unicode scalar
  positions when known, including errors from imports. Manifest/lock failures
  use the existing read-error category. Command-line usage errors go to stderr.
- `thorn fmt` formats local `src/` and `tests/` (not dependencies), or use
  `thorn fmt --v1 a.th b.th` for specific files. `--check` reports files and
  exits nonzero without writing. It uses the compact one-space layout in the
  [spec](../spec/thorn.md), preserves comments and literal spellings (including
  interpolation contents), and checks token and parse equivalence. It keeps
  physical statement breaks and does not rename variables or assume a tokenizer.
  A parse error prevents all writes; successful writes are atomic per file, not
  an atomic transaction across multiple files. Formatting in the editor and
  on the command line preserves CRLF line endings.

## Local packages

Place a reviewed **source** library below the application, for example by
running these commands from the project root:

```sh
mkdir vendor
thorn new --lib vendor/units
thorn add vendor/units
thorn deps
```

Now `use pkg.units` and `print(units.twice(21))` in `src/main.th` print `42`.
`thorn add` reads the library name from its manifest. To remove it, delete the
dependency entry and the imports, then run `thorn lock`. For a vendored
update, first review the changed files, then explicitly run `thorn lock`,
inspect the diff and commit the updated sources, manifests and `thorn.lock`
together. Neither builds nor checks rewrite pins. When there are dependencies, missing or stale pins fail the command. `thorn deps` verifies and prints the resolved set.

- Dependency paths are slash-separated local directory names using letters,
  numbers, dashes and underscores. They are relative to the declaring manifest.
  A nested package can refer to a sibling via `../sibling` within the top
  project's directory. No absolute paths, links, remote URLs or install hooks.
  A nested `thorn.toml` marks a separate project even inside `src/` or `tests/`:
  its modules and formatting are not part of the parent project.
- Each application sees a single version/location for each package name.
  Duplicate claims, cycles, inconsistent names and missing library entries
  are errors. A direct dependency exposes its `src/lib.th`, not its internal
  modules or its transitive dependencies. Its own `use helper` loads that
  package's `src/helper.th`. Top-level values initialize once in dependency order.
- The top-level lock pins the full graph: relative locations, versions, direct
  roots and SHA-256 of each library manifest and all `src/*.th` (recursive),
  including internal modules. CRLF is normalized. This detects accidental drift,
  not trustworthiness: read dependency code before running it. Tests, compiler
  binaries, native headers and the C toolchain are not dependency pins. The
  manager has no remote registry, global resolver, native dependency hooks or
  published binary format.

## Standard modules

Import by name (for example `use std.json` or `use std.unicode as utf`). The
[Thorn modules](../compiler/std) contain the public APIs. Existing builtins
remain available. Errors use v1 `T!str`, `?`, `??` or `match`.

| Module | Examples and limits |
|---|---|
| `std.collections` | `chunks(xs,n)`, `distinct(xs)` and `intersection(a,b)` preserve order. `indexed`, `partition`, `binary_search` (first index or -1 in sorted input). |
| `std.strings` | `cut(text,sep)` returns `(before,after,found)`. `without_prefix`, `without_suffix`, `pad_left`, `pad_right`, `collapse`. |
| `std.unicode` | `bytes(s)` counts encoded bytes. `encode`, `decode`, `points`, `from_points`, `scalar`, `width`. UTF-8 and scalar values, not grapheme clusters or normalization. |
| `std.files` | `text(path)?`, `lines(path)?`, `save(path,text)?`. Whole-file text I/O, not atomic replacement or streaming. `save` overwrites the destination. Path limit: 4,095 UTF-8 bytes; the OS may impose a lower limit. |
| `std.path` | `join`, `name`, `parent`, `extension`, `clean` and `absolute`. Lexical slash paths, including `C:/folder`; not UNC or symlink resolution. |
| `std.json` | `parse(s)?` preserves number spelling. `fields(v)?`, `elements(v)?`, `text(v)?`, `quote`, `array`, `object`. `Value.kind` and `Value.raw` expose validated slices. Use the parser, not hand-created records. Rejects duplicate keys, invalid surrogate pairs and nesting deeper than 64. |
| `std.process` | `status(program,argv)?` returns the exit code; `check(program,argv)?` also fails on nonzero status. Synchronous, no shell, inherits stdio/environment. At most 1,023 arguments, no NUL; OS size and encoding limits apply. |
| `std.time` | `unix_ms()?` for wall time, `monotonic_ms()?` for intervals, `sleep_ms(ms)?` for 0 to 86,400,000 ms. |
| `std.math` | `clamp`, `lerp`, `degrees`, `radians`, `hypot`, `gcd` and `mean` (rejects empty input). Ordinary checked integer overflow rules apply. |
| `std.http` | `get(host,port,target)?`, `post(host,port,target,kind,body)?`, `listen(port)?`, `serve_one(handler)?`, `stop()`. [Synchronous example](../examples/pitwall/README.md). For concurrent dispatch use [`serve(limit,workers,queue,timeout_ms,handler)?`](tasks.md#serving-requests). |
| `std.tasks` | [`map(inputs,workers,queue,timeout_ms,work)?`](tasks.md) on UTF-8 messages; `worker`, `cancelled`, `wait`, `cancel`, `drain`. |

## Native C bridge

Only an application can set `native = "bridge-v1"`. Write one signature per
line in `native/bridge.abi`, such as `label(str):str!str` or
`scale(float,int):float`. Implement `th_user_label` or `th_user_scale` in
`native/bridge.c`. Include `"thorn.h"`; Thorn generates it with the
[ABI](../compiler/runtime/thorn_abi.h) and matching prototypes. `use native`
exposes typed functions. `thorn check` checks Thorn calls and signatures; only
a build checks that C definitions match. See the [runnable example](../examples/bridge/README.md).

| Thorn | C |
|---|---|
| `int`, `float`, `bool` argument/result | `int64_t`, `double`, `bool` |
| `str` input | `ThornView`: borrowed `const char *data` plus `size_t len` for **this call only**. May contain NUL. Do not mutate, retain, release or rely on termination. |
| `str!str` return | `ThornResult`: `ok` selects success vs error, `data` and `len` give UTF-8 bytes, `release` is the producing library's cleanup function. |

For both success and failure, Thorn validates and copies the bytes before
calling a non-null `release(data)` once. Empty results may use `NULL,0`.
Invalid UTF-8 becomes a recoverable error and still invokes cleanup. A null
release callback means no ownership transfer: the storage must survive until
copied, for example static bytes or the caller's borrowed view. Never return
stack storage. The allocator that produced an owned result must supply its
matching release function. Crossing into C is an explicit trust boundary, not
a sandbox. The initial ABI has no pointer escape, C callbacks into Thorn,
variadic calls or automatic external library discovery. Adapt existing libraries
in the C file with explicit declarations and your local C toolchain.

## Editors

Configure a stdio language server for `.th` files with command `thorn lsp`.
Use `thorn lsp --v1` to enable v1 for standalone files too. No socket or daemon
is started. [LSP 3.17](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/)
capabilities: full-document sync (open, change, save, close), pushed diagnostics,
document symbols and formatting. Positions are zero-based UTF-16 units as
required by the editor, distinct from CLI diagnostic columns. Open project
source buffers override matching files in memory; the server never writes a
formatting result or executes the application. It reads the manifest, locked
dependency snapshots and C declarations from disk. Save new files before relying
on imports. Local file URIs only; max frame body 8 MiB. No completions, debugger,
cross-project rename or incremental change protocol is advertised.
