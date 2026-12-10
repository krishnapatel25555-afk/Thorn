"""Offline protocol regressions. Fixtures below are invented wiring checks, NOT evaluation data."""

import copy
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from adapters import Model, parse_usage
from experiment import (
    BASE,
    Corpus,
    PublicTask,
    LANGS,
    InfraError,
    canonical,
    exercise,
    extract,
    messages,
    schedule,
    sha,
)
from judge import Judge, args, normalize, outputs_match
from report import row_from_events, metrics, intervals
from run import BASE as REVISION, quote, validate

DOC = "native-study-fixture"
TASK = PublicTask(
    "synthetic",
    "synthetic",
    "synthetic",
    "Echo the provided text.",
    (("visible\n", "visible\n"),),
    None,
)
SECRET = "held-back-case-not-a-model-input"


def modeled_response(seq, text, lang="th", cached=4):
    return {
        "text": text,
        "model": "test",
        "response_id": "r" + str(seq),
        "finish": "stop",
        "usage": {"input": 15, "output": 7, "cached_input": cached, "reasoning_output": 2},
        "native_input_count": 15,
        "spec_marginal": 3 if lang == "th" else 0,
    }


class Scripted:
    def __init__(self, texts):
        self.texts = iter(texts)
        self.i = 0
        self.messages = []

    def complete(self, msg):
        self.messages.append(copy.deepcopy(msg))
        self.i += 1
        return modeled_response(self.i, next(self.texts))


class FakeJudge:
    def __init__(self):
        self.inputs = []

    def check(self, lang, source, inp, want):
        self.inputs.append(inp)
        if source == "bad\n":
            return "syntax", "Test-only fake syntax diagnostic"
        if source == "only-visible\n" and inp == SECRET:
            return "wrong_output", "private fixture failed: " + SECRET
        if source == "runtime\n":
            return "runtime", "Test-only fixture error."
        return "pass", ""


def wire(candidates, tries=3):
    adapter = Scripted(candidates)
    judge = FakeJudge()
    events = [
        {
            "event": "start",
            "cell": ["synthetic", "th", "f", 0],
            "category": "synthetic",
            "group": "synthetic",
        }
    ]
    exercise(
        task=TASK,
        lang="th",
        spec=DOC,
        adapter=adapter,
        judge=judge,
        hidden=lambda: [(SECRET, SECRET)],
        attempts=tries,
        log=lambda e, r: events.append({"event": e, **copy.deepcopy(r)}),
    )
    return adapter, judge, events


def config():
    ms = []
    for j in range(3):
        local = j > 0
        x = {
            "id": "arm" + str(j),
            "model": "gpt-5.4-2026-03-05" if not local else "local" + str(j),
            "kind": "vllm" if local else "responses",
            "sampling": {"temperature": 0.4},
            "usd_per_million": {
                "input": "0" if local else "2.50",
                "cached_input": "0" if local else "0.25",
                "output": "0" if local else "15.00",
            },
            "count_endpoint_usd": 0,
        }
        if local:
            x.update(
                {
                    "base_url": "http://127.0.0.1:8000/v1",
                    "revision": "a" * 40,
                    "tokenizer_revision": "b" * 40,
                    "weight_manifest_sha256": str(j) * 64,
                    "engine_sha256": "c" * 64,
                }
            )
        if j == 2:
            x.update(kind="llamacpp", template_sha256=sha(b"toy-template"))
        ms.append(x)
    return {
        "models": ms,
        "params": {
            "attempts": 3,
            "repeats": 3,
            "max_input": 32768,
            "max_output": 8192,
            "seed": 82713,
        },
        "split": "dev",
        "language_revision": REVISION,
        "pricing_as_of": "synthetic",
        "pricing_source": "synthetic-only",
    }


def native(ms):
    return 10 + len(ms[0]["content"]) - len(BASE)


def fake_transport(path, body):
    if path == "/props":
        return {
            "model_alias": "local2",
            "total_slots": 1,
            "chat_template": "toy-template",
            "default_generation_settings": {"n_ctx": 131072},
        }
    msgs = body.get("messages", body.get("input", []))
    n = native(msgs)
    model = body["model"]
    if path == "/tokenize":
        return {"count": n, "max_model_len": 131072}
    if path in ("/responses/input_tokens", "/chat/completions/input_tokens"):
        return {"input_tokens": n}
    if path == "/responses":
        return {
            "id": "native-a",
            "status": "completed",
            "service_tier": "default",
            "model": model,
            "output": [
                {"type": "message", "content": [{"type": "output_text", "text": "correct"}]}
            ],
            "usage": {
                "input_tokens": n,
                "output_tokens": 3,
                "total_tokens": n + 3,
                "input_tokens_details": {"cached_tokens": 4},
                "output_tokens_details": {"reasoning_tokens": 1},
            },
        }
    return {
        "id": "native-b",
        "model": model,
        "choices": [
            {
                "finish_reason": "stop",
                "message": {"content": "correct", "reasoning_content": "DO-NOT-LOG"},
            }
        ],
        "usage": {
            "prompt_tokens": n,
            "completion_tokens": 3,
            "total_tokens": n + 3,
            "prompt_tokens_details": {"cached_tokens": 0},
        },
    }


