# Phase 7: concurrent services

**Scope decision.** Implement explicit, structured worker scopes in v1
projects, not a new default for every program. Support the first deployment
on Linux x86-64 behind a same-host nginx TLS terminator. Provide Windows
and macOS paths for CI. Do not run the Phase 6 study, introduce a new
backend, introduce language-level reference types or make a public-service
readiness claim. See the [API](../tasks.md) and
[operator guide](../../examples/pitwall_pool).

## Ownership and execution

The [Phase 3 proposal](phase-3-concurrency.md) considered shared reference
counts. This implementation instead passes UTF-8 messages across a copy
boundary. There is no shared mutable Thorn heap to maintain. The costs
are two copies at the boundary for batch results, plus owner storage for
the whole batch. A large graph must be encoded explicitly; we do not claim
this wins over marking, biased counting, or a generic parallel map. Ordinary
sequential executables retain the existing allocator and reference counting.
Task executables use the system allocator or debug allocator, thread-local
debug counters and output state. All immortal literal and character strings
have both normally lazy caches computed before the first worker starts.

* The [checker](../../compiler/src/task_check.rs) walks the resolved
  monomorphic call graph including builtin callbacks. Only scalar data and
  unmanaged aggregates may inhabit an exact closure's environment. It
  rejects global reads/places, dynamic calls, user and host C bindings, I/O,
  nested pools and explicit exit/panic. This is one enforced effect boundary
  (catalogue 10 and 18), not a proof of termination or total correctness.
* A [generated adapter](../../compiler/src/codegen/tasks.rs) copies the
  environment by value and creates an owned local input string. A consuming
  parameter owns that input; otherwise the adapter releases it. Output bytes
  are copied before releasing the local result. For maps the owner keeps
  input views live until join, each job writes one distinct outbox slot,
  and the owner copies or discards all slots after join. For HTTP the
  worker writes directly to the socket it owns, not a global peer.
* The [native scope](../../compiler/runtime/tasks.c) owns the fixed thread
  pool and mutex-protected FIFO. Queue counts, closing state and worker
  peaks share the lock. Cancellation and drain are atomic. Workers loop
  on the condition predicate. A partial startup joins already-created
  threads. A map producer waits on space, not another worker. First error
  wakes it, and all paths join before the owner can release inputs. No
  detached tasks, task handles, asynchronous callbacks or unbounded
  cross-task channel. No new Cargo dependencies.
* The service owner accepts nonblocking loopback sockets, passes each
  at most once or rejects it, then closes the listener and joins workers.
  The queue bounds accepted waiting sockets, not the OS backlog or the
  memory an application chooses to allocate. Host read/write paths
  check readiness in short intervals and use a monotonic deadline
  starting at acceptance. These checks interrupt idle network waits,
  not arbitrary CPU code. The first delivered POSIX stop signal drains;
  a second requests cancellation. Signal handlers only touch a lock-free
  atomic. Windows supports the explicit controls and finite limit.
* A checked trap is process-fatal, not recoverable cancellation. Worker
  traps end with status 101 without racing process exit handlers. Use
  recoverable errors on untrusted data. One real handler exposed a pre-existing
  C emission error: every arm of its final match returned already. The
  [regression](../../tests/v1/run/match_returns.th) covers the extra
  nonexistent result that had been passed to a retain function.

## Measured on Linux

Two clean checkouts ran four paired rounds each. The second includes
the explicit-return correction and extra shutdown diagnostics. Compare
worker counts **within** a checkout, not revisions across time.

| Checkout / workers | Validated POSTs | Requests/s | p50 ms | p95 ms | p99 ms | Maximum RSS KiB | CPU seconds / wall second |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 6c4f8d9 / 1 | 32,000 | 2,002 | 3.88 | 4.65 | 6.58 | 1,264 | 1.00 |
| 6c4f8d9 / 4 | 32,000 | 4,643 | 1.47 | 2.77 | 5.42 | 2,312 | 2.91 |
| b49a854 / 1 | 32,000 | 1,865 | 4.02 | 5.37 | 8.61 | 1,264 | 0.99 |
| b49a854 / 4 | 32,000 | 4,752 | 1.51 | 2.67 | 4.84 | 2,316 | 3.18 |

The later run delivered **2.55×** the request rate at **1,052 KiB**
more peak resident memory. Its four-worker p99 across individual runs
ranged from 3.48 to 6.06 ms. Every measured response matched the
independent Python integer oracle. No overload, timeout or failed write
occurred in this workload; overload is exercised separately.

