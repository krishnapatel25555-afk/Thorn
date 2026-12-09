# Jelly baseline

All 22 tasks have a Jelly solution. In the Phase 1 Windows check, **63 of 66 fixtures passed**: 22/22 small, 22/22 medium and 19/22 large. No fixture was skipped. All programs which finished within the time limit matched expected output. See the [per-fixture results](../report/jelly-windows.json).

| Large fixture | Result with the 180-second limit |
| --- | --- |
| 04-collatz | Timed out at the one-million input. The submitted solution searches without the memoization used in other baselines. |
| 16-bank | Timed out. No claim about the unobserved output. |
| 20-shortest-path | Timed out. No claim about the unobserved output. |
| 22-nbody | Passed at 200,000 steps in 139 seconds in this run; sensitive to machine load. |

The previous runner skipped 17 large fixtures because their text exceeded a 30,000-character argv guard. The runner now sends input through stdin and supplies Jelly with a single scalar integer or text argument **inside** the process. Programs that read stdin can still do so. It does not evaluate fixture text as Python. The wrapper selects UTF-8 output before importing the upstream library, so native Jelly newline operations also produce real newlines on Windows.

This check found a semantic error in the grade report: it originally sorted students after rounding their averages to cents. It now ranks the unrounded mean and rounds only for display. A targeted regression uses two averages that both display as `63.00` and checks their order.

Reproduce with the pinned interpreter from `bench/requirements.txt`:

```sh
python bench/run.py check -l jelly -a
python bench/test_harness.py
```

The first exits nonzero if any fixture times out; it does not silently drop large inputs. [Token totals](../report/tokens.md) include the source of all 22 programs, and are not a substitute for this correctness table.
