# Phase 1: what does a working solution cost in tokens?

22 tasks, the same frozen input/output specifications, and 7 pinned tokenizers. This measures *these implementations*, not how efficiently a model can learn or write the language.

Summed over all tasks and vocabularies, Thorn uses **40.9% fewer source tokens than the supplied Python** and **28.4% fewer than automatically minified Python**. Jelly uses 2,129 tokens per corpus on average, versus 3,250 for Thorn. Jelly's large-input completion is reported separately; short source does not imply fast execution.

## Total tokens for all tasks (lower is better)

| Source | o200k | cl100k | llama3 | qwen | deepseek | mistral | starcoder2 | Mean |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Thorn | 2,954 | 2,941 | 2,941 | 3,322 | 3,107 | 3,527 | 3,958 | 3,250.0 |
| Python minified | 4,202 | 4,162 | 4,162 | 4,519 | 4,371 | 4,820 | 5,517 | 4,536.1 |
| Python | 5,235 | 5,214 | 5,214 | 5,596 | 5,345 | 5,767 | 6,101 | 5,496.0 |
| JavaScript | 6,017 | 5,943 | 5,943 | 6,346 | 6,185 | 6,577 | 7,007 | 6,288.3 |
| Rust | 7,588 | 7,505 | 7,505 | 7,946 | 7,884 | 8,275 | 8,701 | 7,914.9 |
| C++ | 8,222 | 8,195 | 8,195 | 8,617 | 8,413 | 8,858 | 9,622 | 8,588.9 |
| Jelly | 1,841 | 2,126 | 1,993 | 1,990 | 1,891 | 2,453 | 2,611 | 2,129.3 |

## Per task: average tokens across the seven vocabularies

| Task | Thorn | Python minified | Python | JavaScript | Rust | C++ | Jelly |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 01-fizzbuzz | 42.7 | 91.4 | 115.0 | 106.9 | 147.9 | 130.9 | 16.9 |
| 02-primes | 78.6 | 108.9 | 133.9 | 138.6 | 192.0 | 145.7 | 6.4 |
| 03-reverse-words | 14.6 | 63.6 | 69.0 | 64.4 | 96.6 | 172.0 | 16.6 |
| 04-collatz | 89.6 | 114.7 | 155.7 | 161.1 | 210.7 | 185.4 | 24.1 |
| 05-palindromes | 28.9 | 85.9 | 96.4 | 89.0 | 148.4 | 180.3 | 22.6 |
| 06-rle | 58.7 | 93.0 | 98.4 | 70.1 | 153.6 | 140.9 | 7.7 |
| 07-anagrams | 36.9 | 91.1 | 94.0 | 147.1 | 195.3 | 258.1 | 19.3 |
| 08-brackets | 74.4 | 115.0 | 135.9 | 147.3 | 205.0 | 217.7 | 36.6 |
| 09-caesar | 66.7 | 84.0 | 110.9 | 132.7 | 216.9 | 193.7 | 29.6 |
| 10-base-convert | 71.4 | 125.7 | 146.4 | 206.7 | 237.4 | 188.3 | 40.0 |
| 11-spiral | 61.6 | 109.3 | 126.6 | 245.7 | 304.4 | 329.3 | 26.7 |
| 12-roman | 87.3 | 153.0 | 202.3 | 202.4 | 263.3 | 221.6 | 45.4 |
| 13-word-freq | 28.1 | 88.3 | 93.9 | 143.0 | 219.6 | 334.4 | 39.7 |
| 14-csv-report | 156.9 | 228.3 | 276.9 | 342.3 | 461.4 | 634.3 | 114.3 |
| 15-log-analyzer | 133.7 | 200.0 | 230.9 | 309.6 | 446.9 | 480.9 | 137.0 |
| 16-bank | 278.0 | 582.6 | 624.0 | 591.0 | 806.7 | 723.6 | 377.4 |
| 17-grades | 118.3 | 182.6 | 209.1 | 288.6 | 402.7 | 456.7 | 127.6 |
| 18-expr-eval | 393.9 | 428.4 | 493.6 | 423.1 | 767.0 | 911.6 | 280.0 |
| 19-life | 172.1 | 257.4 | 315.9 | 390.4 | 357.3 | 457.4 | 40.1 |
| 20-shortest-path | 207.1 | 280.0 | 320.7 | 650.6 | 456.3 | 458.4 | 118.4 |
| 21-text-wrap | 95.6 | 160.3 | 202.4 | 187.4 | 288.9 | 364.6 | 62.0 |
| 22-nbody | 955.0 | 892.7 | 1244.3 | 1250.1 | 1336.7 | 1403.1 | 540.9 |

## How to read this test

- Count the entire UTF-8 solution, including comments and whitespace; normalize line endings and exclude one optional terminal newline for every language. No BOS/EOS or chat framing. Individual files are encoded separately, not concatenated. Vocabularies get equal weight; corpus savings are ratios of totals, not averages of percentages across tasks.

- Python-minifier 2.11.3 renames local and global bindings and removes literal statements. Its generated standalone scripts passed all **66 fixtures** in making this report. It is a length-oriented mechanical control, not hand token-golfed Python or a guarantee of the best token count. Other baselines are shown as submitted, including their boilerplate.

- Tasks 01–12 are small algorithms, 13–21 are small applications, and 22 is a numeric workload with shared high-precision constants. Runtime libraries, model instructions/spec, retries, prompts, learning time and correct-generation rates are not counted. Some builtins were introduced while implementing these tasks; future comparisons should use held-out problems.

- A byte-efficient golfing alphabet is not necessarily token efficient. The JSON retains UTF-8 byte length and exact counts for each tokenizer; UTF-8 bytes are not Jelly code-page bytes. Each listed source has a token row even if a particular large test timed out. Do not interpret the table as an all-cases pass.

- [Raw counts, source hashes, pins and minifier options](tokens.json) · [Syntax probes](../../docs/research/syntax-probe.md) · [Task sources](../tasks).

Reproduce with the bench requirements installed: `python bench/tokens/report.py --check`. Use `python bench/tokens/report.py` to regenerate both files. Tokenizer downloads require network on first use; cached Hugging Face tokenizers work with `HF_HUB_OFFLINE=1`.
