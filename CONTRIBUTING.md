# Contributing to Thorn

Small fixes, tests, documentation, and reproducible bug reports are welcome. You do not need permission to open a draft PR for feedback.

1. Search existing issues and PRs. For a small bug or docs fix, open a focused PR directly. For new syntax, semantics, builtins, dependencies, or major architecture changes, get maintainer agreement in an issue or design discussion before investing in the implementation.
2. Fork the repo, branch from current `main`, and open a PR to `main`. Keep unrelated changes in separate PRs.
3. Fill out the PR template honestly. Start with what set the work in motion: the goal you, or the person directing an AI agent, set out to achieve. Give the aim, not the exact prompt or a transcript, so reviewers can judge the PR against it. Keep docs-only PRs short. If you cannot run a check, say why and link the CI result once available. Update the evidence if the diff changes.

See [the project roadmap](AGENTS.md) and [language spec](spec/thorn.md) before changing language behavior.

## Coordinating work

The roadmap says what needs doing; [issues](https://github.com/skylarryan212-maker/Thorn/issues) say who is doing it. Before starting a substantial change, check the issue and open PRs, then comment with the part you want to own and how you plan to verify it. A maintainer confirms one lead per issue and assigns them when GitHub allows it; otherwise the confirmation comment records ownership. Small docs and typo fixes can go straight to a PR.

Maintainers use one status label at a time:

- **ready**: scoped and available to claim. The issue says what is in scope, what it depends on, and what counts as done.
- **in progress**: someone has confirmed ownership. Link a draft PR early so related work stays visible.
- **blocked**: record the dependency or decision needed and link it when possible.

If an issue is claimed, offer to review or take a separate subtask with a clear boundary. Split large work into linked issues, each with its own lead. If you pause or step away, leave a short handoff with the draft PR, checks run, and remaining work, then ask a maintainer to release the claim.

Work may span several phases at once when dependencies allow it. Keep experimental changes on separate branches and do not move a frozen benchmark revision or expose reserved tasks to implementers. For overlapping PRs, a maintainer records the intended order on the issues. Merge prerequisites first, then update dependent branches against current main and rerun the required checks.

## Tests and evidence

For code changes, run from the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

See [setup and benchmark commands](README.md#reproduce-the-research). GitHub runs the compiler suite on Linux, Windows, and macOS. You do not need all three machines locally.

| Change | Evidence to include |
| --- | --- |
| Docs or CI | Preview or relevant workflow and links; mark unrelated checks N/A. |
| Compiler/runtime fix | A minimal Thorn regression that demonstrably fails on the old code and passes on the fix; cover nearby behavior. Use the real CLI when user-visible behavior changes. |
| Language behavior | Written agreement first when changing design; update the spec and add both success and failure cases where applicable. Describe compatibility impact. |
| Allocation, ownership, or generated C | Include targeted golden and debug-allocator checks, plus applicable sanitizer results or an explicit explanation of the gap. |
| Performance or token efficiency | Report baseline and candidate commits, workload and toolchain, correctness parity, results and reproduction commands. Separate source tokens from total tokens spent to solve a task, and narrow claims to what was measured. |
| Benchmark tooling | Run `python bench/test_harness.py` and `python bench/tokens/report.py --check` when touching `bench/`. Keep large generated fixtures and private evaluation data out of Git. |

## AI-assisted contributions

For substantial AI involvement, name the tool and model as displayed (or `unknown`), and say whether it wrote code, wrote tests, or reviewed the diff. Routine completion, formatting, and spelling fixes do not need disclosure. Do not paste private prompts, transcripts, credentials, or reasoning logs. The goal the person directing the agent set out to achieve still goes at the top of the PR (above): that is the aim, not the prompt.

The human submitter owns the change: read the full diff, understand the behavior and test expectations, and be able to explain both. A second AI review can help catch problems, but it is not an approval and is not required. Do not use a confidence score in place of evidence.

## How we merge

- `main` changes go through squash-merged PRs. The required CI jobs must pass on the revision being merged; resolve review conversations first.
- A maintainer reviews outside contributions. For CI, build and install scripts, dependencies, and release changes, the maintainer checks permissions, provenance, and what runs on contributor code. Do not run untrusted PR code with secrets, write access, or a privileged workflow.
- Maintainers may ask for missing evidence, suggest a narrower change, or close duplicate or unsolicited major changes with a reason. Passing CI is not a substitute for evidence supporting the PR's main claim.
- Report suspected vulnerabilities [privately](SECURITY.md), not in a public PR or issue.
