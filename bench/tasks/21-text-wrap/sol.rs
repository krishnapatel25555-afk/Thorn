fn wrap(words: &[&str], width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in words {
        match lines.last_mut() {
            Some(line) if line.len() + 1 + word.len() <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut input_lines = input.lines();
    let width: usize = input_lines.next().unwrap().trim().parse().unwrap();

    let mut paragraphs: Vec<Vec<&str>> = vec![Vec::new()];
    for line in input_lines {
        if line.trim().is_empty() {
            if !paragraphs.last().unwrap().is_empty() {
                paragraphs.push(Vec::new());
            }
        } else {
            paragraphs
                .last_mut()
                .unwrap()
                .extend(line.split_whitespace());
        }
    }
    paragraphs.retain(|words| !words.is_empty());

    let wrapped: Vec<String> = paragraphs
        .iter()
        .map(|words| wrap(words, width).join("\n"))
        .collect();
    println!("{}", wrapped.join("\n\n"));
}
