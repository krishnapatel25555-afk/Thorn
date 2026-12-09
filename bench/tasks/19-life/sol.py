import sys


def step(grid):
    rows, cols = len(grid), len(grid[0])
    padded = [[0] * (cols + 2)]
    padded.extend([0, *row, 0] for row in grid)
    padded.append([0] * (cols + 2))
    result = []
    for r in range(1, rows + 1):
        above, row, below = padded[r - 1], padded[r], padded[r + 1]
        new_row = []
        for c in range(1, cols + 1):
            neighbours = (
                above[c - 1]
                + above[c]
                + above[c + 1]
                + row[c - 1]
                + row[c + 1]
                + below[c - 1]
                + below[c]
                + below[c + 1]
            )
            new_row.append(1 if neighbours == 3 or (row[c] and neighbours == 2) else 0)
        result.append(new_row)
    return result


def main():
    first, *lines = sys.stdin.read().split()
    grid = [[1 if char == "#" else 0 for char in line] for line in lines]
    for _ in range(int(first)):
        grid = step(grid)
    sys.stdout.write("".join("".join(".#"[cell] for cell in row) + "\n" for row in grid))


if __name__ == "__main__":
    main()
