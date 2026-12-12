# Pitwall with bounded workers

A real Thorn handler validates laps and computes a stint summary. The only
route with operational behavior is the read-only health check. There is no
network endpoint for shutdown, cancellation, arbitrary sleeps or control of
another client. This example is stateless: it acknowledges but does not save
telemetry.

From this directory with an installed Thorn compiler:

```sh
thorn check --library
thorn test
thorn build
./target/pitwall_pool 8080 3 4 32 2000
```

Or use `thorn run -- 8080 3 4 32 2000`. Arguments are port (0 means pick
one), number of connections (0 means run until shutdown), workers, waiting
sockets and milliseconds per connection. Defaults: `0 0 4 32 2000`.
The first output line gives the bound loopback port. Use another terminal:

```sh
curl -i http://127.0.0.1:8080/health
curl -i -H 'Content-Type: application/json' --data '{"car":"Vega","ms":71425}' http://127.0.0.1:8080/laps
curl -i -H 'Content-Type: application/json' --data '{"car":"Vega","laps_ms":[74000,73000,72000]}' http://127.0.0.1:8080/stints
```

Expected: `200 ready`, a 201 acknowledgement, and a 200 JSON response:

```json
{"car":"Vega","count":3,"best_ms":72000,"mean_ms":73000,"p90_ms":74000}
```

The mean rounds down; p90 uses nearest rank. A car has 1–128 Unicode
characters. Use 1–4,096 positive integer lap times up to 86,400,000 ms.
Bad input returns 400, over 65,536 body characters 413, unknown routes 404.
The [HTTP layer](../../docs/tasks.md) has separate **byte** limits. At the
connection limit, the listener closes and accepted work drains before the
final accounting line. Overload returns a best-effort 503, not an automatic
retry. Tune workers, queue and timeout against actual service budgets.

## Supported HTTPS path: Linux on one trusted host

1. Build once, then run `./target/pitwall_pool 8080 0 4 32 2000` directly as
   an unprivileged account under your process supervisor. Do not put the
   compiler or the service directly on a public interface.
2. Include [nginx.conf](nginx.conf) in the existing nginx `http` context.
   Set certificate and key paths to an existing certificate for the chosen
   hostname and its private key. Only nginx needs that key. Use a trusted
   certificate lifecycle, confirm key permissions, and validate with
   `nginx -t` before an operator reloads. The example binds TLS to loopback
   port 9443. Clients must verify the certificate. nginx
   [terminates TLS](https://nginx.org/en/docs/http/ngx_http_ssl_module.html)
   and [buffers requests](https://nginx.org/en/docs/http/ngx_http_proxy_module.html)
   for a fixed-length HTTP/1.0 upstream, with retries disabled. The proxy's
   64 KiB limit is intentionally stricter than the transport limit.
3. Keep both endpoints private. To make the proxy reachable on a trusted
   network, have the operator approve the specific private interface, access
   controls, client authentication, request limits and certificate names
   first. TLS alone does not authenticate application users. Do not add a
   public listener by default.
4. Before stopping, take this backend out of proxy rotation. Send SIGTERM
   to the service process; queued and active requests drain. A second delivered
   signal requests cooperative cancellation. Keep a supervisor deadline beyond
   the maximum time your callbacks take to check cancellation. Inspect the
   final counters and restart with the previously tested executable if needed.
   Process traps are fatal. A proxy is not a sandbox or failure isolation.

The [original synchronous Pitwall](../pitwall) stays available. This version
does not implement persistent connections, streaming, storage, distributed
state, a public gateway, hard CPU budgets or a TLS stack in Thorn.

## Reproduce from the repository root

```sh
cargo build --release --locked
python3 examples/pitwall_pool/tools/verify.py --thorn target/release/thorn --repeat 3
python3 examples/pitwall_pool/tools/tls.py --nginx /usr/sbin/nginx
python3 examples/pitwall_pool/tools/measure.py --requests 1000 --out load.json
```

The first Python command builds the real executable and separate test-only
handlers and runs controlled loopback schedules. The TLS probe on Linux needs
nginx and OpenSSL. It uses an ephemeral test certificate and verifies the
client's trust and address, binds only loopback, and discards the key. The
Linux measurement uses a separate HTTP run, not the TLS proxy.
[Design and evidence](../../docs/decisions/phase-7.md).
