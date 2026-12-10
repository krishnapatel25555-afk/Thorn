# Phase 3 learnability pilot

Can a model that has only read the spec write correct programs that need the v1 features? And
on such tasks, does the larger v1 spec pay for itself against v0? This is a pilot: seven tasks, two
Claude models, one sample per cell. The protocol, tooling and data are in
[eval/phase3](../../eval/phase3/README.md).

**Setup.**
- **Tasks.** Seven original tasks, frozen before any Thorn solution or trial. The author of the v1
  features wrote them to exercise those features, so they are not held out from the design.
- **Cells.** Spec v0 or spec v1 (the full spec, pinned by SHA-256), crossed with Claude Haiku 5.5 and Claude Sonnet 5.5.
- **Trials.** Each trial is a fresh Claude Code Explore subagent. It reads one prompt file (preamble, spec, task) and replies with the program. It cannot compile, run or look anything up.
- **Grading.** A failing answer gets one repair turn with the compiler's message. Answers are built with this branch's compiler, in the cell's mode, and run on two tests: the example from the task and a hidden one.

## Correctness

Tasks passed on the first try and after one repair, of 7. Run B is the main run. Run A was an
earlier run whose subagents also saw the repository's agent instructions (AGENTS.md); it is kept
because its failures are informative.

| Model | Spec | Run B first / final | Run A first / final |
|---|---|---:|---:|
| Haiku 5.5 | v0 | 6 / 7 | 6 / 6 |
| Haiku 5.5 | v1 | 6 / 6 | 4 / 7 |
| Sonnet 5.5 | v0 | 7 / 7 | 7 / 7 |
| Sonnet 5.5 | v1 | 7 / 7 | 7 / 7 |

Across both runs, the 56 trials and their 6 repairs made 8 failed attempts, all by Haiku and all at
compile time. None came from a v1 feature:

