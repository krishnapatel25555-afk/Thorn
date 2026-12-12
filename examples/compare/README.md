# Application comparison

These are end-to-end controls for [Laps](../laps) and [Pit wall](../pitwall),
not a compiler optimization claim, a 38-task score, production load testing
or an AI token study. They show whether the new tools and modules work
together, and what these particular implementations cost.

```sh
# From the repository root, with Rust, a C compiler, Python 3.10+ and Node 18+.
cargo build --locked --release -p thorn
THORN_CC=gcc python3 examples/compare/measure.py target/release/thorn > block-a.json
THORN_CC=gcc python3 examples/compare/measure.py target/release/thorn > block-b.json
```

The comparison generates synthetic data in a temporary directory and talks
only to loopback. Linux uses `cc` for the RSS meter. On other hosts timings
are available without RSS; point the command at `thorn.exe` on Windows.
See [block A](apps-final.json) and [block B](apps-repeat.json) for every
retained sample, tool versions, seed, fixture and expected-output hashes.

## Measured results

Linux x86-64, GCC 14.2, Thorn release compiler (candidate `b8a4635`),
Rust 1.92 (`rustc -O`), CPython 3.12.16, Node v24.24.0. Two consecutive
blocks; each cell is the median of nine runs in **A / B**. Prebuilt
executables. One discarded warm-up per implementation per block, shuffled
order with the same fixed seed each block. Lower is better.

| Laps: 64,000 records | Wall time (ms) | Peak RSS (KiB) |
|---|---:|---:|
| Thorn | 10.79 / 10.64 | 6,784 / 6,784 |
| Rust | 7.47 / 7.32 | 1,960 / 1,960 |
| Python | 62.33 / 56.47 | 14,100 / 14,100 |
| Node | 94.14 / 88.55 | 55,076 / 55,128 |

Laps includes process startup, validation, file I/O, grouping 500 laps each
for 128 cars, sorting by best lap and car name, and writing JSON. Each
implementation rejected a duplicate lap before timing; all 72 timed
invocations matched the independently generated output byte for byte
(after CRLF normalization). Rust borrowed slices of the input; Thorn's
`lines` materialized a list. These programs agree on the stated workload,
not necessarily on all irregular CSV or integer inputs. The Rust version
was faster and used less memory.

| Pit wall: 250 requests | Wall time (ms) | Startup to port (ms) | Peak RSS (KiB) |
|---|---:|---:|---:|
| Thorn | 27.49 / 28.10 | 1.69 / 1.63 | 640 / 640 |
| Python | 40.14 / 44.18 | 42.42 / 43.46 | 14,208 / 14,208 |
| Node | 55.75 / 61.79 | 53.31 / 56.52 | 44,996 / 45,000 |

A single Python driver sends 20 warm-up requests before each timed set of
250 sequential, fresh connections. The mix repeats: health, valid Unicode
lap, unknown route, missing fields, malformed JSON. Three of five are
negative tests. All 13,500 timed replies matched status, Content-Type,
Content-Length and body. Wall time includes client work and loopback,
not startup. We compare with Python and Node servers, **not** a Rust
server. Those stacks offer features beyond Thorn's narrower HTTP subset;
these results do not establish a general HTTP throughput advantage.

Peak RSS is the Linux child high-water mark from a small C parent using
`wait4`. Controls in both blocks measured 384 KiB for `true` and 71,936 KiB
for Python touching 64 MiB. This avoids attributing the Python driver's
larger memory footprint to a small native child. RSS includes runtime and
shared pages and can be coarse for short programs. The meter adds a small
common startup cost. Neither compiler cost nor startup on cold storage is
measured. Hardware, load and toolchains affect results.
