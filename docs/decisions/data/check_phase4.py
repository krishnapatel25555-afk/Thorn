"""Recompute the Phase 4 review numbers from checked-in raw samples. No timing."""
import json
from pathlib import Path
from statistics import geometric_mean, median

REPORT = Path(__file__).resolve().parents[3] / "bench" / "report"


def check(file, size):
    data = json.loads((REPORT / file).read_text(encoding="utf-8"))
    rows = data["tasks"]
    assert len({t["task"] for t in rows}) == len(rows) == size
    fields = ["wall_ns", "rss_kib"]
    if data["schema"] == 2:
        fields.append("build_ms")
    for row in rows:
        builds = row["builds"]
        assert len(row["orders"]) == data["rounds"]
        assert all(sorted(o) == sorted(builds) for o in row["orders"])
        for samples in builds.values():
            for field in fields:
                rounds = "build_rounds" if field == "build_ms" else "rounds"
                assert len(samples[field]) == data[rounds]
                assert min(samples[field]) > 0

    for label, summaries in data["summary"].items():
        legacy = data["schema"] == 1
        for ref, summary in ({"cpp": summaries} if legacy else summaries).items():
            ratios = {}
            for row in rows:
                a, b = row["builds"][label], row["builds"][ref]
                ratios[row["task"]] = [median(a[k]) / median(b[k]) for k in fields]
            both = [name for name, r in ratios.items() if max(r[:2]) <= 1]
            assert both == summary["both"]
            if not legacy:
                assert [n for n, r in ratios.items() if max(r) <= 1] == summary["all"]
            means = []
            for metric, values in zip(("time", "memory", "build"), zip(*ratios.values())):
                assert sum(v <= 1 for v in values) == summary[metric + "_ok"]
                key = "geomean_" + metric + ("_vs_cpp" if legacy else "")
                # Build samples are stored rounded to 0.01 ms, others in raw units.
                tolerance = 0.0001 if metric == "build" else 0.0000051
                mean = geometric_mean(values)
                assert abs(mean - summary[key]) < tolerance, (file, label, ref, key, mean)
                means.append(f"{mean:.4f}")
            print(file, label, ref, f"{len(both)}/{size}", *means)


if __name__ == "__main__":
    check("phase4-scorecard.json", 22)
    check("phase4-rust-scorecard.json", 28)
    check("phase4-build-scorecard.json", 38)
    check("phase4-run-time-scorecard.json", 38)