class ProtoTests(unittest.TestCase):
    def test_retry_and_first_correct_accounting(self):
        model, judge, es = wire(["bad", "correct"])
        r = row_from_events(es, es[0]["cell"], "test", 3)
        self.assertEqual(
            [r[k] for k in ("input", "output", "cached", "n", "first", "ok")],
            [30, 14, 8, 2, False, True],
        )
        self.assertIn("syntax error", model.messages[1][-1]["content"])
        self.assertNotIn("fake", model.messages[1][-1]["content"])
        self.assertNotIn(SECRET, repr(es))
        self.assertEqual(judge.inputs, ["visible\n", "visible\n", SECRET])

    def test_hidden_failure_never_reenters_model(self):
        model, _, es = wire(["only-visible"])
        self.assertEqual(model.i, 1)
        self.assertFalse(es[-1]["ok"])
        self.assertNotIn(SECRET, repr(es))

    def test_attempt_cap_no_hidden_evaluation(self):
        model, j, es = wire(["bad"] * 3)
        self.assertEqual(model.i, 3)
        self.assertNotIn(SECRET, j.inputs)
        self.assertEqual(es[-1]["stage"], "visible")

    def test_format_visible_prompt(self):
        self.assertIsNone(extract("\0"))
        self.assertIsNone(extract("\x60\x60\x60py\nx"))
        self.assertEqual(extract("\x60\x60\x60py\nx\n\x60\x60\x60"), "x\n")
        for key in LANGS:
            self.assertEqual(DOC in str(messages(TASK, key, DOC)), key == "th")

    def test_native_meter_and_dual_count_both_providers(self):
        for x in config()["models"][:2]:
            audit = []
            model = Model(
                x,
                {"max_input": 5000, "max_output": 64},
                transport=fake_transport,
                audit=lambda e, v: audit.append((e, v)),
            )
            r = model.complete(messages(TASK, "th", DOC))
            self.assertEqual(r["usage"]["output"], 3)
            self.assertGreater(r["spec_marginal"], 0)
            self.assertEqual(len(audit), 6)
            self.assertNotIn("DO-NOT-LOG", repr(audit))

    def test_responses_phases_and_legacy_pricing_are_fail_closed(self):
        from adapters import decode
        from experiment import retry_prompt

        c = config()
        cfg = c["models"][0]
        p = c["params"]
        ms = messages(TASK, "py", DOC)
        raw = fake_transport("/responses", {"model": cfg["model"], "input": ms})
        raw["output"][0]["phase"] = "final_answer"
        raw["output"].insert(
            0,
            {
                "type": "message",
                "role": "assistant",
                "phase": "commentary",
                "content": [{"type": "output_text", "text": "thinking aloud"}],
            },
        )
        ans = decode(cfg, p, raw, native(ms), 0)
        self.assertEqual((ans["text"], ans["usage"]["output"]), ("correct", 3))
        self.assertEqual(
            [x.get("phase") for x in retry_prompt(ms, ans, "error")[2:4]],
            ["commentary", "final_answer"],
        )
        for bad in ({"service_tier": "priority"}, {"output": [*raw["output"], raw["output"][-1]]}):
            with self.assertRaises(InfraError):
                decode(cfg, p, {**raw, **bad}, native(ms), 0)
        raw["usage"]["input_tokens_details"]["cache_write_tokens"] = 1
        with self.assertRaises(InfraError):
            decode(cfg, p, raw, native(ms), 0)
        for bad in (
            {"model": "gpt-unknown-2026-11-01"},
            {"usd_per_million": {"input": "0.01", "cached_input": "0.01", "output": "0.01"}},
        ):
            with self.assertRaises(ValueError):
                validate({**c, "models": [{**cfg, **bad}, *c["models"][1:]]})

    def test_jsonl_unicode_and_credentials_scope(self):
        from experiment import jsonl
        from judge import docker_env
        from judge_worker import dispatch
        import json

        with tempfile.TemporaryDirectory() as t:
            path = Path(t) / "x.jsonl"
            obj = {"s": "code\\nline\u2028x\u0085y"}
            path.write_bytes((json.dumps(obj, ensure_ascii=False) + "\n").encode())
            self.assertEqual(jsonl(path), [obj])
            path.write_bytes(b'{"x":1}')
            with self.assertRaises(ValueError):
                jsonl(path)
        with patch.dict(
            os.environ, {"OPENAI_API_KEY": "invented-only", "DOCKER_CONTEXT": "invented"}
        ):
            self.assertFalse(set(docker_env()) & {"OPENAI_API_KEY", "DOCKER_CONTEXT"})

        class Stub:
            image = "fake"

            def job(self, doc):
                return doc

        with self.assertRaises(ValueError):
            dispatch(
                Stub(),
                {
                    "image": "fake",
                    "job": {"language": "py", "source": "print(5)", "stdin": "", "expected": "no"},
                },
            )

    def test_encoded_job_bounds_and_model_sampling(self):
        from judge import encode_job
        from run import validate
        import json

        p = {"language": "py", "source": "é" * 65536, "stdin": "é" * 65536}
        self.assertEqual(json.loads(encode_job(p)), p)
        with self.assertRaisesRegex(InfraError, "full wire limit"):
            encode_job({"language": "py", "source": "\x01" * 131072, "stdin": "\x01" * 131072})
        for s in [
            {"reasoning": {"effort": "low"}, "temperature": 0.4},
            {"reasoning": {"effort": "minimal"}},
        ]:
            c = config()
            c["models"][0]["sampling"] = s
            with self.assertRaisesRegex(ValueError, "sampling controls"):
                validate(c)
        c = config()
        c["models"][0]["sampling"] = {"reasoning": {"effort": "low"}}
        validate(c)

    def test_nondeterministic_wrong_output_is_reported_not_reprompted(self):
        from experiment import visible_feedback
        from report import compare_regrade

        recorded = {
            "event": "visible",
            "attempt": 1,
            "status": "wrong_output",
            "example": 1,
            "feedback": visible_feedback("wrong_output", 1),
            "diagnostic": "got clock sample A",
        }
        replay = {**recorded, "diagnostic": "got clock sample B"}
        flags = compare_regrade([recorded], [replay])
        self.assertEqual(len(flags), 1)
        self.assertNotEqual(flags[0]["recorded_sha256"], flags[0]["regraded_sha256"])
        for invalid in ({**replay, "status": "pass"}, {**replay, "feedback": "arbitrary text"}):
            with self.assertRaisesRegex(ValueError, "regrade disagrees"):
                compare_regrade([recorded], [invalid])

    def test_llama_backend_requires_native_context_template_and_nonzero_reference(self):
        cfg = config()["models"][2]
        p = {"max_input": 600, "max_output": 128}
        result = Model(cfg, p, fake_transport).complete(messages(TASK, "th", DOC))
        self.assertEqual(result["usage"]["cached_input"], 0)
        for altered in (
            {"chat_template": "different"},
            {"total_slots": 2},
            {"default_generation_settings": {"n_ctx": 700}},
        ):

            def t(path, body):
                raw = fake_transport(path, body)
                return {**raw, **altered} if path == "/props" else raw

            with self.assertRaises(InfraError):
                Model(cfg, p, t).complete(messages(TASK, "th", DOC))

        def ignored(path, body):
            r = fake_transport(path, body)
            if path.endswith("/input_tokens"):
                r["input_tokens"] = 10
            return r

        with self.assertRaisesRegex(InfraError, "paired native spec count"):
            Model(cfg, p, ignored).complete(messages(TASK, "th", DOC))

    def test_missing_cache_is_null_not_zero(self):
        for raw in ({"prompt_tokens": 7, "completion_tokens": 5, "total_tokens": 12},):
            self.assertIsNone(parse_usage(raw, "vllm")["cached_input"])
            for change in (
                {"total_tokens": 22},
                {"prompt_tokens": False},
                {"prompt_tokens_details": {"cached_tokens": 11}},
            ):
                with self.assertRaises(InfraError):
                    parse_usage({**raw, **change}, "vllm")

    def test_drift_or_unreported_usage_aborts(self):
        x = config()["models"][0]
        for bad in ("model", "usage"):

            def trans(path, body):
                obj = fake_transport(path, body)
                if path == "/responses":
                    obj[bad] = None
                return obj

            with self.assertRaises(InfraError):
                Model(x, {"max_input": 999, "max_output": 200}, trans).complete(
                    messages(TASK, "th", DOC)
                )

    def test_max_input_never_sends_completion(self):
        called = []

        def t(path, body):
            called.append(path)
            return fake_transport(path, body)

        with self.assertRaises(InfraError):
            Model(config()["models"][0], {"max_input": 1, "max_output": 100}, t).complete(
                messages(TASK, "py", "")
            )
        self.assertEqual(called, ["/responses/input_tokens"])

    def test_failure_charged_uncached_bounds_and_undefined_denominator(self):
        a = row_from_events(wire(["bad", "correct"])[2], ["synthetic", "th", "f", 0], "test", 3)
        b = row_from_events(wire(["only-visible"])[2], ["synthetic", "th", "f", 0], "test", 3)
        m = metrics([a, b])
        self.assertEqual(m["all_tokens_per_correct"], 66)
        self.assertEqual(m["success_only_tokens"], 44)
        self.assertEqual(m["pass_budget"], 0.5)
        self.assertIsNone(metrics([b])["all_tokens_per_correct"])
        self.assertLessEqual(m["spec_fraction_uncached_min"], m["spec_fraction_uncached_max"])
        b["cached"] = None
        self.assertIsNone(metrics([a, b])["observed_cached_fraction_input"])

    def test_no_spurious_precision_for_single_legacy_family(self):
        r = row_from_events(wire(["correct"])[2], ["synthetic", "th", "f", 0], "test", 3)
        vals = intervals([r], metrics, 25, 2)
        self.assertIsNone(vals["pass_budget"]["ci95"])
        s = {**r, "group": "other", "task": "other"}
        self.assertEqual(intervals([r, s], metrics, 25, 9), intervals([r, s], metrics, 25, 9))

    def test_incomplete_or_stale_stop_is_not_failure(self):
        es = wire(["correct"])[2]
        for invalid in (es[:-1], es[:-1] + [{**es[-1], "attempt": 2}]):
            with self.assertRaises(ValueError):
                row_from_events(invalid, es[0]["cell"], "test", 3)

    def test_estimate_and_preregistered_grid(self):
        class C:
            rows = {"a": {"split": "dev"}, "b": {"split": "confirmation"}}

        c = config()
        cells, q = quote(c, C())
        self.assertEqual(len(cells), 45)
        self.assertEqual(q["models"]["arm0"]["generation_calls"], [15, 45])
        self.assertEqual(len(set(cells)), len(cells))
        self.assertEqual(cells, quote(c, C())[0])
        self.assertNotEqual(cells, schedule(C(), "dev", ["arm0", "arm1", "arm2"], 3, 28))
        c["models"][0]["sampling"]["model"] = "override"
        with self.assertRaises(ValueError):
            validate(c)

    def test_sealed_corpus_consistency(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d)
            txt = {
                "t": "visible spec",
                "v.in": "visible\n",
                "v.out": "visible\n",
                "h.in": "test\n",
                "h.out": "hidden\n",
            }
            for k, s in txt.items():
                (p / k).write_bytes(s.encode())
            man = {
                "schema": 1,
                "tasks": [
                    {
                        "id": "a",
                        "category": "tiny",
                        "group": "t",
                        "split": "dev",
                        "task": "t",
                        "examples": ["v"],
                        "hidden": ["h"],
                    }
                ],
                "sha256": {k: sha(v.encode()) for k, v in txt.items()},
            }
            b = canonical(man)
            (p / "manifest.json").write_bytes(b)
            c = Corpus(p, sha(b))
            self.assertNotIn("hidden", repr(c.public("a", "py")))
            (p / "v.in").write_bytes(b"tampered")
            with self.assertRaises(ValueError):
                c.public("a", "py")

    def test_sandbox_fail_closed_and_no_secret_or_host_mount(self):
        image = "sha256:" + "a" * 64
        argv = args(image, "owned")
        self.assertIn("--network=none", argv)
        self.assertIn("--read-only", argv)
        self.assertIn("--cap-drop=ALL", argv)
        self.assertFalse(
            any(
                "docker.sock" in x or "--privileged" in x or x.startswith("--volume") for x in argv
            )
        )
        with patch.dict(os.environ, {"THORN_DISPOSABLE_JUDGE": "0"}):
            with self.assertRaises(InfraError):
                Judge(image)
        with self.assertRaises(ValueError):
            Judge("mutable:latest")

    def test_normalization_strict_decode(self):
        self.assertEqual(normalize(b"a \r\nb\n"), "a \nb\n")
        with self.assertRaises(UnicodeError):
            normalize(b"\xff")
        self.assertTrue(outputs_match("ok", "ok\n"))
        for actual, expected in [("", "\n"), ("a\n", "a\n\n"), ("a\n", "a \n"), ("a\n\n", "a\n")]:
            self.assertFalse(outputs_match(actual, expected))

    def test_improper_configuration(self):
        c = config()
        c["split"] = "confirmation"
        with self.assertRaises(ValueError):
            validate(c)
        x = config()["models"][1]
        x["base_url"] = "https://example.com/v1"
        with self.assertRaises(ValueError):
            Model(x, {}, fake_transport)


if __name__ == "__main__":
    unittest.main()
