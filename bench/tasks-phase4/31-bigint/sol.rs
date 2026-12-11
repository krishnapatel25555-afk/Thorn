use std::fmt::Write;

const BASE: u64 = 1_000_000_000;

/// Little-endian limbs in base 10^9.
fn mul_small(a: &mut Vec<u64>, m: u64) {
    let mut carry = 0;
    for x in a.iter_mut() {
        let v = *x * m + carry;
        *x = v % BASE;
        carry = v / BASE;
    }
    while carry > 0 {
        a.push(carry % BASE);
        carry /= BASE;
    }
}

/// a += b
fn add_into(a: &mut Vec<u64>, b: &[u64]) {
    if a.len() < b.len() {
        a.resize(b.len(), 0);
    }
    let mut carry = 0;
    for i in 0..a.len() {
        let v = a[i] + b.get(i).copied().unwrap_or(0) + carry;
        a[i] = v % BASE;
        carry = v / BASE;
        if carry == 0 && i >= b.len() {
            break;
        }
    }
    if carry > 0 {
        a.push(carry);
    }
}

fn digits_and_sum(a: &[u64]) -> (usize, u64) {
    let top = *a.last().unwrap();
    let top_digits = top.to_string();
    let mut sum: u64 = top_digits.bytes().map(|c| u64::from(c - b'0')).sum();
    for &x in &a[..a.len() - 1] {
        let mut v = x;
        for _ in 0..9 {
            sum += v % 10;
            v /= 10;
        }
    }
    (top_digits.len() + 9 * (a.len() - 1), sum)
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut lines = input.lines();
    let k: usize = lines.next().unwrap().trim().parse().unwrap();
    let mut out = String::new();
    for line in lines.take(k) {
        let p: Vec<&str> = line.split_ascii_whitespace().collect();
        let mut v = vec![1u64];
        match p[0] {
            "fact" => {
                for i in 2..=p[1].parse::<u64>().unwrap() {
                    mul_small(&mut v, i);
                }
            }
            "fib" => {
                let (mut a, mut b) = (vec![0u64], vec![1u64]);
                for _ in 0..p[1].parse::<u64>().unwrap() {
                    add_into(&mut a, &b);
                    std::mem::swap(&mut a, &mut b);
                }
                v = a;
            }
            _ => {
                let base: u64 = p[1].parse().unwrap();
                for _ in 0..p[2].parse::<u64>().unwrap() {
                    mul_small(&mut v, base);
                }
            }
        }
        let (d, s) = digits_and_sum(&v);
        writeln!(out, "digits {d} sum {s}").unwrap();
    }
    print!("{out}");
}
