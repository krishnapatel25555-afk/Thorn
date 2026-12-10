# The expected output of the inplace pair, computed in Python.
def add(xs, v):
    xs.append(v)
    return xs


xs = []
for i in range(20000):
    xs = add(xs, i)
print(len(xs), xs[-1])
