use std::fmt::Write;

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut it = input.split_ascii_whitespace();
    let mut next = || it.next().unwrap();
    let n: usize = next().parse().unwrap();
    let k: usize = next().parse().unwrap();
    let t: usize = next().parse().unwrap();
    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(n);
    for _ in 0..n {
        let x: f64 = next().parse().unwrap();
        let y: f64 = next().parse().unwrap();
        pts.push((x, y));
    }
    let mut cen: Vec<(f64, f64)> = pts[..k].to_vec();
    let mut sums = vec![(0.0f64, 0.0f64); k];
    let mut cnt = vec![0usize; k];
    let mut sse = 0.0;
    for _ in 0..t {
        sums.fill((0.0, 0.0));
        cnt.fill(0);
        sse = 0.0;
        for &(x, y) in &pts {
            let (mut best, mut bd) = (0, f64::INFINITY);
            for (c, &(cx, cy)) in cen.iter().enumerate() {
                let d = (x - cx) * (x - cx) + (y - cy) * (y - cy);
                if d < bd {
                    best = c;
                    bd = d;
                }
            }
            sums[best].0 += x;
            sums[best].1 += y;
            cnt[best] += 1;
            sse += bd;
        }
        for c in 0..k {
            if cnt[c] > 0 {
                cen[c] = (sums[c].0 / cnt[c] as f64, sums[c].1 / cnt[c] as f64);
            }
        }
    }
    let mut out = String::new();
    for c in 0..k {
        writeln!(out, "{:.3} {:.3} {}", cen[c].0, cen[c].1, cnt[c]).unwrap();
    }
    writeln!(out, "sse {sse:.3}").unwrap();
    print!("{out}");
}
