use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fmt::Write;

fn dijkstra(graph: &[Vec<(usize, u64)>], source: usize) -> Vec<Option<u64>> {
    let mut dist: Vec<Option<u64>> = vec![None; graph.len()];
    let mut heap = BinaryHeap::new();
    dist[source] = Some(0);
    heap.push(Reverse((0, source)));
    while let Some(Reverse((d, node))) = heap.pop() {
        if dist[node] != Some(d) {
            continue;
        }
        for &(next, weight) in &graph[node] {
            let candidate = d + weight;
            if dist[next].is_none_or(|current| candidate < current) {
                dist[next] = Some(candidate);
                heap.push(Reverse((candidate, next)));
            }
        }
    }
    dist
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut numbers = input
        .split_ascii_whitespace()
        .map(|t| t.parse::<u64>().unwrap());
    let mut next = || numbers.next().unwrap();
    let n = next() as usize;
    let m = next() as usize;
    let mut graph: Vec<Vec<(usize, u64)>> = vec![Vec::new(); n + 1];
    for _ in 0..m {
        let (u, v, w) = (next() as usize, next() as usize, next());
        graph[u].push((v, w));
        graph[v].push((u, w));
    }
    let queries = next();
    let mut out = String::new();
    for _ in 0..queries {
        let (s, t) = (next() as usize, next() as usize);
        match dijkstra(&graph, s)[t] {
            Some(d) => writeln!(out, "{d}").unwrap(),
            None => writeln!(out, "-1").unwrap(),
        }
    }
    print!("{out}");
}
