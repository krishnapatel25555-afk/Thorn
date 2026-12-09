use std::collections::HashMap;

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut groups: HashMap<Vec<u8>, Vec<&str>> = HashMap::new();
    for word in input.split_whitespace() {
        let mut key = word.as_bytes().to_vec();
        key.sort_unstable();
        groups.entry(key).or_default().push(word);
    }
    let mut lines: Vec<Vec<&str>> = groups
        .into_values()
        .filter(|words| words.len() >= 2)
        .map(|mut words| {
            words.sort_unstable();
            words
        })
        .collect();
    lines.sort_unstable();
    let mut out = String::new();
    for words in lines {
        out.push_str(&words.join(" "));
        out.push('\n');
    }
    print!("{out}");
}
