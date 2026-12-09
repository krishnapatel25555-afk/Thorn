fn step(grid: &[Vec<bool>]) -> Vec<Vec<bool>> {
    let rows = grid.len();
    let cols = grid[0].len();
    (0..rows)
        .map(|r| {
            (0..cols)
                .map(|c| {
                    let mut neighbours = 0;
                    for nr in r.saturating_sub(1)..=(r + 1).min(rows - 1) {
                        for nc in c.saturating_sub(1)..=(c + 1).min(cols - 1) {
                            if (nr, nc) != (r, c) && grid[nr][nc] {
                                neighbours += 1;
                            }
                        }
                    }
                    matches!((grid[r][c], neighbours), (true, 2) | (_, 3))
                })
                .collect()
        })
        .collect()
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut lines = input.lines();
    let generations: usize = lines.next().unwrap().trim().parse().unwrap();
    let mut grid: Vec<Vec<bool>> = lines
        .filter(|line| !line.is_empty())
        .map(|line| line.bytes().map(|b| b == b'#').collect())
        .collect();
    for _ in 0..generations {
        grid = step(&grid);
    }
    let mut out = String::new();
    for row in &grid {
        out.extend(row.iter().map(|&alive| if alive { '#' } else { '.' }));
        out.push('\n');
    }
    print!("{out}");
}
