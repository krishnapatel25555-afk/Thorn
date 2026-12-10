# Event handlers

Read a script from standard input, one command per line, with fields separated by single spaces:

- `on EVENT KIND` or `on EVENT KIND ARG`: register a handler for EVENT. An event's handlers run in the
  order they were registered. KIND is one of:
  - `print`: print `EVENT: PAYLOAD`;
  - `upper`: print PAYLOAD in upper case;
  - `len`: print the number of characters in PAYLOAD;
  - `prefix ARG`: print ARG immediately followed by PAYLOAD;
  - `repeat ARG`: print PAYLOAD repeated ARG times (ARG is a whole number, at least 1).
- `emit EVENT PAYLOAD`: run every handler of EVENT on PAYLOAD, a single field. If EVENT has no
  handlers, print `no handlers for EVENT`.
- `off EVENT`: remove all handlers of EVENT.
- `count`: print the number of handlers registered over all events.

Every line of the input is a valid command.

Example input:

```
on click print
on click upper
on key prefix >>
emit click hello
emit key abc
on key repeat 3
emit key ab
count
off click
emit click x
count
```

Output:

```
click: hello
HELLO
>>abc
>>ab
ababab
4
no handlers for click
2
```
