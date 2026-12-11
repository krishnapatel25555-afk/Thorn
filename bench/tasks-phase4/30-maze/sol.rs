use std::fmt::Write;

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut lines = input.lines();
    let mut dims = lines.next().unwrap().split_ascii_whitespace();
    let h: usize = dims.next().unwrap().parse().unwrap();
    let w: usize = dims.next().unwrap().parse().unwrap();
    let mut g = Vec::with_capacity(h * w);
    for _ in 0..h {
        g.extend_from_slice(lines.next().unwrap().as_bytes());
    }
    let mut dist = vec![-1i32; h * w];
    let s = g.iter().position(|&c| c == b'S').unwrap();
    dist[s] = 0;
    let mut queue = Vec::with_capacity(h * w);
    queue.push(s);
    let mut head = 0;
    while head < queue.len() {
        let v = queue[head];
        head += 1;
        let (y, x) = (v / w, v % w);
        let d = dist[v] + 1;
        let mut visit = |n: usize| {
            if dist[n] < 0 && g[n] != b'#' {
                dist[n] = d;
                queue.push(n);
            }
        };
        if y > 0 {
            visit(v - w);
        }
        if y + 1 < h {
            visit(v + w);
        }
        if x > 0 {
            visit(v - 1);
        }
        if x + 1 < w {
            visit(v + 1);
        }
    }
    let mut out = String::new();
    for (i, &c) in g.iter().enumerate() {
        if c == b'T' {
            writeln!(out, "{}", dist[i]).unwrap();
        }
    }
    writeln!(out, "reachable {}", queue.len()).unwrap();
    print!("{out}");
}
