fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let n: usize = input.trim().parse().unwrap();
    let mut is_prime = vec![true; n + 1];
    is_prime[0] = false;
    is_prime[1] = false;
    let mut i = 2;
    while i * i <= n {
        if is_prime[i] {
            for multiple in (i * i..=n).step_by(i) {
                is_prime[multiple] = false;
            }
        }
        i += 1;
    }
    let primes = || (0..=n).filter(|&i| is_prime[i]);
    let count = primes().count();
    let sum: u64 = primes().map(|p| p as u64).sum();
    println!("{count} {sum}");
}
