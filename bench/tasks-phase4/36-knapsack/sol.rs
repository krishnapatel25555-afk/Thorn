use std::io::{self, Read};

fn main() {
    let mut s = String::new();
    io::stdin().read_to_string(&mut s).unwrap();
    let mut it = s.split_ascii_whitespace().map(|x| x.parse::<u64>().unwrap());
    let n = it.next().unwrap() as usize;
    let cap = it.next().unwrap() as usize;
    let mut d = vec![0u64; cap + 1];
    for _ in 0..n {
        let w = it.next().unwrap() as usize;
        let v = it.next().unwrap();
        // Downwards, so that d[c - w] still holds the value without this item.
        for c in (w..=cap).rev() {
            let q = d[c - w] + v;
            if q > d[c] {
                d[c] = q;
            }
        }
    }
    let sum: u64 = d.iter().sum();
    println!("best {}\nsum {}", d[cap], sum);
}
