import sys


def main():
    n = int(sys.stdin.read())
    lengths = [0] * n
    lengths[1] = 1
    best_start, best_length = 1, 1
    for start in range(2, n):
        steps = 0
        value = start
        while value >= start:
            value = value // 2 if value % 2 == 0 else 3 * value + 1
            steps += 1
        length = steps + lengths[value]
        lengths[start] = length
        if length > best_length:
            best_start, best_length = start, length
    print(best_start, best_length)


if __name__ == "__main__":
    main()
