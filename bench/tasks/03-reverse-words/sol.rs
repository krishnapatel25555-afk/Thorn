use std::io::{BufWriter, Write};

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut out = BufWriter::new(std::io::stdout().lock());
    for line in input.lines() {
        let words: Vec<&str> = line.split_whitespace().rev().collect();
        writeln!(out, "{}", words.join(" ")).unwrap();
    }
}
