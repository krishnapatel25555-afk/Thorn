fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut it = input.split_ascii_whitespace().map(|t| t.parse::<i64>().unwrap());
    let n = it.next().unwrap() as usize;
    let a: Vec<i64> = it.by_ref().take(n * n).collect();
    let b: Vec<i64> = it.by_ref().take(n * n).collect();
    let mut c = vec![0i64; n * n];
    for i in 0..n {
        let row = &mut c[i * n..(i + 1) * n];
        for k in 0..n {
            let x = a[i * n + k];
            let bk = &b[k * n..(k + 1) * n];
            for (r, &y) in row.iter_mut().zip(bk) {
                *r += x * y;
            }
        }
    }
    let trace: i64 = (0..n).map(|i| c[i * n + i]).sum();
    let sum: i64 = c.iter().sum();
    let row: Vec<String> = c[..n.min(10)].iter().map(|v| v.to_string()).collect();
    println!("trace {trace}\nsum {sum}\nrow {}", row.join(" "));
}
