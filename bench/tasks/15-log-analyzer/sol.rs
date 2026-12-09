use std::cmp::Reverse;
use std::collections::HashMap;
use std::fmt::Write;

const LEVELS: [&str; 4] = ["ERROR", "WARN", "INFO", "DEBUG"];

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut level_counts = [0u32; 4];
    let mut hour_counts = [0u32; 24];
    let mut errors: HashMap<&str, u32> = HashMap::new();
    for line in input.lines().filter(|line| !line.is_empty()) {
        let mut parts = line.splitn(3, ' ');
        let timestamp = parts.next().unwrap();
        let level = parts.next().unwrap();
        let message = parts.next().unwrap();
        let hour: usize = timestamp[11..13].parse().unwrap();
        hour_counts[hour] += 1;
        let index = LEVELS.iter().position(|&l| l == level).unwrap();
        level_counts[index] += 1;
        if index == 0 {
            *errors.entry(message).or_default() += 1;
        }
    }

    let mut out = String::new();
    for (level, count) in LEVELS.iter().zip(level_counts) {
        writeln!(out, "{level} {count}").unwrap();
    }
    let (busiest, count) = hour_counts
        .iter()
        .enumerate()
        .max_by_key(|&(hour, &count)| (count, Reverse(hour)))
        .unwrap();
    writeln!(out, "busiest {busiest:02} {count}").unwrap();
    let mut ranked: Vec<(&str, u32)> = errors.into_iter().collect();
    ranked.sort_unstable_by_key(|&(message, count)| (Reverse(count), message));
    for (message, count) in ranked.into_iter().take(3) {
        writeln!(out, "{count} {message}").unwrap();
    }
    print!("{out}");
}
