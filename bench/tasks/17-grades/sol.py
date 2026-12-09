import sys
from collections import defaultdict


def main():
    scores = defaultdict(list)
    best = {}
    for line in sys.stdin.read().splitlines():
        name, subject, score = line.split(",")
        score = int(score)
        scores[name].append(score)
        candidate = (-score, name)
        if subject not in best or candidate < best[subject]:
            best[subject] = candidate
    averages = {name: sum(values) / len(values) for name, values in scores.items()}
    out = [
        f"{name} {averages[name]:.2f}"
        for name in sorted(averages, key=lambda n: (-averages[n], n))
    ]
    out.append("---")
    for subject in sorted(best):
        score, name = best[subject]
        out.append(f"{subject} {name} {-score}")
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
