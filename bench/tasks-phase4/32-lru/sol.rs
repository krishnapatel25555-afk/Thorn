use std::collections::HashMap;

// A doubly linked list in vectors; node 0 is the sentinel: next[0] is the most recently used
// entry and prev[0] the least.
fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut lines = input.lines();
    let mut first = lines.next().unwrap().split_ascii_whitespace();
    let cap: usize = first.next().unwrap().parse().unwrap();
    let n: usize = first.next().unwrap().parse().unwrap();
    let mut index: HashMap<u64, usize> = HashMap::with_capacity(cap + 1);
    let (mut key, mut val) = (vec![0u64; cap + 1], vec![0u64; cap + 1]);
    let (mut prev, mut next) = (vec![0usize; cap + 1], vec![0usize; cap + 1]);
    let mut used = 0;
    let (mut hits, mut misses, mut total, mut evictions) = (0u64, 0u64, 0u64, 0u64);
    fn unlink(prev: &mut [usize], next: &mut [usize], i: usize) {
        let (p, q) = (prev[i], next[i]);
        next[p] = q;
        prev[q] = p;
    }
    fn push_front(prev: &mut [usize], next: &mut [usize], i: usize) {
        let first = next[0];
        next[i] = first;
        prev[i] = 0;
        prev[first] = i;
        next[0] = i;
    }
    for line in lines.take(n) {
        let mut p = line.split_ascii_whitespace();
        let op = p.next().unwrap();
        let k: u64 = p.next().unwrap().parse().unwrap();
        if op == "get" {
            match index.get(&k) {
                Some(&i) => {
                    hits += 1;
                    total += val[i];
                    unlink(&mut prev, &mut next, i);
                    push_front(&mut prev, &mut next, i);
                }
                None => misses += 1,
            }
        } else {
            let v: u64 = p.next().unwrap().parse().unwrap();
            if let Some(&i) = index.get(&k) {
                val[i] = v;
                unlink(&mut prev, &mut next, i);
                push_front(&mut prev, &mut next, i);
                continue;
            }
            let i = if used < cap {
                used += 1;
                used
            } else {
                let last = prev[0];
                unlink(&mut prev, &mut next, last);
                index.remove(&key[last]);
                evictions += 1;
                last
            };
            key[i] = k;
            val[i] = v;
            index.insert(k, i);
            push_front(&mut prev, &mut next, i);
        }
    }
    let mut recent = Vec::new();
    let mut i = next[0];
    while i != 0 && recent.len() < 10 {
        recent.push(key[i].to_string());
        i = next[i];
    }
    println!(
        "hits {hits}\nmisses {misses}\nsum {total}\nevictions {evictions}\nrecent {}",
        recent.join(" ")
    );
}
