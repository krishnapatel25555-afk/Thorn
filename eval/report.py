"""Analyze a complete real transcript grid. No implicit failed-task exclusion or imputation."""

from __future__ import annotations
import argparse
import collections
import decimal
import json
import math
import random
from pathlib import Path
from adapters import count_request, generation_request, decode, check_llama_props, LOCAL_KINDS
from experiment import (
    BASE,
    Corpus,
    LANGS,
    PROTOCOL,
    nonneg,
    schedule,
    jsonl,
    messages,
    retry_prompt,
    sha,
    canonical,
    exercise,
    InfraError,
    extract,
    visible_feedback,
)
import run
from run import cell_id, MARK, validate
from judge import RemoteJudge


def row_from_events(events, cell, model, max_attempts):
    if (
        not events
        or events[0].get("event") != "start"
        or events[0].get("cell") != list(cell)
        or events[-1].get("event") != "finish"
    ):
        raise ValueError("incomplete or mismatched cell")
    end = events[-1]
    a = end["attempt"]
    grades = {
        "pass",
        "syntax",
        "type",
        "compile_other",
        "runtime",
        "timeout",
        "output_limit",
        "wrong_output",
        "format",
        "truncated",
        "refusal",
    }
    if (
        type(a) is not int
        or end["status"] not in grades
        or end["stage"] not in ("visible", "hidden")
    ):
        raise ValueError("invalid terminal grade or stage")
    statuses = [v for v in events if v["event"] == "visible"]
    responses = [v for v in events if v["event"] == "response"]
    if any(
        v["status"] not in grades
        or not isinstance(v["feedback"], str)
        or len(v["feedback"]) > 1600
        for v in statuses
    ):
        raise ValueError("invalid visible grade or feedback")
    if not 1 <= a <= max_attempts or len(statuses) != a:
        raise ValueError("attempt budget or visible result mismatch")
    if [x["event"] for x in events] != ["start"] + ["request", "response", "visible"] * a + [
        "finish"
    ]:
        raise ValueError("noncanonical event sequence")
    indices = list(range(1, a + 1))
    if any(
        [e["attempt"] for e in events if e["event"] == tag] != indices
        for tag in ("request", "response", "visible")
    ):
        raise ValueError("noncontiguous attempt numbers")
    if any(s["status"] == "pass" for s in statuses[:-1]) or (statuses[-1]["status"] == "pass") != (
        end["stage"] == "hidden"
    ):
        raise ValueError("hidden retry or invalid stop")
    if end["stage"] == "visible" and (
        a != max_attempts or statuses[-1]["status"] != end["status"]
    ):
        raise ValueError("early censoring")
    if type(end["ok"]) is not bool or end["ok"] != (end["status"] == "pass"):
        raise ValueError("conflicting grade")
    row = {
        "task": cell[0],
        "lang": cell[1],
        "model": cell[2],
        "rep": cell[3],
        "category": events[0]["category"],
        "group": events[0]["group"],
        "n": a,
        "ok": end["ok"],
        "outcome": end["status"],
        "stage": end["stage"],
        "first": end["ok"] and a == 1,
        "input": 0,
        "output": 0,
        "spec": 0,
        "cached": 0,
        "uncached_spec_min": 0,
        "uncached_spec_max": 0,
        "failures": [s["status"] for s in statuses if s["status"] != "pass"]
        + ([end["status"]] if end["stage"] == "hidden" and not end["ok"] else []),
        "ids": [],
    }
    for ev in responses:
        if ev.get("model") != model or not ev.get("response_id"):
            raise ValueError("unmatched response provenance")
        row["ids"].append(ev["response_id"])
        u = ev["usage"]
        i, o, c, s = u["input"], u["output"], u["cached_input"], ev["spec_marginal"]
        if (
            any(not nonneg(v) for v in (i, o, s))
            or s > i
            or i != ev["native_input_count"]
            or (cell[1] != "th" and s)
        ):
            raise ValueError("incorrect usage record")
        if c is not None and (not nonneg(c) or c > i):
            raise ValueError("invalid cache count")
        row["input"] += i
        row["output"] += o
        row["spec"] += s
        if row["cached"] is None or c is None:
            row["cached"] = row["uncached_spec_min"] = row["uncached_spec_max"] = None
        else:
            row["cached"] += c
            row["uncached_spec_min"] += max(0, s - c)
            row["uncached_spec_max"] += min(s, i - c)
    return row


