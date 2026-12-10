# Phase 2: held-out Sol benchmark

**50/50 final programs correct**, from 50 metered turns and **688,264 native input + output tokens**. Each cell was one task in one language. Exactly 10 previously sealed tasks across 9 families, one deployment, one sample each. This report covers the scoped Sol-only evaluation. It does not cover long tool-using projects, other models, or the broader multi-model plan.

Correctness required the visible and all twelve hidden cases. Only visible failure could trigger one same-session repair. All selections were frozen before private final grading; model never received hidden diagnostics. Failures remain in the native numerator, undefined at zero correct.

| Language | First / final correct (of 10) | Repairs | Native input | Native output | Gross / correct | Final source[1] |
|---|---:|---:|---:|---:|---:|---:|
| Thorn | 10 / 10 | 0 | 145,781 | 15,691 | 16,147 | 3,592 |
| Rust | 10 / 10 | 0 | 118,583 | 15,151 | 13,373 | 5,659 |
| Python | 10 / 10 | 0 | 117,717 | 9,725 | 12,744 | 3,905 |
| JavaScript | 10 / 10 | 0 | 118,135 | 16,941 | 13,508 | 4,936 |
| C++ | 10 / 10 | 0 | 118,385 | 12,155 | 13,054 | 5,181 |

[1]Sum of final extracted source tokens, o200k_base, not native reasoning or total work. Native input includes instructions, the product wrapper and full conversation history; reasoning is already in output and cached tokens are already in input. The full frozen 8,979-byte guide is supplied once to Thorn; baseline languages rely on training. No direct API price estimate inferred from a subscription receipt.

**Main comparison:** Thorn used 36.5% fewer final source tokens than Rust (3,592 vs. 5,659), but 20.7% more gross native tokens per correct program. Input accounts for 27,198 of the 27,738-token gross difference. On each of the eight tasks with no starter code, Thorn's input was exactly 2,801 tokens longer than Rust's; the Thorn guide was supplied only to Thorn. This compares the observed prompt setups, not a counterfactual run without the guide.

## Paired comparisons

| Thorn vs | Relative gross tokens per correct | Family bootstrap 95% ratio | Harmful families / 9 | One-sided 95% upper |
|---|---:|---:|---:|---:|
| Rust (primary) | +20.7% | 1.16 to 1.26x (20,000/20,000 defined) | 0/9 | 28.3% |
| Python | +26.7% | 1.21 to 1.37x (20,000/20,000 defined) | 0/9 | 28.3% |
| JavaScript | +19.5% | 1.13 to 1.29x (20,000/20,000 defined) | 0/9 | 28.3% |
| C++ | +23.7% | 1.19 to 1.33x (20,000/20,000 defined) | 0/9 | 28.3% |

Family resampling keeps both tasks from the one repeated family together. Intervals from nine families are exploratory. Zero harmful sampled families still admits a 28.3% upper bound: do not infer 5-point noninferiority or general superiority.

## Category breakdown (final correct / tested)

| Category | Thorn | Rust | Python | JavaScript | C++ |
|---|---:|---:|---:|---:|---:|
| algorithm | 2/2 | 2/2 | 2/2 | 2/2 | 2/2 |
| application | 2/2 | 2/2 | 2/2 | 2/2 | 2/2 |
| maintenance | 2/2 | 2/2 | 2/2 | 2/2 | 2/2 |
| numeric | 2/2 | 2/2 | 2/2 | 2/2 | 2/2 |
| text | 2/2 | 2/2 | 2/2 | 2/2 | 2/2 |

No model needed a repair on a visible case in this run; the repair opportunity was matched but repair success was not measured.

Native token totals are not an invoice or a latency estimate. No paid inference was used.

The [anonymized CSV](agent-eval-sol-cells.csv) has one row per attempt (final outcome repeats for a repaired cell; group by task and language before counting programs). It supplies all turn counts, cache/reasoning subsets, selected correctness and timing with no task prompts, sources, expected outputs or account identifiers. The [machine-readable summary](agent-eval-sol-summary.json) gives per-category native input and output, failure-aware ratios, uncertainty and commitments. Short task creation/repair only; no project filesystem, tool calls or long-running build/debug history.

## Reproducibility and limitations

See the [evaluation protocol](../../eval/README.md) for the broader design. The scoped run used 10 held-out tasks and one sample per task and language. The public data can reproduce the reported aggregate counts; it cannot replay the hidden grader without the private corpus. Before merge, a separate evidence pass reconciled all 50 original receipts with the CSV and verified that all five languages used the same fixtures per task. The 650 recorded candidate outputs matched the reference outputs. This was not an external rerun or replication. See [issue #12](https://github.com/skylarryan212-maker/Thorn/issues/12) for the planned long-session study.

Signed Codex CLI 0.166.0-alpha.5.1; requested GPT-6.2 Sol (gpt-6.2-sol), maximum effort/default tier, no paid fallback or tools. Each response was bound to a native receipt and independently reconciled against turn and cumulative counts. The provider does not expose immutable model weights or per-call maximum output on this route. Native caching is reported, not assumed to be zero. Frozen compiler 5e314468b35cb3e51d96510554c45de4dddf127f; evaluator 7007250895df4f4399b0a09020a7281464ab4739. All candidate executions took place in offline, bounded per-input containers in a hardware-isolated KVM. Both approach-independent reference programs per task (same original author, not an independent organization) passed the relevant visible and hidden controls with headroom.

No language fixes, new built-ins or alternate candidates were selected after unsealing. Do not reuse these specific cases as untouched confirmation for subsequent language changes. Code review and real long-project efficiency are separate from this scoped result. No private corpus, implementation or response was published.

Registration: 992a952e63b50715292c776489cea13cc3bba472c753f30af2de854d3fc4174d. Selection seal: 7ade9c0c77d9b5846b282ff78c7497b2639a6a4cf9da8e44354bce5932ee729f. Final evidence: 836e1a055a27fe6dbaf9f94a92807e68ea2ba5a0821cc3537e70959bbd54a7e0.
