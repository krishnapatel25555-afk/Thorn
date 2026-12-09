fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let n: usize = input.trim().parse().unwrap();
    let mut lengths = vec![0u32; n];
    lengths[1] = 1;
    let mut best = (1, 1);
    for start in 2..n {
        let mut value = start as u64;
        let mut steps = 0;
        while value >= n as u64 || lengths[value as usize] == 0 {
            value = if value % 2 == 0 {
                value / 2
            } else {
                3 * value + 1
            };
            steps += 1;
        }
        let length = lengths[value as usize] + steps;
        lengths[start] = length;
        if length > best.1 {
            best = (start, length);
        }
    }
    println!("{} {}", best.0, best.1);
}
