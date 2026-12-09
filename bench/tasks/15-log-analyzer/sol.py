import sys
from collections import Counter

LEVELS = ["ERROR", "WARN", "INFO", "DEBUG"]


def main():
    levels = Counter()
    hours = Counter()
    errors = Counter()
    for line in sys.stdin.read().splitlines():
        timestamp, level, message = line.split(" ", 2)
        levels[level] += 1
        hours[timestamp[11:13]] += 1
        if level == "ERROR":
            errors[message] += 1
    out = [f"{level} {levels[level]}" for level in LEVELS]
    hour, count = min(hours.items(), key=lambda item: (-item[1], item[0]))
    out.append(f"busiest {hour} {count}")
    top_errors = sorted(errors.items(), key=lambda item: (-item[1], item[0]))[:3]
    out.extend(f"{count} {message}" for message, count in top_errors)
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