| Cause | Failures |
|---|---|
| Python's `and`/`or` in a condition | 2 (Haiku v0, Runs A and B) |
| Python's `a if c else b` | 2 (Haiku v1 in Run B, first try and repair) |
| tuple assignment to list elements, `st[-1],st[-2]=st[-2],st[-1]`, valid v1 since the review | 1 (Haiku v1, Run A) |
| a `match` on strings without the final `_:` arm | 1 (Haiku v1, Run A) |
| an unfinished stub (Run A's tool-call budget ran out) | 1 (Haiku v1, Run A) |
| a type error in the program's own design | 1 (Haiku v0, Run A repair) |

The Run B repair that failed fixed the reported conditional on line 5 and left a second one, already
in the first try, on line 30. That is why parse errors now name the Thorn spelling of these Python forms (`&&`, `||`, `!`,
`c?a:b`, `{x->e}`). The pilot was not rerun with the new messages, so their effect is not measured.

The swap of two list elements was an error when the pilot ran. One of the design review's fixes made
tuple assignment take places (`eca23aa`), and with the current compiler that Run A answer passes both
tests. The tables keep the verdicts as graded; [eval/phase3/README.md](../../eval/phase3/README.md#regrading)
says how to reproduce them.

Sonnet passed all 28 of its trials on the first try. Every time a model chose a v1 feature, it used
it correctly:

| Task | Haiku v1 | Sonnet v1 |
|---|---|---|
| 01-ledger | `??` | `??` |
| 02-rpn | (none) | `??` (`??return`) |
| 03-checksums | fixed width, wrapping | (none) |
| 04-ipv4 | (none) | (none) |
| 05-events | `??` | (none) |
| 06-stats-module | modules | modules |
| 07-expressions | results, `?`, `&` | results, `?` |

Neither model used function values on 05-events, the task written for them: both dispatched on the
event name with `match`. Counting the 14 v1 answers, `??` appears in 4, `?` in 2, modules in 2,
fixed-width numbers in 1, `&` in 1 and function types in none. So the pilot says little about how
well models learn `&` or fixed-width numbers, and nothing about function types.

## Tokens

Claude-native counts, from the usage the API reported for each subagent call. *Prompt as read* is
how much a trial's context grew when it read its prompt, minus the instructions Claude Code adds
after a subagent's first tool result (measured separately: 2,215 tokens for Haiku, 2,192 for
Sonnet). *Task tokens* add the repair message and every output token, thinking included. The
subagent's fixed context and the re-reading of context on each call are left out because they depend on the
harness, not on the language. *Final source* is the pinned-tokenizer mean of the final answers.

| Model | Spec | Prompt as read | Repair input | Output (thinking) | Task tokens | Per correct | Final source |
|---|---|---:|---:|---:|---:|---:|---:|
| Haiku 5.5 | v0 | 35,394 | 165 | 40,596 (36,451) | 76,155 | 10,879 | 2,117.9 (7) |
| Haiku 5.5 | v1 | 44,704 | 125 | 33,302 (29,167) | 78,131 | 13,022 | 1,674.3 (6) |
| Sonnet 5.5 | v0 | 35,394 | 0 | 10,515 (6,625) | 45,909 | 6,558 | 2,213.6 (7) |
| Sonnet 5.5 | v1 | 44,704 | 0 | 9,828 (6,038) | 54,532 | 7,790 | 2,099.4 (7) |

On the tasks both specs solved, the v1 programs were shorter:

| Model | Tasks | v0 source | v1 source | Change |
|---|---:|---:|---:|---:|
| Haiku 5.5 | 6 | 1,752.0 | 1,674.3 | −4.4% |
| Sonnet 5.5 | 7 | 2,213.6 | 2,099.4 | −5.2% |

Almost all of that saving is on 07-expressions, a recursive-descent parser whose errors pass
through every level: errors as values made it 19.5% shorter for Haiku (592 → 477 tokens) and 14.3%
for Sonnet (655 → 562). Without it, v1 programs were 3.3% longer for Haiku and 1.3% shorter for
Sonnet, and the v1 answer was longer on four tasks for each model, of the six that Haiku solved with
both specs and Sonnet's seven. On the other tasks the two versions are within about 15% either
way:

| Task | Haiku v0 | Haiku v1 | Sonnet v0 | Sonnet v1 |
|---|---:|---:|---:|---:|
| 01-ledger | 321.1 | 329.9 | 346.9 | 357.3 |
| 02-rpn | 365.9 | 350.3 (failed) | 373.6 | 346.4 |
| 03-checksums | 205.4 | 216.0 | 149.1 | 156.9 |
| 04-ipv4 | 224.9 (repair) | 256.9 | 277.0 | 279.6 |
| 05-events | 222.6 | 208.7 | 217.0 | 199.3 |
| 06-stats-module | 185.9 | 186.3 | 194.9 | 198.4 |
| 07-expressions | 592.1 | 476.6 | 655.1 | 561.6 |

**The v1 spec does not pay for itself on tasks this short.** Reading it costs 1,330 more native
tokens per task than v0 (1,219 for the spec itself, the rest is the Read tool's line numbers).
v1's shorter programs and shorter reasoning (output fell 18% for Haiku and 6.5% for Sonnet) save
less than that. Sonnet solved all seven tasks with both specs, so its 18.8% rise in tokens per
correct program is the spec's cost. Haiku's per-correct figure rose 19.7%, but mostly because it
solved one task fewer with v1 (6 against 7); its task tokens rose only 2.6%. This is the result
Phase 2 found for v0 against other languages: on short, cold tasks, the spec is a fixed cost that
the program cannot win back. With seven tasks and one sample, the differences in output and
correctness are within what chance could produce; the spec's cost is not, since every trial pays
it.

## Claude's tokenizer

Claude's tokenizer was a known gap: it needs the token-counting API. The same subagent usage
measures it. When a subagent prints a file, its context grows by the file's token count plus a few
tokens of framing. Haiku and Sonnet gave the same counts up to a constant 24 tokens per call.

| Text | Pinned mean of 7 | Claude-native |
|---|---:|---:|
| spec v0 | 2,835 | 3,932 |
| spec v1 | 3,766 | 5,151 |
| 22 solutions, Thorn | 3,252 | 4,340 |
| 22 solutions, Python | 5,499 | 7,460 |
| 22 solutions, JavaScript | 6,283 | 8,650 |
| 22 solutions, Rust | 7,918 | 11,411 |
| 22 solutions, C++ | 8,592 | 11,855 |
| 22 solutions, Jelly | 2,151 | 2,799 |

Each language's 22 solutions are one concatenated file, so the pinned totals differ slightly (at most
1%) from [tokens.md](tokens.md). The spec v1 row is the version the pilot read (`eval/phase3/specs/v1.md`);
the review's fixes have since added 90 pinned tokens to the spec in the repository. With Claude's tokenizer, Thorn's lead is a little larger:
41.8% fewer tokens than Python (40.9% pinned), 62.0% fewer than Rust (58.9%), and Jelly is 35.5%
smaller than Thorn (33.8%). Claude's tokenizer counts more tokens than the pinned mean for every
language: 34% more for Thorn, 36% for Python, 38% for JavaScript and C++, 44% for Rust.

## Limits

- Seven tasks and one sample per cell cannot separate small differences. The token difference that
  matters most here, the spec, is a fixed cost and does not depend on sampling.
- The language, the tasks and the reference solutions are by the same author, so the tasks may suit
  Thorn's builtins. They were written to need the v1 features, not to favour either spec, and they
  are not held out from the design of those features.
- Subagents run inside Claude Code with its own system prompt and instructions, not as bare API calls.
  Run B used Explore subagents, which receive no repository instructions. Run A's subagents also saw
  AGENTS.md and CLAUDE.md, which describe Thorn, so only its correctness is reported.
- Only Claude models were tested. Phase 2 tested an OpenAI model on different tasks; the two are not
  comparable.
