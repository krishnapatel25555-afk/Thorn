import sys


def main():
    n = int(sys.stdin.read())
    sieve = bytearray([1]) * (n + 1)
    sieve[0] = sieve[1] = 0
    for i in range(2, int(n**0.5) + 1):
        if sieve[i]:
            sieve[i * i :: i] = bytes(len(range(i * i, n + 1, i)))
    primes = [i for i, is_prime in enumerate(sieve) if is_prime]
    print(len(primes), sum(primes))


if __name__ == "__main__":
    main()
