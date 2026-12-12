# Phase 5: opt-in source projects

This is the first usable-project implementation, not a claim that Thorn
now provides all the APIs of a mature ecosystem. [Try a project](../projects.md)
and see [the applications](../../examples/compare/README.md). The implementation
was independently reviewed and merged in [PR #54](https://github.com/skylarryan212-maker/Thorn/pull/54) at `dfc2f97` after Linux, Windows and macOS CI and evaluation preflight passed. A published release is separate.

## Boundaries

1. **Explicit v1 projects, unchanged standalone commands.**
   Follow the [architecture proposal](phase-4-architecture.md) by
   preserving file paths, source text and graph edges until the regular
   checker has seen the full program. Import a module once even when
   multiple users instantiate different generics. No mandatory new syntax,
   separately compiled interface or serialized type IDs. No replacement
   backend, precompiled header cache or new optimization passes.
2. **Rebuild conservatively.** A command takes a fresh source snapshot.
   It rechecks the whole reachable program, including initialization and
   global reads through callbacks. The ordinary C path can reuse an existing
   build matched by generated content and compiler options. If a native or
   OS bridge is in the import closure, compile it afresh in a private workspace,
   because external headers can change independently of generated C. This
   trades build time for correctness. No incremental parsing or build-speed
   win claimed.
3. **Local pinned sources, not a registry.** Explicit paths, one version
   per package name, transitive SHA-256 pins and package-local imports keep
   builds offline. Both graph traversal and module ordering are deterministic.
   Digest inputs are the LF-normalized manifest followed by each sorted
   module name and LF-normalized content. Each part is framed by its byte
   length as a big-endian u64. The lock is a drift check, not a signature
   or a promise of byte-identical binaries across toolchains. An owned app
   may opt into native code; dependency manifests cannot.
4. **Thorn APIs, small host boundary.** Algorithms, text, paths, JSON, HTTP
   routing and application code are Thorn. Existing runtime intrinsics handle
   file I/O. The compiler ships the OS adapter for clocks, process creation and
   sockets. POSIX uses spawn, clocks and sockets; Windows uses Unicode
   CreateProcess, Windows clocks and Winsock. The C bridge passes scalars and
   length-delimited UTF-8, not Thorn object layouts. Borrowed arguments last
   one call; copied results use producer-defined release. There is no new
   Rust crate dependency. This ABI does not isolate untrusted C.
5. **Tools check, never run.** Project JSON diagnostics extend the existing
   CLI report. Stdio editor diagnostics can use unsaved buffers. Editor and
   CLI formatting share a token-preserving, parsed compact layout. This is
   a consistent spelling policy, not a guarantee of the mathematical minimum
   across tokenizers. Tooling doesn't run tests or compile C to answer an
   editor request.

## Checks and gaps

Run the [contributor checks](../../CONTRIBUTING.md#tests-and-evidence).
[Project integration tests](../../compiler/tests/projects.rs) exercise a
clean starter, missing modules, diamond imports, edits to exported records
and global-reading callbacks, warm vs fresh results and panic locations,
source dependencies, native header edits and cleanup, formatter behavior,
editor buffers, child process status, file I/O, and real loopback requests.
The formatter also reparses and checks idempotence on the corpus without
rewriting it. Keep native Linux, Windows and macOS CI as merge gates; a cross
link of a sample application is not a native test.

Not in this pass: a public registry, shared-object loader, shell command API,
full Unicode normalization, TLS, asynchronous or public HTTP service,
editor-specific clients, a stable binary ABI or the Phase 6 agent study.
See [the public modules](../../compiler/std) and [the guide](../projects.md)
for limits and further examples.

## Independent review

A second pass on the implementation (base `42a97a5`, first candidate
`609664b`) found integration issues rather than a need to change the
compiler architecture:

- Stop at a nested manifest when loading or formatting a project. Previously
  a library under `src/` could appear twice, and `thorn fmt` changed its
  contents without updating the lock. Verify that both pins and imports
  survive a parent format without exposing the library's internal modules.
- Preserve editor line endings as the CLI does. Recognize only lettered
  drive prefixes and reject names that cannot fit the file runtime's buffer.
  Use slash paths consistently in the application comparison.
- Forward redirected child stdio on Windows with an explicit list of the
  three duplicated handles. Check the child's captured output, not just its
  exit status.
- Suppress bodies on HEAD, 204, 205 and 304 responses. A 304 can describe
  the selected representation's length without sending the representation;
  check that case against a separate loopback responder.

The original application timings remain measurements of that earlier
revision. A repeat of the controls on the revised implementation checks
outputs only. The first Windows CI run caught an include directory spelling that Zig did not accept. The fix preserves the private workspace and verifies that the include path resolves to the same directory. All 79 tests passed on native Windows; the final revision then passed [Linux, Windows and macOS CI](https://github.com/skylarryan212-maker/Thorn/actions/runs/48902134964) and [evaluation preflight](https://github.com/skylarryan212-maker/Thorn/actions/runs/48902134965). This review is separate from the Phase 4 architecture and optimization reviews. Phase 6 is ready but not started; the study is tracked in [#12](https://github.com/skylarryan212-maker/Thorn/issues/12).
