# Pit wall: a local service written in Thorn

Run `thorn test` in this directory, then `thorn run -- 0 2`. The arguments
mean: let the OS choose a free loopback port and handle two requests. Read
the printed port and substitute it for PORT in another terminal:

```sh
curl -i http://127.0.0.1:PORT/health
curl -i -H 'Content-Type: application/json' --data '{"car":"Vega","ms":71425}' http://127.0.0.1:PORT/laps
```

Expect 200 and `ready`, then 201 and `{"car":"Vega","ms":71425}`. Other routes
return 404. A missing/empty car, malformed JSON or a nonpositive/noninteger
time returns 400. The service validates and acknowledges a lap; it doesn't
save a database or authenticate users.

[main.th](src/main.th) manages the listener. [app.th](src/app.th) is a pure
`Request -> Response` handler, independently testable without a network. An
example client in a separate Thorn project:

```
use std.http
r=http.get("127.0.0.1",int(args[0])?,"/health")?
print(r.status,r.body)
```

## HTTP scope

- `std.http` exposes synchronous `get`/`post` and `listen`/`serve_one`/`stop`.
  HTTP status is data, not a transport error. A failed operation returns
  `Err`; propagate it with `?` or decide whether to serve another request.
- One IPv4 loopback listener per process, one request per connection, no
  concurrency. Accept waits for a client. Reads/sends have timeouts; DNS and
  calls as a whole have no strict wall-clock guarantee. Only run this
  example on a trusted local machine.
- Plain UTF-8 HTTP. Sends HTTP/1.0 with Content-Length and Connection: close.
  HEAD, 204, 205 and 304 responses omit the body; HEAD, 204 and 304
  also omit Content-Length.
  Accepts the simple HTTP/1.0 and HTTP/1.1 subset with bounded headers
  (16 KiB), bodies (1 MiB) and fixed lengths or a response ending at EOF.
  No TLS, transfer coding, persistent connections, redirects, upgrades,
  binary payloads or streaming. Not intended for public deployment.
