"""Calibrate a fresh judge with vetted public sources and nontrivial existing fixtures (no models)."""

import argparse
import base64
import json
import math
from pathlib import Path
import run
from experiment import LANGS, InfraError
from judge import Judge, RemoteJudge, normalize, outputs_match

TESTS = ("13-word-freq", "16-bank", "20-shortest-path")
# Demand at least 2x independent wall-clock and CPU headroom for every public control.
LIMITS = {"compile_wall_s": 20, "compile_cpu_s": 15, "wall_s": 4, "cpu_s": 2}


def check(judge):
    records = []
    for task in TESTS:

        def blob(rel):
            return run.git("show", run.BASE + ":bench/tasks/" + task + "/" + rel).decode("utf-8")

        inp, want = blob("tests/2.in"), blob("tests/2.out")
        for lang in LANGS:
            result = judge.job({"language": lang, "source": blob("sol." + lang), "stdin": inp})
            if result.get("status") != "ok" or not outputs_match(
                normalize(base64.b64decode(result["out"], validate=True)), normalize(want.encode())
            ):
                raise InfraError("vetted control failed on " + task + "/" + lang)
            elapsed = {k: result[k] for k in LIMITS}
            if any(
                not isinstance(v, (float, int))
                or not math.isfinite(v)
                or v < 0
                or v >= LIMITS[k] / 2
                for k, v in elapsed.items()
            ):
                raise InfraError("insufficient execution/compile headroom on " + task + "/" + lang)
            records.append({"task": task, "language": lang, **elapsed})
    return records


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--image-record", type=Path, required=True)
    p.add_argument("--judge-connection", type=Path, help="required off the disposable machine")
    p.add_argument("--output", type=Path, required=True)
    a = p.parse_args()
    image = json.loads(a.image_record.read_bytes())["image"]
    judge = RemoteJudge(image, a.judge_connection) if a.judge_connection else Judge(image)
    report = {"image": image, "limits_seconds": LIMITS, "records": check(judge)}
    with a.output.open("x") as f:
        json.dump(report, f, indent=2)
        f.write("\n")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