def check_wire(wire, events, cfg, p, task, lang, spec, ids, *, capture_only=False):
    """Reconstruct canonical native count and generation bodies, not two matching logs."""
    j = 0

    def pair(expected):
        nonlocal j
        if j + 2 > len(wire):
            raise ValueError("missing private HTTP exchange")
        q, r = wire[j : j + 2]
        j += 2
        cid = q.get("client_request_id")
        if (
            q["event"] != "http_request"
            or r["event"] != "http_response"
            or not isinstance(cid, str)
            or len(cid) != 36
            or cid != r.get("client_request_id")
            or ("request", cid) in ids
            or (q["endpoint"], q["body"]) != expected
            or r["endpoint"] != expected[0]
            or r.get("evidence_sha256") != sha(canonical(r["body"]))
        ):
            raise ValueError("native evidence differs from canonical enrollment or request")
        ids.add(("request", cid))
        return r["body"]

    def count(ms):
        raw = pair(count_request(cfg, ms))
        n = raw.get("count" if cfg["kind"] == "vllm" else "input_tokens")
        if not nonneg(n) or n == 0:
            raise ValueError("invalid private native count")
        if cfg["kind"] == "vllm" and (
            not nonneg(raw.get("max_model_len"))
            or raw["max_model_len"] < p["max_input"] + p["max_output"]
        ):
            raise ValueError("insufficient live serving context")
        return n

    ms = messages(task, lang, spec)
    a = events[-1]["attempt"]
    for i in range(a):
        req, ans, visible = events[1 + i * 3 : 4 + i * 3]
        if req["messages"] != ms:
            raise ValueError(
                "prompt differs from frozen task, example, starter, spec or retry history"
            )
        if cfg["kind"] == "llamacpp":
            check_llama_props(cfg, p, pair(("/props", None)))
        n = count(ms)
        marginal = n - count([{**ms[0], "content": BASE}, *ms[1:]]) if lang == "th" else 0
        if not 0 <= marginal <= n or (lang == "th" and marginal == 0):
            raise ValueError("invalid native teaching marginal")
        raw = pair(generation_request(cfg, p, ms))
        try:
            real = decode(cfg, p, raw, n, marginal)
        except InfraError as ex:
            raise ValueError("invalid native response evidence") from ex
        logged = {k: v for k, v in ans.items() if k not in ("event", "utc", "attempt")}
        if real != logged:
            raise ValueError("recorded reply does not match native evidence")
        rid = (cfg["id"], real["response_id"])
        if rid in ids:
            raise ValueError("a response was counted twice")
        ids.add(rid)
        if capture_only:
            if a != 1:
                raise ValueError("capture prevalidation is first-attempt only")
            continue
        deterministic = (
            "truncated"
            if real["finish"] == "length"
            else "refusal"
            if real["finish"] in ("refusal", "content_filter")
            else "format"
            if extract(real["text"]) is None
            else None
        )
        if deterministic != (
            visible["status"] if visible["status"] in ("truncated", "refusal", "format") else None
        ):
            raise ValueError("grade disagrees with native completion")
        idx = visible.get("example")
        if (
            (idx is not None and (type(idx) is not int or not 1 <= idx <= len(task.examples)))
            or not isinstance(visible.get("diagnostic"), str)
            or len(visible["diagnostic"]) > 1600
            or visible["feedback"] != visible_feedback(visible["status"], idx)
        ):
            raise ValueError("unexpected or arbitrary visible feedback")
        if i + 1 < a:
            ms = retry_prompt(ms, real, visible["feedback"])
    if j != len(wire):
        raise ValueError("unaccounted private HTTP exchanges")


