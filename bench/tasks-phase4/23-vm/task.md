# 23 Stack machine

Read a program for a small stack machine and run it. One instruction per line; blank lines and
lines starting with `#` are ignored. A line `name:` defines a label naming the next instruction.
An instruction is a lowercase mnemonic, then one space and an operand if it takes one.

The machine has a stack of integers, 16 registers `r0` to `r15` that start at 0, and a call stack.

| instruction | effect |
|---|---|
| `push N` | push the integer N |
| `pop` | drop the top value |
| `dup` | push a copy of the top value |
| `swap` | exchange the top two values |
| `over` | push a copy of the second value |
| `add` `sub` `mul` `div` `mod` | pop b, pop a, push a+b, a-b, a*b, a div b, a mod b |
| `lt` `gt` `eq` | pop b, pop a, push 1 if a<b, a>b, a=b, else 0 |
| `load rK` / `store rK` | push register K / pop into register K |
| `jmp L` | continue at label L |
| `jz L` / `jnz L` | pop a value; continue at L if it is zero / not zero |
| `call L` | push the address of the next instruction on the call stack, continue at L |
| `ret` | pop an address from the call stack and continue there |
| `print` | pop a value and print it on its own line |
| `halt` | stop |

`div` and `mod` round the quotient toward negative infinity, so the remainder has the divisor's
sign (`-7 div 2` is -4, `-7 mod 2` is 1, `7 div -2` is -4). Divisors are never zero, every value
fits in 63 bits, and the program is well formed. Execution starts at the first instruction and stops
at `halt` or after the last instruction. Then print `steps N`, the number of instructions executed,
`halt` included.

### Example input
```
# 5! and a countdown
push 5
store r1
push 1
loop:
load r1
mul
load r1
push 1
sub
dup
store r1
jnz loop
print
push -7
push 2
div
print
halt
```
### Example output
```
120
-4
steps 49
```
