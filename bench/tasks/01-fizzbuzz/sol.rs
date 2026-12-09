use std::fmt::Write;

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let n: u32 = input.trim().parse().unwrap();
    let mut out = String::new();
    for i in 1..=n {
        match (i % 3, i % 5) {
            (0, 0) => out.push_str("FizzBuzz\n"),
            (0, _) => out.push_str("Fizz\n"),
            (_, 0) => out.push_str("Buzz\n"),
            _ => writeln!(out, "{i}").unwrap(),
        }
    }
    print!("{out}");
}
