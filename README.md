# Thorn

Thorn is an experimental language for writing small, statically typed native programs in relatively few LLM tokens. The compiler is written in Rust, has no Cargo dependencies, and emits C. Thorn source uses ordinary ASCII operators, type inference and a small set of collection operations.

```
# Top ten words by frequency, then alphabetically on ties.
counts=stdin.lower.words.freq
for word,n in counts.items.sort{(-_[1],_[0])}[:10]:print(word,n)
```

## Try it

Install Rust with Cargo, and a GNU-compatible C compiler (`clang`, `gcc` or Zig's C driver). From the root of this checkout:

```sh
cargo run --release -- run examples/squares.th
# 55
cargo run --release -- check examples/squares.th
cargo run --release -- emit-c examples/squares.th -o squares.c
cargo run --release -- build examples/squares.th
```

The last command creates a standalone executable beside the source (`squares.exe` on Windows).

The specification describes Thorn v1, which adds errors as values, `&` parameters, fixed-width numbers, function types and modules. Until v1 is the default, compile with `--v1` (`cargo run --release -- run --v1 prog.th`). [Moving a program from v0](docs/migration-v1.md) lists the few v0 programs it rejects and how to fix them. No Python or tokenizer downloads are needed for the language when a compatible C compiler is on PATH. If none is installed, the compiler also recognizes `python -m ziglang cc` from an active Python environment. Set `THORN_CC` to select a compiler. On Unix, `THORN_CACHE` selects the parent of a private per-user build cache (an empty value uses the default). On Windows, each native build uses a private temporary workspace instead of reusing executables from disk.

On Unix, Thorn keeps up to **512 MiB** of cached executables and compiled runtimes (including precompiled headers) by default. Set `THORN_CACHE_MAX_BYTES` to a decimal byte count to change the limit; `0` removes completed entries after use. Empty or invalid values use the default. When over budget, Thorn removes entries too large to fit on their own first, then the least recently used. In-use or read-only entries and runtime directories containing unrelated files can keep the cache above its budget. The limit counts artifact bytes, not filesystem overhead, failed-build diagnostics, temporary files or unrelated files. Use a local filesystem with file locking and avoid sharing a cache with older Thorn versions that do not take locks.

For editor or build-tool integration, use:

    cargo run --release -- check --diagnostic-format json examples/squares.th

This check does not invoke a C compiler. JSON mode writes one versioned object
to stdout with a diagnostics array; a successful check returns an empty array.
Source and read errors return exit code 1. Paths and messages are JSON strings;
available source spans use one-based Unicode code-point positions. Without
the flag, check retains the human-readable stderr diagnostics.

### Build a project

With Rust and a C compiler installed, try the project tool in this checkout:

```sh
cargo install --locked --path compiler
cd examples/laps
thorn check --library --diagnostic-format=json
thorn test
thorn run -- fixtures/laps.csv
thorn build
```

The result is a JSON summary for two synthetic cars, then a standalone
executable in `target/`. Use `thorn new my-app` in an empty parent directory
to start your own. Projects use v1; passing a file path keeps the standalone
behavior described above.

[Project guide](docs/projects.md) · [Local HTTP example](examples/pitwall) ·
[Bounded workers](docs/tasks.md) · [Concurrent Pitwall](examples/pitwall_pool) ·
[Native bridge and dependencies](examples/bridge) ·
[Measured comparisons](examples/compare) · [Design and limits](docs/decisions/phase-5.md)

### Checking library exports

Use `thorn check --v1 --library lib.th` to check a file without a caller. You can
also pass a program that imports it. For example, if `sample.th` contains
`use lib` and calls only `lib.valid(8)`, this command also checks `lib.bad`:

```sh
thorn check --v1 --library --diagnostic-format json sample.th
```

With `bad(x:int):str=x` on the first line of `lib.th`, the command exits with
code 1 and reports `THORN_TYPE` at `lib.th:1:16`. Change the body to `str(x)`
to return a string.

On success, text output lists checked public functions and any generic ones.
JSON adds `library.checked` and `library.generic` arrays to the usual success
object. The names are sorted and use full module paths for imports.

- The check covers the entry file and its transitive imports. It checks public
  functions with types on every parameter, including functions with no parameters.
  Return types can be inferred. Private helpers (names beginning with `_`) are
  checked when reached.
- A function with any untyped parameter remains generic. Only concrete calls
  check its body for those argument types. It stays on the generic list even
  when some calls have been checked.
- The entry file still follows program rules. To check the restrictions on a
  module's top-level statements, pass a file that imports it. Neither form runs
  initializers, generates C or needs a C compiler. Ordinary `check`, `run` and
  `build` still check functions on demand.

Start with the [language specification](spec/thorn.md), [22 worked programs](bench/tasks), the [decisions and Phase 1 review](docs/decisions/phase-1.md), or the [Phase 3 decisions](docs/decisions/phase-3.md) behind v1.

Want to contribute? Start with [CONTRIBUTING.md](CONTRIBUTING.md). [AGENTS.md](AGENTS.md) has the goals, the rules, the current status and the roadmap with each next step.

## What we measured

- **Compactness:** Across the 22 submitted solutions and seven pinned tokenizers, Thorn used **40.9% fewer source tokens than the supplied Python and 28.4% fewer than minified Python**. The minified programs were actually run against all 66 fixtures. Jelly was shorter on aggregate. [Per-task counts, raw data and reproduction](bench/report/tokens.md).
- **Correctness:** `cargo test --workspace` runs parser/lexer tests and an integration harness for the repository’s golden programs, including the bundled small and medium fixtures for every Thorn benchmark (plus large fixtures if prepared). Positive feature tests and small/medium benchmark fixtures also run with the runtime's allocation checker. Tests are evidence for exercised paths, not a proof of memory safety.
- **Speed:** The compiler emits optimized native code, but throughput depends on the task and implementations. [Paired end-to-end timings, method and limitations](bench/report/timings.md). These are application timings, not a universal language ranking.

## Reproduce the research

Use a Python virtual environment for the optional research tools. Install `bench/requirements.txt` there; Git is needed for the pinned Jelly interpreter, and tokenizer files are downloaded on first use. The runtime comparisons additionally use Node.js, Rust and C++17.

```sh
python -m pip install -r bench/requirements.txt
cargo build --release
cargo test --workspace
cargo clippy --all-targets -- -D warnings
python bench/prepare_large.py
python bench/run.py check -l th --large
python bench/test_harness.py
python bench/tokens/report.py --check
python bench/run.py check -l jelly --large
python bench/measure.py --rounds 7 --output bench/.work/local-timings.json
```

A fresh checkout runs the compiler suite with the bundled small and medium cases, without fetching benchmark data. For full checks and timing, `prepare_large.py` regenerates the 22 large inputs and retrieves the 22 frozen reference outputs from the [fixture release](https://github.com/skylarryan212-maker/Thorn/releases/tag/phase-1-fixtures-v1). It verifies all 44 files against the checked-in SHA-256 manifest. Use `--archive PATH` for an offline copy.

The Jelly check deliberately returns a nonzero status if a fixture exceeds its 180-second limit. [See the actual coverage](bench/tasks/JELLY_NOTES.md), not just counts of solutions in the repository. Timing is not run as part of `cargo test`; use an otherwise idle machine.

Licensed under [Apache-2.0](LICENSE).