**Method.** Linux 6.18.64 on an x86-64 AMD EPYC 9V74 VM, CPUs 0–5 for
both client and service. Rust 1.92.0 release compiler, generated C built
by GCC 14.2.0 at -O2, Python 3.12.16. Each fresh process had queue capacity
32 and a 5,000 ms request deadline. Eight closed-loop clients each made
1,000 requests over **new HTTP loopback connections**, each with 1,024
synthetic lap times to parse, validate, sort and summarize at
`POST /stints`. The caller checked count, minimum, integer mean, nearest-rank
p90 and car name. Per trial: 40 unmeasured warmups, 8,000 timed requests,
one unmeasured health check. Seed 71, balanced shuffled order. No filtered
outliers. The table reports medians of trial rates, nearest-rank
percentiles and CPU ratios, but the largest per-process high-water mark.
See [all trial records](data/phase7-load.json) and
[measurement code](../../examples/pitwall_pool/tools/measure.py).

Each request timer starts before connection setup and ends after reading
the body. Trial throughput also includes client validation. CPU is server
user plus system ticks divided by elapsed time and clock frequency.
Memory is Linux `VmHWM` on the running server after the timed requests;
it excludes client, compiler, nginx, kernel socket buffers and post-run
cleanup. Kernel RSS accounting is approximate. These are shared-VM
measurements, not a sustained-load guarantee, open-loop saturation curve,
TLS performance estimate, or comparison to another language. Short pilot
runs checked the harness and are not pooled with these full rounds.

## Verification and review decision

A clean Linux run passed formatting, Clippy, and all 95 workspace tests
with 44 verified large fixtures restored.
The four focused CLI tests and three full lifecycle repetitions also passed
separately with ThreadSanitizer, AddressSanitizer plus UBSan (leak detection
off) and Thorn's debug allocator. No such run exhausts possible schedules.
Rust target checks and Clippy passed for Windows x64 MSVC and macOS Arm64.
Zig 0.17.1 cross-compiled and linked the generated C and host adapter as
Windows x64 GNU and macOS Arm64 executables. They were not run natively
here. The [CLI tests](../../compiler/tests/tasks/mod.rs)
cover UTF-8 and embedded NULs, ordered results, closure snapshots, local
mutation, callback effects, explicit cancellation, deadlines, worker
errors, trap status and listener ownership. The
[replay harness](../../examples/pitwall_pool/tools/verify.py) drives a
compiled application plus temporary control handlers, never management
routes in the deployable app. Twelve repeated schedules included:

1. Keep a request incomplete; another client gets its response first.
2. Hold the worker and fill the FIFO. Observe 503 before releasing the
   worker. In a separate schedule cancel the admitted queue instead.
3. Check 400 on bad framing/UTF-8, 500 on an invalid handler response,
   504 for idle I/O and a cooperative wait, then a healthy request.
4. Drain by handler and by SIGTERM; cancel active work by handler and
   blocked I/O by a second signal. Counters must reconcile every connection.

This replays externally controlled ordering (catalogue 19), not every
OS interleaving. The [TLS probe](../../examples/pitwall_pool/tools/tls.py)
validated the shipped configuration with nginx 1.26.3, an ephemeral test
certificate, client-side address and certificate verification, HTTP 200
and 201 responses. Neither endpoint was public.

**Review decision:** retain this scoped copy boundary and explicit bounded
pool for review. Do not enable implicit concurrency, loosen the effect
boundary, or claim server-grade fault containment based on these tests.
Review lifetime transfer, the call graph, deadline/cancellation behavior
and shutdown independently before release. Cross-builds are not substitutes
for native CI. Unrestricted shared objects, structured async I/O, a public
listener, distributed state and transparent parallelization are out of scope.

## Reproduce

Use a clean checkout with the normal build prerequisites and Python 3.
The TLS probe additionally needs local nginx and OpenSSL. The load test
uses Linux procfs. Pin the same CPUs where available.

```sh
python3 bench/prepare_large.py
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release
python3 examples/pitwall_pool/tools/verify.py --thorn target/release/thorn --repeat 12
python3 examples/pitwall_pool/tools/tls.py --nginx /usr/sbin/nginx
taskset -c 0-5 python3 examples/pitwall_pool/tools/measure.py --requests 1000 --out load.json
```

Repeat the task CLI and lifecycle tests with each instrumentation setting
separately. Do not time instrumented binaries.

```sh
for flags in '-DTHORN_DEBUG_ALLOC' '-fsanitize=thread -g -no-pie' '-fsanitize=address,undefined,float-cast-overflow -fno-sanitize-recover=all -no-pie'; do
  export THORN_CC="gcc $flags" ASAN_OPTIONS=detect_leaks=0
  cargo test --locked --test projects tasks::
  python3 examples/pitwall_pool/tools/verify.py --thorn target/release/thorn --repeat 3
done
unset THORN_CC ASAN_OPTIONS
```
