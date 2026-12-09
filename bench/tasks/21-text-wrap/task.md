# 21 Text wrap

The first line is the width `W` (10 ≤ W ≤ 200). The remaining lines form paragraphs separated by one or
more blank lines (a line holding only whitespace is blank). Words are maximal runs of non-whitespace.

Wrap each paragraph greedily: put as many words on a line as fit, separated by single spaces, so the line
is at most `W` characters; a word longer than `W` gets a line of its own. Print the paragraphs separated
by one empty line, with no trailing spaces and no empty line at the start or end.

### Example input
```
10
The quick brown fox jumps over the lazy dog


Supercalifragilistic is long
```
### Example output
```
The quick
brown fox
jumps over
the lazy
dog

Supercalifragilistic
is long
```