def compare_regrade(expected, replay):
    variance = []
    if len(expected) != len(replay):
        raise ValueError("independent sandbox regrade disagrees with recorded stop")
    for rec, obs in zip(expected, replay, strict=True):
        if (
            rec.get("event") == "visible"
            and obs.get("event") == "visible"
            and rec["status"] == obs["status"]
            and rec["status"] != "pass"
            and rec["diagnostic"] != obs["diagnostic"]
        ):
            variance.append(
                {
                    "attempt": rec["attempt"],
                    "status": rec["status"],
                    "recorded_sha256": sha(rec["diagnostic"].encode()),
                    "regraded_sha256": sha(obs["diagnostic"].encode()),
                }
            )
            rec = {**rec, "diagnostic": obs["diagnostic"]}
        if rec != obs:
            raise ValueError(
                "independent sandbox regrade disagrees with recorded verdict or retry"
            )
    return variance


def validated_cell(e, model, p, corpus, spec, root, ids, judge=None):
    cell = cell_id(e) + ".jsonl"
    events = jsonl(root / "cells" / cell)
    row = row_from_events(events, e, model["model"], p["attempts"])
    task = corpus.public(e[0], e[1])
    if (row["group"], row["category"]) != (task.group, task.category):
        raise ValueError("trial group differs from frozen manifest")
    check_wire(jsonl(root / "wire" / cell), events, model, p, task, e[1], spec, ids)
    row["diagnostic_variance"] = []
    if judge is not None:
        # No inference, no secrets are handed to the judge. Regrade every recorded source;
        # independently regenerate retry-visible feedback and hard stop/hidden verdict.
        answers = iter([x for x in events if x["event"] == "response"])

        class Recorded:
            def complete(self, ms):
                try:
                    return next(answers)
                except StopIteration:
                    raise ValueError("regrading disagreement changed retry count") from None

        replay = []
        exercise(
            task=task,
            lang=e[1],
            spec=spec,
            adapter=Recorded(),
            judge=judge,
            hidden=lambda: corpus.hidden(e[0]),
            attempts=p["attempts"],
            log=lambda k, v: (
                replay.append({"event": k, **v}) if k in ("request", "visible", "finish") else None
            ),
        )
        expected = [
            {k: v for k, v in x.items() if k != "utc"}
            for x in events
            if x["event"] in ("request", "visible", "finish")
        ]
        row["diagnostic_variance"] = compare_regrade(expected, replay)
    return row


def read(root, corpus, judge=None):
    study = json.loads((root / "study.json").read_text("utf-8"))
    if study["protocol"] != PROTOCOL or study["corpus"] != MARK:
        raise ValueError("cannot score an unknown protocol, corpus or synthetic run")
    config = study["config"]
    if (
        sha(canonical(config)) != study["config_sha256"]
        or study["harness"] != run.git("rev-parse", "HEAD").decode().strip()
        or run.git("status", "--porcelain", "--", "eval").strip()
    ):
        raise ValueError("enrollment digest or clean harness revision differs")
    p = validate(config)
    models = {x["id"]: x["model"] for x in config["models"]}
    expected = study["expected_cells"]
    if (
        study["language"] != config["language_revision"]
        or [
            list(e)
            for e in schedule(corpus, config["split"], list(models), p["repeats"], p["seed"])
        ]
        != expected
    ):
        raise ValueError("header differs from frozen corpus/schedule")
    spec = run.git("show", config["language_revision"] + ":spec/thorn.md").decode("utf-8")
    if sha(spec.encode()) != study.get("spec_sha256"):
        raise ValueError("recorded teaching spec differs from frozen Git blob")
    cells, q = run.quote(config, corpus)
    if (
        study.get("quote") != q
        or study.get("judge", {}).get("language_revision") != config["language_revision"]
    ):
        raise ValueError("changed quote or language provenance")
    if judge is not None and judge.preflight(config["language_revision"]) != study["judge"]:
        raise ValueError("regrade environment differs from frozen judge")
    model_config = {x["id"]: x for x in config["models"]}
    tasks = {cell[0] for cell in expected}
    grid = {
        (t, lang, m, r)
        for t in tasks
        for lang in LANGS
        for m in models
        for r in range(p["repeats"])
    }
    if (
        len(expected) != len(grid)
        or set(map(tuple, expected)) != grid
        or len(tasks) != (20 if config["split"] == "dev" else 10)
    ):
        raise ValueError("unbalanced design header")
    files = {v.stem: v for v in (root / "cells").glob("*.jsonl")}
    if files.keys() != {cell_id(e) for e in expected} or files.keys() != {
        v.stem for v in (root / "wire").glob("*.jsonl")
    }:
        raise ValueError(
            "missing or extra trials or native transcripts; do not publish a partial scoreboard"
        )
    out = []
    ids = set()
    for e in expected:
        out.append(validated_cell(e, model_config[e[2]], p, corpus, spec, root, ids, judge))
    return study, out


