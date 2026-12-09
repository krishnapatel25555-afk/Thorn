# 15 Log analyzer

Every input line is `YYYY-MM-DDTHH:MM:SS LEVEL message`, where `LEVEL` is one of `ERROR WARN INFO DEBUG`
and `message` is the rest of the line after the single space following the level (never empty).
There is at least one line. Print:

1. Four lines `ERROR n`, `WARN n`, `INFO n`, `DEBUG n` in that order (zero counts included).
2. `busiest HH n`: the hour of day (two digits) with the most entries across all dates; earliest hour on ties.
3. Up to three lines `n message`: the most frequent ERROR messages by count descending, then message ascending.

### Example input
```
2024-03-05T14:23:11 ERROR disk full
2024-03-05T14:25:00 INFO started
2024-03-05T15:01:02 ERROR disk full
2024-03-06T14:00:00 WARN slow response
2024-03-06T09:30:00 ERROR timeout
```
### Example output
```
ERROR 3
WARN 1
INFO 1
DEBUG 0
busiest 14 3
2 disk full
1 timeout
```
