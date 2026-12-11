# 25 Edit distance

The first line holds a count n, and each of the next n lines two words separated by one space. A
word is written `-` when it is empty. For each pair print the Levenshtein distance between the
words: the fewest single-character insertions, deletions and substitutions that turn the first word
into the second. Then print `total T`, the sum of the distances. Words are lowercase ASCII.

### Example input
```
4
kitten sitting
flaw lawn
- abc
gattaca gattaca
```
### Example output
```
3
2
3
0
total 8
```
