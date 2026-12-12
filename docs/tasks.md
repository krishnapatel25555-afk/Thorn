# Structured tasks and concurrent HTTP

Supported deployment for this phase: Linux x86-64, one trusted application process,
one loopback listener and an existing TLS reverse proxy on the same host. The
[example](../examples/pitwall_pool) includes an nginx block and a verified client
smoke test. Windows and macOS have native code paths and CI jobs, not a measured
deployment claim. Ordinary programs stay sequential. No new CLI flag is needed.

## Independent work

In a v1 project:

```
use std.tasks
normalize(s:str):str!str=
 ms=int(s)?
 if ms<=0:return Err("bad lap")
 str(ms)
rows=["71425","72610","72593"]
print(tasks.map(rows,2,4,500,normalize)?)
```

* `tasks.map(inputs,workers,queue,timeout_ms,work):[str]!str` starts a fixed
  pool for one call, feeds a bounded FIFO, joins every worker, then returns the
  results **in input order**. The owner blocks when the queue is full. Use
  1–64 workers, 1–4,096 waiting messages, and a 0–86,400,000 ms relative
  timeout for the entire scope (zero disables this deadline). Worker numbers
  and completion order are not deterministic. The input and output lists and
  their indexing storage are proportional to batch size, not queue capacity.
* `work` is an exact named function or lambda taking a `str` and returning
  `str` or `str!str`. Text is copied by byte length including embedded NULs.
  Local mutation stays local. Captures may be scalars or aggregates containing
  no reference-counted values. No captured strings, lists, maps, sets, enums
  or dynamic function values. Send JSON for a structured message; do not
  capture a mutable list. Checked helpers and local `&` calls remain usable.
* The checker follows resolved calls and callbacks. It rejects direct global
  access, dynamic invocation, native and OS calls, process I/O, arguments,
  explicit exit/panic, list unpacking with an implicit panic, or a nested pool.
  Use `tasks.wait`, not `std.time.sleep_ms`. A top-level variable read by
  a named worker is a global, even if assigned just once. An eligible scalar
  captured by a lambda is instead copied when the lambda is made.
* The first recorded worker `Err` requests sibling cancellation. Already
  completed successes are discarded and the error returns after join.
  Simultaneous errors race; do not rely on the lowest index winning.
  Deadlines and `tasks.cancel()` also return `Err`. Error values are the
  recoverable path. Checked runtime traps such as an unchecked invalid
  index still **end the process** with status 101, not just that request.
  Use `?`/`??` or explicit validation for input errors.

## Control inside a worker

| Function | Meaning |
| --- | --- |
| `tasks.worker()` | One-based worker number; zero on the owner thread. |
| `tasks.cancelled()` | True if this scope was cancelled or this task's deadline has elapsed. |
| `tasks.wait(ms)` | Cancellation-aware pause. Returns false if cancelled, invalid (outside 0–86,400,000 ms), the clock fails, or called outside a worker. |
| `tasks.drain()` | Stop new HTTP admissions but finish accepted requests. True only in a server worker. |
| `tasks.cancel()` | Cancel this entire map or server, including queued work. True only in a worker. |

Cancellation is cooperative. A loop doing substantial computation should poll
`tasks.cancelled()` and return promptly. Waiting and network code recheck
cancellation; no thread is forcibly stopped inside an allocator or while
owning a value. A callback that loops forever without checking can prevent
a join forever. Use an external process supervisor for a hard stop. Control
functions other than `worker` return false outside workers. Do not expose
drain or cancellation as an unauthenticated web endpoint.

## Serving requests

```
use std.http
route(r:http.Request)=http.Response(200,"text/plain",r.target)
print(http.listen(0)?)
print(http.serve(100,4,16,2000,route)?)
```

`http.serve(limit,workers,queue,timeout_ms,handler):str!str` takes over an
idle `http.listen` listener. It closes it on return, even on bad settings.
It cannot take an absent or already busy listener. No handler sees a socket
or other client's request. Handlers have the same `Request -> Response`
shape as `serve_one` but are exact functions subject to worker checks.

* `limit` is a **connection count**, including malformed and rejected work.
  A positive limit closes admission at that count. Zero runs until shutdown.
  Use the same worker and queue bounds as `map` and **1–86,400,000 ms**
  per connection from acceptance, including queue time, reading and writing.
* An accepted socket either enters the FIFO or is rejected immediately with
  a best-effort **503**. The OS listen backlog is separate. Deadlines produce
  **504** before a response begins; if a write has started it is never retried.
  A cancelled scope responds **503** where possible. Invalid framing or
  UTF-8 produces **400**, an invalid application response **500**.
  Disconnects and partial writes may leave the client without a response.
* On POSIX the first SIGTERM/SIGINT requests drain. A second delivered
  signal requests cancellation, including during drain. Signals can coalesce.
  The handlers are scoped to the serving call; do not combine them with
  another signal owner. Windows uses the count limit or worker controls
  rather than taking over the application's console.
* On success `serve` returns a line of `name=value` counters. `accepted`
  equals `completed + rejected + expired + cancelled + invalid + failed`.
  `completed` counts successful response writes including application 4xx;
  `invalid` covers wire framing or text decoding, `failed` includes bad
  responses or failed writes. `peak_active` includes socket reads;
  `peak_queue` counts waiting sockets only. A listener or worker startup
  failure returns `Err` with a reason.

This deliberately reuses the [simple HTTP subset](../examples/pitwall#http-scope):
UTF-8, fixed lengths, 16 KiB headers, 1 MiB bodies, one request per connection.
It does not offer end-to-end encryption, durable work queues, exactly-once
delivery, rate limiting, authentication or per-request memory isolation.
See [design and measurements](decisions/phase-7.md).
