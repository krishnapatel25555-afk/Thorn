# Checksums

For each line of standard input, print three checksums of the line's characters (without the line
ending): FNV-1a 32-bit, Adler-32 and CRC-32, each as 8 lowercase hexadecimal digits, separated by
spaces. The input is ASCII, so each character is one byte, its character code. The input ends with a
line ending, which does not start another line; other lines may be empty.

- FNV-1a: h = 2166136261; for each byte, h = (h XOR byte) × 16777619 modulo 2^32.
- Adler-32: a = 1 and b = 0; for each byte, a = (a + byte) mod 65521 and then b = (b + a) mod 65521.
  The checksum is b × 65536 + a.
- CRC-32, as in zlib: c = 0xFFFFFFFF; for each byte, c = c XOR byte, then 8 times: if c is odd,
  c = (c >> 1) XOR 0xEDB88320, else c = c >> 1. The checksum is c XOR 0xFFFFFFFF.

Example input:

```
hello

The quick brown fox jumps over the lazy dog
```

Output:

```
4f9f2cab 062c0215 3610a686
811c9dc5 00000001 00000000
048fff90 5bdc0fda 414fa339
```
