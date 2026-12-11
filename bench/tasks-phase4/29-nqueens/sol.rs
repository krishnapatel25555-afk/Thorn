use std::fmt::Write;

fn solve(full: u32, cols: u32, d1: u32, d2: u32) -> u64 {
    if cols == full {
        return 1;
    }
    let mut free = full & !(cols | d1 | d2);
    let mut count = 0;
    while free != 0 {
        let bit = free & free.wrapping_neg();
        free ^= bit;
        count += solve(full, cols | bit, ((d1 | bit) << 1) & full, (d2 | bit) >> 1);
    }
    count
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut it = input.split_ascii_whitespace().map(|t| t.parse::<u32>().unwrap());
    let k = it.next().unwrap();
    let mut out = String::new();
    let mut total = 0u64;
    for _ in 0..k {
        let n = it.next().unwrap();
        let c = solve((1u32 << n) - 1, 0, 0, 0);
        total += c;
        writeln!(out, "{c}").unwrap();
    }
    writeln!(out, "total {total}").unwrap();
    print!("{out}");
}
