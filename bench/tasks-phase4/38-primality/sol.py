import sys

# Deterministic Miller-Rabin: these bases decide every n below 3,215,031,751.
BASES = (2, 3, 5, 7)


def is_prime(n):
    if n < 2:
        return False
    for p in BASES:
        if n % p == 0:
            return n == p
    d, s = n - 1, 0
    while d % 2 == 0:
        d //= 2
        s += 1
    for a in BASES:
        x = pow(a, d, n)
        if x == 1 or x == n - 1:
            continue
        for _ in range(s - 1):
            x = x * x % n
            if x == n - 1:
                break
        else:
            return False
    return True


def main():
    data = sys.stdin.buffer.read().split()
    k = int(data[0])
    primes = [n for n in map(int, data[1:k + 1]) if is_prime(n)]
    print(f"primes {len(primes)}\nsum {sum(primes)}\nmax {max(primes, default=0)}")


main()
