fn find(parent: &mut [u32], mut x: u32) -> u32 {
    while parent[x as usize] != x {
        let up = parent[parent[x as usize] as usize];
        parent[x as usize] = up;
        x = up;
    }
    x
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut it = input.split_ascii_whitespace().map(|t| t.parse::<u64>().unwrap());
    let n = it.next().unwrap() as usize;
    let m = it.next().unwrap() as usize;
    let mut edges: Vec<(u64, u32, u32)> = Vec::with_capacity(m);
    for _ in 0..m {
        let u = it.next().unwrap() as u32;
        let v = it.next().unwrap() as u32;
        let w = it.next().unwrap();
        edges.push((w, u, v));
    }
    edges.sort_unstable();
    let mut parent: Vec<u32> = (0..=n as u32).collect();
    let mut size = vec![1u32; n + 1];
    let (mut total, mut used, mut top) = (0u64, 0usize, 0u64);
    for (w, u, v) in edges {
        let mut a = find(&mut parent, u);
        let mut b = find(&mut parent, v);
        if a == b {
            continue;
        }
        if size[a as usize] < size[b as usize] {
            std::mem::swap(&mut a, &mut b);
        }
        parent[b as usize] = a;
        size[a as usize] += size[b as usize];
        total += w;
        used += 1;
        top = w;
    }
    println!("weight {total}\nedges {used}\ncomponents {}\nmax {top}", n - used);
}
