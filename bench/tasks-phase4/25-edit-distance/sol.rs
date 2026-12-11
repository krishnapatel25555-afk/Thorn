use std::fmt::Write;

fn dist(a: &[u8], b: &[u8], prev: &mut Vec<usize>, cur: &mut Vec<usize>) -> usize {
    prev.clear();
    prev.extend(0..=b.len());
    cur.clear();
    cur.resize(b.len() + 1, 0);
    for (i, &ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let sub = prev[j] + usize::from(ca != cb);
            cur[j + 1] = sub.min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        std::mem::swap(prev, cur);
    }
    prev[b.len()]
}

fn word(w: &str) -> &str {
    if w == "-" {
        ""
    } else {
        w
    }
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut lines = input.lines();
    let n: usize = lines.next().unwrap().trim().parse().unwrap();
    let (mut prev, mut cur) = (Vec::new(), Vec::new());
    let mut out = String::new();
    let mut total = 0;
    for line in lines.take(n) {
        let (a, b) = line.split_once(' ').unwrap();
        let d = dist(word(a).as_bytes(), word(b.trim()).as_bytes(), &mut prev, &mut cur);
        total += d;
        writeln!(out, "{d}").unwrap();
    }
    writeln!(out, "total {total}").unwrap();
    print!("{out}");
}
