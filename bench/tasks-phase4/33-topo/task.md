# 33 Install order

Each line names a package and the packages it needs: `name: dep1 dep2 ...`, where the list may be
empty and names are lowercase ASCII letters. A package named only as a dependency needs nothing.
Install the packages one at a time, each only after everything it needs, always choosing the
alphabetically smallest package that can be installed next. Print `installed N`; then the
packages at positions 1, 1+s, 1+2s, ... of the install order, one per line, where s = max(1, N // 20);
and last, if some packages can never be installed (they need a cycle or are in one), `stuck K` with
how many.

### Example input
```
app: lib util
lib: core
util: core log
log:
web: app lib
x: y
y: x
```
### Example output
```
installed 6
core
lib
log
util
app
web
stuck 2
```
