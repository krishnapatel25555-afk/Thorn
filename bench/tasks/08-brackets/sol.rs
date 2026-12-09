use std::io::{BufWriter, Write};

fn is_balanced(line: &str) -> bool {
    let mut stack = Vec::new();
    for c in line.chars() {
        match c {
            '(' => stack.push(')'),
            '[' => stack.push(']'),
            '{' => stack.push('}'),
            ')' | ']' | '}' => {
                if stack.pop() != Some(c) {
                    return false;
                }
            }
            _ => {}
        }
    }
    stack.is_empty()
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut out = BufWriter::new(std::io::stdout().lock());
    for line in input.lines() {
        let verdict = if is_balanced(line) {
            "balanced"
        } else {
            "unbalanced"
        };
        writeln!(out, "{verdict}").unwrap();
    }
}
