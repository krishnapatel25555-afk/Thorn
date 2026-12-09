use std::io::{BufWriter, Write};

fn shift(c: char, k: u8) -> char {
    let base = if c.is_ascii_lowercase() {
        b'a'
    } else if c.is_ascii_uppercase() {
        b'A'
    } else {
        return c;
    };
    ((c as u8 - base + k) % 26 + base) as char
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut lines = input.lines();
    let k: i32 = lines.next().unwrap().trim().parse().unwrap();
    let k = k.rem_euclid(26) as u8;
    let mut out = BufWriter::new(std::io::stdout().lock());
    for line in lines {
        let shifted: String = line.chars().map(|c| shift(c, k)).collect();
        writeln!(out, "{shifted}").unwrap();
    }
}
