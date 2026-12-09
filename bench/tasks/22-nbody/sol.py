import sys
from itertools import combinations

PI = 3.141592653589793
SOLAR_MASS = 4 * PI * PI
DAYS_PER_YEAR = 365.24
DT = 0.01


def make_bodies():
    planets = [
        (
            [4.84143144246472090e00, -1.16032004402742839e00, -1.03622044471123109e-01],
            [1.66007664274403694e-03, 7.69901118419740425e-03, -6.90460016972063023e-05],
            9.54791938424326609e-04,
        ),
        (
            [8.34336671824457987e00, 4.12479856412430479e00, -4.03523417114321381e-01],
            [-2.76742510726862411e-03, 4.99852801234917238e-03, 2.30417297573763929e-05],
            2.85885980666130812e-04,
        ),
        (
            [1.28943695621391310e01, -1.51111514016986312e01, -2.23307578892655734e-01],
            [2.96460137564761618e-03, 2.37847173959480950e-03, -2.96589568540237556e-05],
            4.36624404335156298e-05,
        ),
        (
            [1.53796971148509165e01, -2.59193146099879641e01, 1.79258772950371181e-01],
            [2.68067772490389322e-03, 1.62824170038242295e-03, -9.51592254519715870e-05],
            5.15138902046611451e-05,
        ),
    ]
    bodies = [([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], SOLAR_MASS)]
    for pos, vel, mass in planets:
        bodies.append(
            (pos, [v * DAYS_PER_YEAR for v in vel], mass * SOLAR_MASS)
        )
    return bodies


def offset_momentum(bodies):
    sun_velocity = bodies[0][1]
    for axis in range(3):
        momentum = sum(vel[axis] * mass for _, vel, mass in bodies)
        sun_velocity[axis] = -momentum / SOLAR_MASS


def energy(bodies, pairs):
    total = 0.0
    for _, vel, mass in bodies:
        total += 0.5 * mass * (vel[0] ** 2 + vel[1] ** 2 + vel[2] ** 2)
    for (p1, _, m1), (p2, _, m2) in pairs:
        dx, dy, dz = p1[0] - p2[0], p1[1] - p2[1], p1[2] - p2[2]
        total -= m1 * m2 / (dx * dx + dy * dy + dz * dz) ** 0.5
    return total


def advance(bodies, pairs, steps):
    for _ in range(steps):
        for (p1, v1, m1), (p2, v2, m2) in pairs:
            dx = p1[0] - p2[0]
            dy = p1[1] - p2[1]
            dz = p1[2] - p2[2]
            d2 = dx * dx + dy * dy + dz * dz
            mag = DT / (d2 * d2**0.5)
            f1 = m2 * mag
            f2 = m1 * mag
            v1[0] -= dx * f1
            v1[1] -= dy * f1
            v1[2] -= dz * f1
            v2[0] += dx * f2
            v2[1] += dy * f2
            v2[2] += dz * f2
        for pos, vel, _ in bodies:
            pos[0] += DT * vel[0]
            pos[1] += DT * vel[1]
            pos[2] += DT * vel[2]


def main():
    steps = int(sys.stdin.read())
    bodies = make_bodies()
    pairs = list(combinations(bodies, 2))
    offset_momentum(bodies)
    out = [f"{energy(bodies, pairs):.9f}"]
    advance(bodies, pairs, steps)
    out.append(f"{energy(bodies, pairs):.9f}")
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