def ratio(a, b):
    return a / b if b else None


def metrics(rows):
    success = [r for r in rows if r["ok"]]
    n = len(rows)
    s = len(success)
    i = sum(r["input"] for r in rows)
    o = sum(r["output"] for r in rows)
    spec = sum(r["spec"] for r in rows)
    cached = None if any(r["cached"] is None for r in rows) else sum(r["cached"] for r in rows)

    def maybe(k):
        return None if cached is None else ratio(sum(r[k] for r in rows), i - cached + o)

    result = {
        "pass1": ratio(sum(r["first"] for r in rows), n),
        "pass_budget": ratio(s, n),
        "input_all_per_correct": ratio(i, s),
        "output_all_per_correct": ratio(o, s),
        "all_tokens_per_correct": ratio(i + o, s),
        "input_success_only": ratio(sum(r["input"] for r in success), s),
        "output_success_only": ratio(sum(r["output"] for r in success), s),
        "success_only_tokens": ratio(sum(r["input"] + r["output"] for r in success), s),
        "mean_attempts": ratio(sum(r["n"] for r in rows), n),
        "spec_fraction_no_discount": ratio(spec, i + o),
        "observed_cached_fraction_input": ratio(cached, i) if cached is not None else None,
        "spec_fraction_uncached_min": maybe("uncached_spec_min"),
        "spec_fraction_uncached_max": maybe("uncached_spec_max"),
    }
    failures = collections.Counter(r["outcome"] for r in rows if not r["ok"])
    for cls in (
        "syntax",
        "type",
        "compile_other",
        "runtime",
        "wrong_output",
        "timeout",
        "output_limit",
        "format",
        "refusal",
        "truncated",
    ):
        result["final_" + cls + "_rate"] = ratio(failures[cls], n)
    return result


def sample_structure(rows):
    levels = {}
    for r in rows:
        cat = levels.setdefault(r["category"], {})
        grp = cat.setdefault(r["group"], {})
        grp.setdefault(r["task"], {}).setdefault(r["rep"], []).append(r)
    # One family with repeated variants is NOT two independent families.
    n_groups = sum(len(x) for x in levels.values())

    def draw(rng):
        out = []
        for groups in levels.values():
            keys = list(groups)
            for k in rng.choices(keys, k=len(keys)):
                for trial in groups[k].values():
                    reps = list(trial)
                    for rep in rng.choices(reps, k=len(reps)):
                        out.extend(trial[rep])
        return out

    return n_groups, draw


def pct(data, p):
    z = (len(data) - 1) * p
    j = int(z)
    return data[j] + (z - j) * (data[min(j + 1, len(data) - 1)] - data[j])


