# 17 Grade report

Every input line is `name,subject,score` with an integer score from 0 to 100. A student may have several
scores, including several in the same subject. Print:

1. For each student, `name average` (mean of all their scores, exactly two decimals), ordered by average
   descending, then name ascending.
2. A line `---`.
3. For each subject in alphabetical order, `subject name score`: the highest single score in that subject
   and the student who got it (alphabetically smallest name on ties).

Test data never produces an average exactly halfway between two two-decimal values.

### Example input
```
ann,math,90
bob,math,72
ann,art,75
cid,art,88
bob,art,88
cid,math,64
```
### Example output
```
ann 82.50
bob 80.00
cid 76.00
---
art bob 88
math ann 90
```
