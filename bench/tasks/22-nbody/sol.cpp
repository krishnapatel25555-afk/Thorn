#include <array>
#include <cmath>
#include <cstdio>
#include <iostream>

namespace {

constexpr double kPi = 3.141592653589793;
constexpr double kSolarMass = 4 * kPi * kPi;
constexpr double kDaysPerYear = 365.24;
constexpr double kDt = 0.01;

struct Body {
  double x, y, z, vx, vy, vz, mass;
};

std::array<Body, 5> makeBodies() {
  return {{
      {0, 0, 0, 0, 0, 0, kSolarMass},
      {4.84143144246472090e+00, -1.16032004402742839e+00,
       -1.03622044471123109e-01, 1.66007664274403694e-03 * kDaysPerYear,
       7.69901118419740425e-03 * kDaysPerYear,
       -6.90460016972063023e-05 * kDaysPerYear,
       9.54791938424326609e-04 * kSolarMass},
      {8.34336671824457987e+00, 4.12479856412430479e+00,
       -4.03523417114321381e-01, -2.76742510726862411e-03 * kDaysPerYear,
       4.99852801234917238e-03 * kDaysPerYear,
       2.30417297573763929e-05 * kDaysPerYear,
       2.85885980666130812e-04 * kSolarMass},
      {1.28943695621391310e+01, -1.51111514016986312e+01,
       -2.23307578892655734e-01, 2.96460137564761618e-03 * kDaysPerYear,
       2.37847173959480950e-03 * kDaysPerYear,
       -2.96589568540237556e-05 * kDaysPerYear,
       4.36624404335156298e-05 * kSolarMass},
      {1.53796971148509165e+01, -2.59193146099879641e+01,
       1.79258772950371181e-01, 2.68067772490389322e-03 * kDaysPerYear,
       1.62824170038242295e-03 * kDaysPerYear,
       -9.51592254519715870e-05 * kDaysPerYear,
       5.15138902046611451e-05 * kSolarMass},
  }};
}

void offsetMomentum(std::array<Body, 5> &bodies) {
  double px = 0, py = 0, pz = 0;
  for (const Body &b : bodies) {
    px += b.vx * b.mass;
    py += b.vy * b.mass;
    pz += b.vz * b.mass;
  }
  bodies[0].vx = -px / kSolarMass;
  bodies[0].vy = -py / kSolarMass;
  bodies[0].vz = -pz / kSolarMass;
}

double energy(const std::array<Body, 5> &bodies) {
  double e = 0;
  for (std::size_t i = 0; i < bodies.size(); ++i) {
    const Body &a = bodies[i];
    e += 0.5 * a.mass * (a.vx * a.vx + a.vy * a.vy + a.vz * a.vz);
    for (std::size_t j = i + 1; j < bodies.size(); ++j) {
      const Body &b = bodies[j];
      double dx = a.x - b.x, dy = a.y - b.y, dz = a.z - b.z;
      e -= a.mass * b.mass / std::sqrt(dx * dx + dy * dy + dz * dz);
    }
  }
  return e;
}

void advance(std::array<Body, 5> &bodies) {
  for (std::size_t i = 0; i < bodies.size(); ++i) {
    Body &a = bodies[i];
    for (std::size_t j = i + 1; j < bodies.size(); ++j) {
      Body &b = bodies[j];
      double dx = a.x - b.x, dy = a.y - b.y, dz = a.z - b.z;
      double d2 = dx * dx + dy * dy + dz * dz;
      double mag = kDt / (d2 * std::sqrt(d2));
      a.vx -= dx * b.mass * mag;
      a.vy -= dy * b.mass * mag;
      a.vz -= dz * b.mass * mag;
      b.vx += dx * a.mass * mag;
      b.vy += dy * a.mass * mag;
      b.vz += dz * a.mass * mag;
    }
  }
  for (Body &b : bodies) {
    b.x += kDt * b.vx;
    b.y += kDt * b.vy;
    b.z += kDt * b.vz;
  }
}

} // namespace

int main() {
  long long steps;
  std::cin >> steps;
  auto bodies = makeBodies();
  offsetMomentum(bodies);
  std::printf("%.9f\n", energy(bodies));
  for (long long i = 0; i < steps; ++i)
    advance(bodies);
  std::printf("%.9f\n", energy(bodies));
}
