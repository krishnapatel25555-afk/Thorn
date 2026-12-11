use std::io::{self, Read};

fn main() {
    let mut s = String::new();
    io::stdin().read_to_string(&mut s).unwrap();
    let mut it = s.split_ascii_whitespace();
    let n: usize = it.next().unwrap().parse().unwrap();
    let q: usize = it.next().unwrap().parse().unwrap();
    // A trie in flat vectors: nx[v * 26 + c] is the child of node v for letter c (0: none).
    let mut nx: Vec<u32> = vec![0; 26];
    let mut ct: Vec<u64> = vec![0];
    for _ in 0..n {
        let mut v = 0usize;
        for &b in it.next().unwrap().as_bytes() {
            let i = v * 26 + (b - b'a') as usize;
            if nx[i] == 0 {
                nx[i] = ct.len() as u32;
                ct.push(0);
                nx.extend_from_slice(&[0; 26]);
            }
            v = nx[i] as usize;
            ct[v] += 1;
        }
    }
    let (mut total, mut top, mut none) = (0u64, 0u64, 0u64);
    for _ in 0..q {
        let mut v = 0usize;
        for &b in it.next().unwrap().as_bytes() {
            v = nx[v * 26 + (b - b'a') as usize] as usize;
            if v == 0 {
                break;
            }
        }
        let r = if v > 0 { ct[v] } else { 0 };
        total += r;
        top = top.max(r);
        none += u64::from(r == 0);
    }
    println!("total {total}\nmax {top}\nnone {none}");
}
