use std::collections::HashMap;
use std::fmt::Write;

fn main() {
    let input = std::io::read_to_string(std::io::stdin())
        .unwrap()
        .to_ascii_lowercase();
    let mut counts: HashMap<&str, u32> = HashMap::new();
    for word in input
        .split(|c: char| !c.is_ascii_lowercase())
        .filter(|word| !word.is_empty())
    {
        *counts.entry(word).or_default() += 1;
    }
    let mut ranked: Vec<(&str, u32)> = counts.into_iter().collect();
    ranked.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let mut out = String::new();
    for (word, count) in ranked.into_iter().take(10) {
        writeln!(out, "{word} {count}").unwrap();
    }
    print!("{out}");
}
