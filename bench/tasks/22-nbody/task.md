# 22 N-body simulation

Read the number of steps `n`. Simulate the five Jovian planets exactly as the Computer Language Benchmarks
Game "n-body" program does, and print the system's energy before and after the `n` steps, each with
exactly nine decimals.

Constants: `PI = 3.141592653589793`, `SOLAR_MASS = 4*PI*PI`, `DAYS_PER_YEAR = 365.24`, `dt = 0.01`.
Bodies in order (position, velocity × DAYS_PER_YEAR, mass × SOLAR_MASS):

| body | x | y | z | vx | vy | vz | mass |
|---|---|---|---|---|---|---|---|
| Sun | 0 | 0 | 0 | 0 | 0 | 0 | 1 |
| Jupiter | 4.84143144246472090e+00 | -1.16032004402742839e+00 | -1.03622044471123109e-01 | 1.66007664274403694e-03 | 7.69901118419740425e-03 | -6.90460016972063023e-05 | 9.54791938424326609e-04 |
| Saturn | 8.34336671824457987e+00 | 4.12479856412430479e+00 | -4.03523417114321381e-01 | -2.76742510726862411e-03 | 4.99852801234917238e-03 | 2.30417297573763929e-05 | 2.85885980666130812e-04 |
| Uranus | 1.28943695621391310e+01 | -1.51111514016986312e+01 | -2.23307578892655734e-01 | 2.96460137564761618e-03 | 2.37847173959480950e-03 | -2.96589568540237556e-05 | 4.36624404335156298e-05 |
| Neptune | 1.53796971148509165e+01 | -2.59193146099879641e+01 | 1.79258772950371181e-01 | 2.68067772490389322e-03 | 1.62824170038242295e-03 | -9.51592254519715870e-05 | 5.15138902046611451e-05 |

1. Offset momentum: with `p = Σ v·m` over all bodies, set the Sun's velocity to `-p / SOLAR_MASS`.
2. Energy: `Σ ½·m·|v|²` minus, for every pair `i < j`, `mᵢ·mⱼ / |posᵢ − posⱼ|`.
3. One step: for every pair `i < j`: `d = posᵢ − posⱼ`, `d2 = |d|²`, `mag = dt / (d2 · √d2)`,
   `vᵢ −= d·mⱼ·mag`, `vⱼ += d·mᵢ·mag`. Then every body moves: `pos += dt·v`.

### Example input
```
1000
```
### Example output
```
-0.169075164
-0.169087605
```
