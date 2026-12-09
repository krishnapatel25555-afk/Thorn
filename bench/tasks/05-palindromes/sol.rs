use std::io::{BufWriter, Write};

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut out = BufWriter::new(std::io::stdout().lock());
    for line in input.lines() {
        let chars: Vec<u8> = line
            .bytes()
            .filter(u8::is_ascii_alphanumeric)
            .map(|b| b.to_ascii_lowercase())
            .collect();
        let is_palindrome = chars.iter().eq(chars.iter().rev());
        writeln!(out, "{}", if is_palindrome { "yes" } else { "no" }).unwrap();
    }
}