def intervals(rows, fn, nboot, seed):
    center = fn(rows)
    n, draw = sample_structure(rows)
    rng = random.Random(seed)
    samples = {k: [] for k in center}
    if n >= 2:
        for _ in range(nboot):
            values = fn(draw(rng))
            for k, v in values.items():
                if v is not None and math.isfinite(v):
                    samples[k].append(v)
    out = {}
    for k, v in center.items():
        vals = sorted(samples[k])
        ci = (
            [pct(vals, 0.025), pct(vals, 0.975)]
            if len(vals) >= 0.95 * nboot and v is not None
            else None
        )
        method = "paired percentile bootstrap" if ci is not None else "not estimable"
        if ci is not None and vals[0] == vals[-1]:
            if k in ("pass1", "pass_budget") or k.startswith("final_"):
                # An all-pass/zero-failure sample does not imply a population rate of 100%/zero.
                weights = collections.Counter((r["category"], r["group"]) for r in rows)
                radius = math.sqrt(
                    0.5 * math.log(40) * sum((w / len(rows)) ** 2 for w in weights.values())
                )
                ci = [max(0.0, v - radius), min(1.0, v + radius)]
                method = "bounded independent-family Hoeffding interval"
            else:
                ci = None
                method = "degenerate resamples; no uncertainty estimate"
        out[k] = {
            "estimate": v,
            "ci95": ci,
            "method": method,
            "finite_draws": len(vals),
            "independent_families": n,
        }
    return out


def summarize(rows, nboot=2000):
    if nboot < 20:
        raise ValueError("at least 20 bootstrap resamples")
    result = {}
    for model in sorted({r["model"] for r in rows}):
        mr = [r for r in rows if r["model"] == model]
        result[model] = {}
        for cat in ["all", *sorted({r["category"] for r in mr})]:
            pool = [r for r in mr if cat == "all" or r["category"] == cat]
            table = {}
            paired = {}
            for lang in LANGS:
                group = [r for r in pool if r["lang"] == lang]
                table[lang] = {
                    "trials": len(group),
                    "successes": sum(r["ok"] for r in group),
                    "total_input": sum(r["input"] for r in group),
                    "total_output": sum(r["output"] for r in group),
                    "same_grade_changed_diagnostics": sum(
                        len(r.get("diagnostic_variance", [])) for r in group
                    ),
                    "failed_attempt_classes": dict(
                        collections.Counter(x for r in group for x in r["failures"])
                    ),
                    "final_failure_classes": dict(
                        collections.Counter(r["outcome"] for r in group if not r["ok"])
                    ),
                    "metrics": intervals(group, metrics, nboot, "harbor-v1/" + model + "/" + cat),
                }
            for lang in LANGS:
                if lang == "th":
                    continue
                joined = [r for r in pool if r["lang"] in ("th", lang)]

                def difference(rs):
                    a = metrics([r for r in rs if r["lang"] == "th"])
                    b = metrics([r for r in rs if r["lang"] == lang])
                    x, y = a["all_tokens_per_correct"], b["all_tokens_per_correct"]
                    return {
                        "thorn_to_baseline_token_ratio": None
                        if x is None or y is None
                        else ratio(x, y),
                        "pass_rate_difference": a["pass_budget"] - b["pass_budget"],
                    }

                paired[lang] = intervals(joined, difference, nboot, "paired/" + model + "/" + cat)
            result[model][cat] = {"languages": table, "paired_vs_thorn": paired}
    return result


def estimated_api_charges(study, rows):
    # Metered native token classes are observations; multiplying posted Standard rates is an
    # estimate, never a provider receipt or a claim about tax, cash paid or local energy.
    result = {}
    for model in study["config"]["models"]:
        items = [r for r in rows if r["model"] == model["id"]]
        totals = {k: sum(r[k] for r in items) for k in ("input", "cached", "output")}
        rate = {k: decimal.Decimal(str(v)) for k, v in model["usd_per_million"].items()}
        totals["estimated_api_usd"] = str(
            (
                (totals["input"] - totals["cached"]) * rate["input"]
                + totals["cached"] * rate["cached_input"]
                + totals["output"] * rate["output"]
            )
            / 1_000_000
        )
        result[model["id"]] = totals
    return result


