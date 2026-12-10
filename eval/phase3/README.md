# Phase 3 learnability pilot

A small check, not a study: can a model that reads only the spec write correct programs that need the
v1 features, and does the larger v1 spec pay for itself against v0 on such tasks? The Phase 2
harness ([eval/README.md](../README.md)) targets paid APIs and sealed corpora; this pilot uses Claude
subagents, as the owner suggested, and keeps the same rules for evidence where they apply.

Results: [bench/report/phase3-pilot.md](../../bench/report/phase3-pilot.md).

## Protocol, fixed before any trial

- **Tasks.** Seven original tasks in `tasks/`, each needing at least one v1 feature: results and `&`
  (01 ledger), dispatch and errors (02 RPN), 32-bit wrapping arithmetic (03 checksums), byte parsing,
  32-bit masks and errors (04 IPv4), function values (05 events), modules (06 statistics), a parser
  with a shared cursor and errors through recursion (07 expressions). Test 1 is the example shown in
  `task.md`; test 2 is hidden from the model. The tasks were committed before any Thorn solution or
  model trial (see the git history of this folder). They are not held out in the Phase 2 sense: the
  author of the v1 features wrote them while designing those features, to exercise them.
- **Expected outputs** come from `ref.py`. A Thorn v1 reference, `ref.th`, written after the freeze,
  must produce the same bytes on every test. Both are by the same author: two implementations, not two
  reviewers.
- **Cells.** Spec v0 (as of commit `9be90f7`, compiled without a flag) or spec v1 (`specs/v1.md`, a
  frozen copy of this branch's spec, compiled with `--v1`), crossed with Claude Haiku 5.5 and Claude
  Sonnet 5.5: 7 × 2 × 2 = 28 cells, one sample each. The prompt is a fixed preamble, the spec and the
  task; `prompt.py` builds all 14 and checks each spec's SHA-256.
- **Grading.** The answer is built with this branch's compiler in the cell's mode and run on both
  tests with a 10-second limit; standard output must match, ignoring trailing whitespace as
  `bench/run.py` does. Answers are screened for `read` and `write` before they run. That check is a task-rule filter, **not a sandbox**. Regrade only trusted programs locally; run unfamiliar submissions in a disposable environment with no credentials, network access or sensitive files. A build that exceeds its 600-second limit is recorded as a failed attempt with the timeout reason; the grader continues with the next answer.
- **One repair.** A failing answer gets one more turn with the compiler's diagnostic, the runtime
  error, or the first wrong line on the example (never hidden output). The model replies with the
  whole program again.
- **Measures.** Passing on the first try and after the repair; tokens of the final answer, with the
  seven pinned tokenizers ([bench/tokens/registry.py](../../bench/tokens/registry.py)); Claude-native
  usage where the subagent harness reports it.

## How the trials ran

Each trial was a fresh Claude Code subagent with this instruction, naming its prompt file:

> This is a closed-book test of writing code from a language specification. Make exactly one tool
> call: Read on …/prompts/v1-07-expressions.md, which holds the instructions, the specification and the
> task. Then give your answer in your reply. Do not use any other tool, open any other file or look at
> the repository: you may not compile, run, search or look anything up. Reply with only the complete
> program in a fenced code block or, when the task asks for several files, in the format it gives.

A failing answer got the compiler's message in this form, with no other help:

> Your program does not compile. The compiler says: (the message) Reply with the whole corrected
> program in the same format, with no other text. Do not use any tool.

- **Run B, the main run**, used Explore subagents. They start without the repository's agent
  instructions (AGENTS.md, CLAUDE.md), so the spec in the prompt is all they know of Thorn. All 28
  first tries made exactly one tool call, the Read; the two repairs made none.
- **Run A, a preliminary run**, used general-purpose subagents that read the prompt and wrote their
  answer with the Write tool, at most two tool calls. Their context also held AGENTS.md and
  CLAUDE.md, which describe Thorn, so Run A is not a closed-book test; only its correctness is
  reported. One Haiku answer in it is an unfinished stub because the two-call budget ran out.

Two departures from the protocol as first written: the prompt is loaded with one Read call instead of
being pasted, so every trial gets the file byte for byte; and native usage comes from the subagent
transcripts, as below.

## Native token counts

Claude Code records the usage the API reports for every call of a subagent. `collect.py` reads the
transcripts and keeps, per attempt, the tool calls, how much the context grew across the Read of
the prompt, the repair message and every output token (thinking included). The Read result arrives
with line numbers, and after a subagent's first tool result Claude Code adds its own instructions
(about 2.2k tokens). That addition was measured by a calibration run that read a one-line file
(2,215 tokens for Haiku, 2,192 for Sonnet), and `summarize.py` subtracts it. The same method, with
`cat`, gives Claude-native counts for the specs and the benchmark corpus in
`results/calibration.json`. Haiku 5.5 and Sonnet 5.5 count identically up to a constant 24 tokens
per call.

The transcripts themselves are not published: they hold Claude Code's own system context. The
answers and the numbers taken from them are.

## Reproduce

```sh
python eval/phase3/prompt.py PROMPTS_DIR                       # the 14 prompts
# run each trial as above; then, with the subagent transcripts:
python eval/phase3/collect.py b eval/phase3 TRANSCRIPTS/agent-*.jsonl
.venv/bin/python eval/phase3/grade.py eval/phase3/answers/b --json eval/phase3/results/grades-b.json
.venv/bin/python eval/phase3/summarize.py                      # the tables in the report
```

## Regrading

With the compiler at `cd3ac38`, `grade.py` reproduces both `results/grades-*.json` files exactly:
every verdict, failure message and token count. The failure messages stored there are the ones the
models saw. To check, build that commit in a worktree and run `grade.py` with its binary.

Later compilers change two things, checked with the compilers at `c14f564`, `1e2fefe` and `646d08b`,
which give the same changes:
- Parse errors for Python spellings end with help that names the Thorn form, so four stored messages
  gain a `help:` line (three in Run B, one in Run A).
- One verdict changes. Haiku's first v1 answer to 02-rpn in Run A swapped two list elements with
  `st[-1],st[-2]=st[-2],st[-1]`. That failed to compile then and passes now, because one of the
  design review's fixes lets tuple assignment take places (`eca23aa`).

The reports use the verdicts as graded.

## Files

- `tasks/`: the seven tasks, their tests, `ref.py` and `ref.th`.
- `specs/v1.md`: the v1 spec the trials read (v0 is taken from git at `9be90f7`).
- `answers/a/`, `answers/b/`: every answer, by run, as `MODEL-SPEC-TASK/tryN/*.th`.
- `results/`: grades and usage per run, and the calibration.

## Limits

Seven tasks and one sample per cell cannot separate small differences. Subagents run inside Claude
Code with its own system prompt, not as bare API calls. The same author wrote the language, the
tasks and the references, so the tasks may suit Thorn's builtins; they were written to need the v1
features, not to favour either spec, and they are not held out from the design. Only Claude models
were tested. The spec the trials read is `specs/v1.md`; the spec in the repository has since changed
with the review's fixes.
