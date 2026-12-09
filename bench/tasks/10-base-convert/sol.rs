use std::io::{BufWriter, Write};

fn to_base(mut value: u64, base: u64) -> String {
    if value == 0 {
        return "0".to_string();
    }
    let mut digits = Vec::new();
    while value > 0 {
        digits.push(char::from_digit((value % base) as u32, base as u32).unwrap());
        value /= base;
    }
    digits.iter().rev().collect()
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut out = BufWriter::new(std::io::stdout().lock());
    for line in input.lines() {
        let mut parts = line.split_whitespace();
        let (Some(value), Some(from), Some(to)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let value = u64::from_str_radix(value, from.parse().unwrap()).unwrap();
        writeln!(out, "{}", to_base(value, to.parse().unwrap())).unwrap();
    }
}
