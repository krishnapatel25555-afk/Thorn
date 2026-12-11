import math
import sys


def main():
    sys.set_int_max_str_digits(0)
    data = sys.stdin.read().split("\n")
    out = []
    for line in data[1:int(data[0]) + 1]:
        p = line.split()
        if p[0] == "fact":
            v = math.factorial(int(p[1]))
        elif p[0] == "fib":
            a, b = 0, 1
            for _ in range(int(p[1])):
                a, b = b, a + b
            v = a
        else:
            v = int(p[1]) ** int(p[2])
        s = str(v)
        out.append(f"digits {len(s)} sum {sum(map(int, s))}")
    print("\n".join(out))


main()
