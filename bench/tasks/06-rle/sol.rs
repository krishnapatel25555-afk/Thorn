use std::io::{BufWriter, Write};

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut out = BufWriter::new(std::io::stdout().lock());
    for line in input.lines() {
        let mut encoded = String::new();
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            let mut run = 1;
            while chars.next_if_eq(&c).is_some() {
                run += 1;
            }
            encoded.push(c);
            encoded.push_str(&run.to_string());
        }
        writeln!(out, "{encoded}").unwrap();
    }
}
