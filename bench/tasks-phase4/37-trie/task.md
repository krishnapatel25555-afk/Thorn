# 37 Prefix counts

The first line holds counts n and q. Each of the next n lines is a word of lowercase letters, and
each of the q lines after them a prefix of lowercase letters, with 1 ≤ |prefix|. A prefix's count
is the number of the n words that start with it, a word counting once for each line it is on.
Print `total T`, the sum of the counts of all q prefixes, `max M`, the largest count, and
`none Z`, how many prefixes no word starts with.

### Example input
```
5 4
apple
app
apply
banana
app
app
b
ban
c
```
### Example output
```
total 6
max 4
none 1
```
