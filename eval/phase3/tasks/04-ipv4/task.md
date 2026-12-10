# IPv4 networks

Each line of standard input is an IPv4 address with a prefix length, `A.B.C.D/P`. Print the network
address, the broadcast address and the number of addresses in the network, separated by spaces. For
`192.168.1.77/24` print `192.168.1.0 192.168.1.255 256`.

The network address keeps the first P bits of the 32-bit address and sets the others to 0; the
broadcast address sets them to 1. The network has 2^(32-P) addresses.

Print `error: MESSAGE` for an invalid line, with the first MESSAGE that applies:

1. `missing prefix`: the line has no `/`.
2. `bad address 'TEXT'`: TEXT, the part before the first `/`, is not four numbers from 0 to 255
   written in decimal digits and separated by dots.
3. `bad prefix 'TEXT'`: TEXT, the part after the first `/`, is not a number from 0 to 32 written in
   decimal digits.

Example input:

```
192.168.1.77/24
10.0.0.1/8
172.16.5.4/20
8.8.8.8/32
1.2.3.4
300.1.1.1/8
1.2.3.4/33
```

Output:

```
192.168.1.0 192.168.1.255 256
10.0.0.0 10.255.255.255 16777216
172.16.0.0 172.16.15.255 4096
8.8.8.8 8.8.8.8 1
error: missing prefix
error: bad address '300.1.1.1'
error: bad prefix '33'
```
