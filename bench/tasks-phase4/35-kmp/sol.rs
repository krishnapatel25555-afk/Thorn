use std::io::{self, Read, Write};

fn main() {
    let mut s = String::new();
    io::stdin().read_to_string(&mut s).unwrap();
    let mut lines = s.lines();
    let k: usize = lines.next().unwrap().trim().parse().unwrap();
    let t = lines.next().unwrap().as_bytes();
    let mut out = String::new();
    let mut total = 0u64;
    for p in lines.take(k) {
        let p = p.as_bytes();
        let m = p.len();
        // KMP: f[i] is the length of the longest proper border of p[..=i].
        let mut f = vec![0usize; m];
        let mut j = 0;
        for i in 1..m {
            while j > 0 && p[i] != p[j] {
                j = f[j - 1];
            }
            if p[i] == p[j] {
                j += 1;
            }
            f[i] = j;
        }
        let mut c = 0u64;
        j = 0;
        for &ch in t {
            while j > 0 && ch != p[j] {
                j = f[j - 1];
            }
            if ch == p[j] {
                j += 1;
                if j == m {
                    c += 1;
                    j = f[j - 1];
                }
            }
        }
        total += c;
        out.push_str(&c.to_string());
        out.push('\n');
    }
    out.push_str(&format!("total {total}\n"));
    io::stdout().write_all(out.as_bytes()).unwrap();
}
