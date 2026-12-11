use std::io::{self, Read};

// Deterministic Miller-Rabin: these bases decide every n below 3,215,031,751.
const BASES: [u64; 4] = [2, 3, 5, 7];

fn pow_mod(mut b: u64, mut e: u64, m: u64) -> u64 {
    // m < 3e9, so every product fits in a u64.
    let mut r = 1;
    b %= m;
    while e > 0 {
        if e & 1 == 1 {
            r = r * b % m;
        }
        b = b * b % m;
        e >>= 1;
    }
    r
}

fn is_prime(n: u64) -> bool {
    if n < 2 {
        return false;
    }
    for p in BASES {
        if n % p == 0 {
            return n == p;
        }
    }
    let (mut d, mut s) = (n - 1, 0);
    while d % 2 == 0 {
        d /= 2;
        s += 1;
    }
    'bases: for a in BASES {
        let mut x = pow_mod(a, d, n);
        if x == 1 || x == n - 1 {
            continue;
        }
        for _ in 1..s {
            x = x * x % n;
            if x == n - 1 {
                continue 'bases;
            }
        }
        return false;
    }
    true
}

fn main() {
    let mut s = String::new();
    io::stdin().read_to_string(&mut s).unwrap();
    let mut it = s.split_ascii_whitespace().map(|x| x.parse::<u64>().unwrap());
    let k = it.next().unwrap() as usize;
    let (mut count, mut sum, mut max) = (0u64, 0u64, 0u64);
    for n in it.take(k) {
        if is_prime(n) {
            count += 1;
            sum += n;
            max = max.max(n);
        }
    }
    println!("primes {count}\nsum {sum}\nmax {max}");
}
