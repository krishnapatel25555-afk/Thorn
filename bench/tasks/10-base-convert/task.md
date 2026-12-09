# 10 Base conversion

Every input line is `value from to`: a non-negative integer `value` written in base `from`, and a target
base `to` (both 2–36). Digits are `0`–`9` then `a`–`z` (lowercase). Values are below 2^63 and have no
leading zeros (zero is `0`). Print the value written in base `to`, using lowercase digits.

### Example input
```
255 10 16
ff 16 2
0 10 2
z 36 10
```
### Example output
```
ff
11111111
0
35
```
