# 24 JSON statistics

Read one JSON document (RFC 8259) and report statistics about it. Numbers in the input are integers
(an optional `-` and digits); strings may hold escapes (`\"` `\\` `\/` `\b` `\f` `\n` `\r` `\t` and
`\uXXXX` for a character outside the surrogate range) and raw UTF-8. Whitespace is space, tab, `\r`
and `\n`. The document is valid.

Print, one per line:

- `objects N`, `arrays N`, `strings N`, `numbers N`, `true N`, `false N`, `null N`: how many values
  of each kind the document holds, at any depth (object keys are not strings here).
- `sum N`: the sum of all numbers.
- `depth N`: the deepest nesting. A number, string, `true`, `false` or `null` has depth 0, and an
  array or object has 1 more than its deepest element (an empty one has depth 1).
- `keys N`: how many distinct keys the objects use, after decoding escapes; then the five most
  frequent keys (fewer if there are fewer), one per line as `key count`, by count descending and
  then by key ascending (by code point).
- `longest L I`: the longest decoded string value, by number of characters (code points): its
  length L and its position I among all string values in document order, counting from 1. The
  first one wins a tie. If there are no string values, print `longest 0 0`.

### Example input
```
{"name": "café", "tags": ["a", "b\n"], "n": [1, -2, {"name": null, "x": true}],
 "deep": [[[]]], "ok": false}
```
### Example output
```
objects 2
arrays 5
strings 3
numbers 2
true 1
false 1
null 1
sum -1
depth 4
keys 6
name 2
deep 1
n 1
ok 1
tags 1
longest 4 1
```
