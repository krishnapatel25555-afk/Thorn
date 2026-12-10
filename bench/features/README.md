# Feature pairs

Each pair does the same work twice: `NAME.v0.th` the Thorn v0 way, `NAME.v1.th` with a v1 feature.
[bench/compare.py](../compare.py) times both, to measure what the feature costs at run time. Both
programs must print `NAME.out`, which `NAME.py` computes independently in Python.

`NAME.in` holds the size the programs read from stdin. Sizes are set so that each program runs for at
least 100 ms on the reference machine, so process start-up (about 2 ms) does not hide the work. The
size is read at run time so the C compiler cannot fold the loop away.

| pair | v0 | v1 | input |
|---|---|---|---|
| `results` | a sentinel `-1`, checked at each of two calls | `int!str`, passed up with `?`, caught with `??` | n = 300,000,000 |
| `results_deep` | the same through `d` recursive calls, which the C compiler cannot inline | `int!str` and `?` through the same calls | n = 30,000,000, d = 8 |
| `small_results` | sentinels in `int` | `i32!i32` and `u8!u8` results with wrapping arithmetic; this pair mixes results with narrow number types | n = 150,000,000 |
| `parse` | `w.isdigit?int(w):0` | `int(w)??0` | n = 100,000 rounds of 1,000 words |
| `dispatch` | `ap(k,x)` branches on a code; each call takes the previous result | a list of function values, `fs[k](x)` | n = 200,000,000 |
| `dispatch_calls` | the same, with independent calls | the same | n = 300,000,000 |
| `inplace` | `xs=add(xs,v)` returns the changed list | `add(&xs,v)` changes it in place | 20,000 pushes, no input; too short to time well |
| `inplace_large` | the same | the same | n = 500,000 rounds of 1,000 pushes |
| `wrapping` | 32-bit FNV-1a in `int`, kept in range with `&0xFFFFFFFF` | `u32` with the wrapping multiply `*%` | n = 3,000 rounds of 100,000 bytes |

The v1 programs of the result pairs declare their types, which inference would also find, so that the
C they compile to is fixed. [phase3-runtime.md](../report/phase3-runtime.md#tokens-in-the-pairs) gives
every pair's token counts, with and without those declarations.

What a pair measures is narrow: one feature, written one way, in a loop. `dispatch` and
`dispatch_calls` show how much the answer depends on the code around the feature. Read the ratios with
the programs beside them, and do not generalize from one pair to a whole program.
