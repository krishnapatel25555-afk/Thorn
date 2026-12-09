# Benchmark tasks

Each directory is one programming task with an exact specification (`task.md`), test inputs
(`tests/*.in`) and expected outputs (`tests/*.out`), plus one solution per language:

| file | language | how it runs |
|---|---|---|
| `sol.py` | Python 3.13 | `python sol.py` |
| `sol.js` | JavaScript (Node 24) | `node sol.js` |
| `sol.rs` | Rust 1.92 (std only) | `rustc -C opt-level=3` |
| `sol.cpp` | C++17 (std only) | `clang++ -O2` (Zig's bundled clang on Windows) |
| `sol.jelly` | Jelly | `python -m jelly fu sol.jelly "<input>"` |
| `sol.th` | Thorn | `thorn build` |

Programs read stdin and write stdout. Jelly takes the input as its first command-line argument instead.

## Fairness rules for baseline solutions

- Idiomatic, clean code that a strong engineer would ship in that language: standard library only,
  conventional names, the language's standard formatting, no comments.
- No golfing and no artificial verbosity. Jelly is the exception: it is a golfing language by design.
- Efficient algorithms and fast I/O, so every solution handles the large input (`tests/3.in`).

## Expected outputs

`tests/1.out` is the hand-checked example from `task.md`. Outputs for the generated inputs come from
`python bench/run.py consensus`: they are accepted only when at least three independently written
implementations (Python, JavaScript, Rust, C++) produce identical output.
