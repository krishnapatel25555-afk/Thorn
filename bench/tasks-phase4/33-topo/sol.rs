use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::fmt::Write;

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut ids: HashMap<&str, usize> = HashMap::new();
    let mut names: Vec<&str> = Vec::new();
    let mut users: Vec<Vec<usize>> = Vec::new();
    let mut need: Vec<usize> = Vec::new();
    fn id<'a>(
        name: &'a str,
        ids: &mut HashMap<&'a str, usize>,
        names: &mut Vec<&'a str>,
        users: &mut Vec<Vec<usize>>,
        need: &mut Vec<usize>,
    ) -> usize {
        *ids.entry(name).or_insert_with(|| {
            names.push(name);
            users.push(Vec::new());
            need.push(0);
            names.len() - 1
        })
    }
    for line in input.lines() {
        let Some((name, deps)) = line.split_once(':') else { continue };
        let p = id(name, &mut ids, &mut names, &mut users, &mut need);
        for d in deps.split_ascii_whitespace() {
            let q = id(d, &mut ids, &mut names, &mut users, &mut need);
            users[q].push(p);
            need[p] += 1;
        }
    }
    let mut heap: BinaryHeap<Reverse<(&str, usize)>> = (0..names.len())
        .filter(|&i| need[i] == 0)
        .map(|i| Reverse((names[i], i)))
        .collect();
    let mut order: Vec<&str> = Vec::with_capacity(names.len());
    while let Some(Reverse((name, i))) = heap.pop() {
        order.push(name);
        for &u in &users[i] {
            need[u] -= 1;
            if need[u] == 0 {
                heap.push(Reverse((names[u], u)));
            }
        }
    }
    let mut out = String::new();
    writeln!(out, "installed {}", order.len()).unwrap();
    for name in order.iter().step_by((order.len() / 20).max(1)) {
        writeln!(out, "{name}").unwrap();
    }
    if order.len() < names.len() {
        writeln!(out, "stuck {}", names.len() - order.len()).unwrap();
    }
    print!("{out}");
}
