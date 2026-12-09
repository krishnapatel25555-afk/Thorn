# Phase 1: decisions and review

The question for v0 was narrow: can a model express ordinary, runnable tasks in fewer tokens without requiring a bytecode interpreter? Three objectives remain distinct: source length, successful generation by a model, and speed of the resulting program. This phase measures the first and third; it does not establish the second.

## 1. Favor token sequences portable across vocabularies, not the fewest glyphs

We counted candidate snippets with seven pinned tokenizers before choosing syntax. In the tested conditional, `c?a:b` averaged 5.71 tokens versus 7.14 for the Python form. Symbolic boolean operators averaged 9.57 versus 10.14 for words in the tested expression. The small differences matter less than whether the parser and author have to remember an exception. The colon and commas stayed: an indentation-only block without a colon saved less than half a token in one probe.

Use `range(n)`, brace lambdas (`{_*2}`, `{a,b->a+b}`), method chains that can omit empty parentheses and an ASCII vocabulary. These are measured tradeoffs, not a promise that every glyph or punctuation mark is always more expensive. See the [original snippet tables](../research/syntax-probe.md) for alternatives and differences between vocabularies. The [full corpus](../../bench/report/tokens.md) is the stronger test; character or UTF-8 byte counts are not tokens.

## 2. Pay for types only when they disambiguate

Infer types and specialize named functions for the concrete types used. Type annotations remain available for interface documentation and ambiguous values. For example `xs:[int]=[]` makes the element type explicit. Adding field types in the probe raised the mean from 17.57 to 21.57 tokens, not a universal threefold penalty. An inference error should explain what annotation solves it rather than encouraging authors to golf around the error.

## 3. Compile to C; keep value semantics independent of representation

The Rust front end builds an AST, checks it, and produces typed IR. C emission specializes operations on concrete types. Reference counting and copy-on-write implement value semantics: writing an element of an assigned copy must not mutate the original. The C backend buys broad compiler availability without building an optimizer or VM in v0. It costs us a C toolchain, an extra compile step and the obligation to audit generated C. Debug allocation checks cover only the paths executed by tests; they are not a formal safety proof. Future changes should include semantic regression cases, not scores alone.

## 4. Separate short code from short or successful execution

Count all seven source variants, including idiomatic and automatically minified Python and Jelly. Measure whole input/output programs, not naked loops with the host runtime excluded. Use identical frozen input and expected output, randomized execution order and repeated runs. Don't reclassify timeouts as passes or compare a busy Windows run against an idle Linux run. For the grade-report task, equal two-decimal *printed* averages were not equal sort keys; the previously skipped large fixture exposed that difference. The harness now sends large Jelly fixtures without depending on OS command-line limits.

## What to keep, what to challenge next

- **Keep the compact core, not a blanket “shortest language” claim.** Thorn beats the supplied Python on all 22 tasks by mean tokenizer count, and the minified control on 21/22. The exception is N-body: high-precision constants and repeated field accesses dominate (roughly 955 Thorn vs 893 minified-Python tokens). Jelly is smaller overall. These source files are specific authored solutions, not optimal representations of each language.
- **Expose the vocabulary cost.** `freq`, `heappush` and `transpose` offer real convenience; some operations were added while solving the measured tasks. Count specification/setup tokens and retries separately in agent trials; a 40% source reduction does not imply 40% lower inference cost.
- **Validate the next decision on held-out work.** Freeze the grammar and builtin set before selecting new programs; give each language equal tool and retry budgets, record pass@1 and total tokens-to-correct, and stratify results by algorithms, text processing and numeric workloads. Profile a measured slow case before adding syntax or a special-purpose builtin.
