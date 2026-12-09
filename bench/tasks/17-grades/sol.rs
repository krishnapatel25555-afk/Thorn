use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut students: HashMap<&str, (u32, u32)> = HashMap::new();
    let mut best: BTreeMap<&str, (u32, &str)> = BTreeMap::new();
    for line in input.lines().filter(|line| !line.is_empty()) {
        let mut fields = line.split(',');
        let name = fields.next().unwrap();
        let subject = fields.next().unwrap();
        let score: u32 = fields.next().unwrap().parse().unwrap();

        let (total, count) = students.entry(name).or_default();
        *total += score;
        *count += 1;

        let top = best.entry(subject).or_insert((score, name));
        if score > top.0 || (score == top.0 && name < top.1) {
            *top = (score, name);
        }
    }

    let mut averages: Vec<(&str, f64)> = students
        .into_iter()
        .map(|(name, (total, count))| (name, total as f64 / count as f64))
        .collect();
    averages.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));

    let mut out = String::new();
    for (name, average) in averages {
        writeln!(out, "{name} {average:.2}").unwrap();
    }
    writeln!(out, "---").unwrap();
    for (subject, (score, name)) in best {
        writeln!(out, "{subject} {name} {score}").unwrap();
    }
    print!("{out}");
}
