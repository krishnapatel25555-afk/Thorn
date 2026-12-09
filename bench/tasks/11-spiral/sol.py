import sys


def spiral(grid):
    result = []
    while grid:
        result.extend(grid.pop(0))
        grid = [list(row) for row in zip(*grid)][::-1]
    return result


def main():
    tokens = sys.stdin.read().split()
    rows, cols = int(tokens[0]), int(tokens[1])
    values = tokens[2:]
    grid = [values[r * cols : (r + 1) * cols] for r in range(rows)]
    print(" ".join(spiral(grid)))


if __name__ == "__main__":
    main()