def markdown(study, result):
    def label(x):
        return "not estimable" if x is None else f"{x:,.2f}"

    out = [
        f"# Agent evaluation: {study['config']['split']}",
        "",
        f"Language commit: {study['language']}. Corpus: {study['corpus']}.",
        "",
        "Headline cost charges every enrolled trial, including failures. Success-only costs are separate in the JSON. Intervals are paired, category-stratified hierarchical percentile bootstraps, not claims about all future models or programs.",
        "",
    ]
    for model, cats in result.items():
        out.extend(
            [
                "## " + model,
                "",
                "| Language | Correct / enrolled | First try | Within budget | All tokens / correct |",
                "|---|---:|---:|---:|---:|",
            ]
        )
        for lang, table in cats["all"]["languages"].items():
            m = table["metrics"]
            out.append(
                f"| {LANGS[lang]} | {table['successes']} / {table['trials']} | {label(m['pass1']['estimate'])} | {label(m['pass_budget']['estimate'])} | {label(m['all_tokens_per_correct']['estimate'])} |"
            )
        out.extend(["", "Paired ratios (Thorn / baseline; lower favors Thorn):"])
        for lang, v in cats["all"]["paired_vs_thorn"].items():
            z = v["thorn_to_baseline_token_ratio"]
            ci = z["ci95"]
            direction = (
                "insufficient evidence"
                if not ci or ci[0] <= 1 <= ci[1]
                else "lower cost for Thorn"
                if ci[1] < 1
                else "higher cost for Thorn"
            )
            out.append(
                f"- {LANGS[lang]}: {label(z['estimate'])}, 95% CI {('[' + label(ci[0]) + ', ' + label(ci[1]) + ']') if ci else 'not estimable'}; {direction}."
            )
        out.append("")
    out.append(
        "Machine-readable results give categories, cache attribution bounds, native input/output, attempts, class counts, and intervals. No cached token or reasoning token was added twice. Inspect raw private transcripts before any publication."
    )
    return "\n".join(out) + "\n"


def main():
    p = argparse.ArgumentParser()
    p.add_argument("run", type=Path)
    p.add_argument("--corpus", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--config-sha256", required=True)
    p.add_argument("--attestations", type=Path, required=True)
    p.add_argument(
        "--judge-connection",
        type=Path,
        required=True,
        help="independent replay on a separate disposable judge; no inference calls",
    )
    args = p.parse_args()
    header = json.loads((args.run / "study.json").read_bytes())
    if sha(canonical(header["config"])) != args.config_sha256:
        raise ValueError("run differs from independently frozen enrollment digest")
    expected = {
        m["id"]: sha((args.attestations / (m["id"] + ".json")).read_bytes())
        for m in header["config"]["models"]
        if m["kind"] in LOCAL_KINDS
    }
    if expected != header["local_attestations"]:
        raise ValueError("serving attestations changed")
    judge = RemoteJudge(header["config"]["judge_image"], args.judge_connection)
    study, rows = read(args.run, Corpus(args.corpus, MARK), judge)
    result = summarize(rows)
    charges = estimated_api_charges(study, rows)
    changes = [
        {k: r[k] for k in ("task", "lang", "model", "rep", "diagnostic_variance")}
        for r in rows
        if r["diagnostic_variance"]
    ]
    args.out.mkdir(parents=True, exist_ok=False)
    (args.out / "regrade-variance.json").write_text(json.dumps(changes, indent=2) + "\n", "utf-8")
    (args.out / "metering.json").write_text(
        json.dumps(
            {
                "observed_native_tokens_and_estimated_standard_api_cost": charges,
                "excludes": "host costs, electricity and tax; not a provider invoice",
            },
            indent=2,
        )
        + "\n",
        "utf-8",
    )
    (args.out / "summary.json").write_text(
        json.dumps(result, indent=2, allow_nan=False) + "\n", "utf-8"
    )
    (args.out / "agent-eval.md").write_text(markdown(study, result), "utf-8")


if __name__ == "__main__":
    main()
