fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut tokens = input.split_whitespace();
    let rows: usize = tokens.next().unwrap().parse().unwrap();
    let cols: usize = tokens.next().unwrap().parse().unwrap();
    let cells: Vec<&str> = tokens.collect();
    let at = |r: usize, c: usize| cells[r * cols + c];

    let mut result: Vec<&str> = Vec::with_capacity(rows * cols);
    let (mut top, mut bottom) = (0, rows);
    let (mut left, mut right) = (0, cols);
    while top < bottom && left < right {
        result.extend((left..right).map(|c| at(top, c)));
        result.extend((top + 1..bottom).map(|r| at(r, right - 1)));
        if bottom - top > 1 {
            result.extend((left..right - 1).rev().map(|c| at(bottom - 1, c)));
        }
        if right - left > 1 {
            result.extend((top + 1..bottom - 1).rev().map(|r| at(r, left)));
        }
        top += 1;
        bottom -= 1;
        left += 1;
        right -= 1;
    }
    println!("{}", result.join(" "));
}
