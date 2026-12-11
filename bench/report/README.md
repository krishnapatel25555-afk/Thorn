# Phase 1 evidence

Run `python bench/prepare_large.py` before repeating the full checks or timings. See the [reproduction instructions](../../README.md#reproduce-the-research).

1. [Source tokens](tokens.md) and [machine-readable counts](tokens.json). Python 3.13.14, python-minifier 2.11.3; the generated control passed all 66 fixtures. The table is generated from the final corrected Jelly code. No model was scored on generating an unseen Thorn program.
2. [Execution times](timings.md) and [raw randomized rounds](timings-linux.json). The instrument and measured programs came from commit `9f7963a`, before the compiler correctness and benchmark build-isolation fixes. These are historical measurements, not new timings for the fixes. All timed implementations used the same otherwise idle VM, with GCC 14.2.0 as Thorn's C compiler. All five languages also passed all 66 correctness fixtures there (330 checks). The token results are not being used to infer speed.
3. [Jelly correctness](../tasks/JELLY_NOTES.md) and [all 66 Windows outcomes](jelly-windows.json). Large timeouts are stated explicitly; these descriptive durations are not mixed into the Linux performance comparison.

The decision to use a different machine for timing was intentional: the Windows computer was running unrelated jobs. The Linux results do not establish a Windows speedup, nor do they measure the effect of any single optimization versus an older version of Thorn.

New benchmark runs compile native programs in private temporary directories, without reusing the runner's or Thorn's previous build artifacts. Compilation happens before warmups and is not counted in the measured times.

# Phase 3 evidence

1. [Run-time cost](phase3-runtime.md): the 22 benchmark programs compiled by main and by this
   compiler, in v0 and v1 mode, and nine pairs of programs that do the same work the v0 way and the
   v1 way. Raw rounds: [phase3-compare.json](phase3-compare.json) and, for the two run-time costs
   that were found and removed, [phase3-compare-fixes.json](phase3-compare-fixes.json).
2. [Learnability pilot](phase3-pilot.md): Claude Haiku 5.5 and Sonnet 5.5 writing seven v1 tasks
   from spec v0 and spec v1, with Claude-native token counts for the specs and the benchmark corpus.
   Protocol, tools and every answer: [eval/phase3](../../eval/phase3/README.md).
3. Spec size and the token cost of each syntax choice: [docs/research/syntax-probe.md](../../docs/research/syntax-probe.md)
   (sections headed "Phase 3").

# Phase 4 evidence

1. [At or below C++ on 12 of 22 tasks](phase4-cpp-parity.md): run time and peak memory of every task
   built by main and by the `phase-4/cpp-parity` branch, against C++ and Rust, on one machine, with
   what each change did and what holds back the other 10 tasks. Raw rounds:
   [phase4-scorecard.json](phase4-scorecard.json).
2. [Guarded loops](../../docs/research/phase-4-guarded-loops.md): what the proof accepts and its
   effect on N-body.
