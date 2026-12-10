"""No tools, agent wrapper, previous response ID, invisible retries or inferred token usage."""

from __future__ import annotations
import copy
import json
import os
import urllib.error
import urllib.request
import uuid
from urllib.parse import urlsplit
from experiment import BASE, InfraError, UncertainRequest, nonneg, canonical, sha


def parse_usage(raw, kind):
    if not isinstance(raw, dict):
        raise InfraError("missing native token usage")
    if kind == "responses":
        i, o = raw.get("input_tokens"), raw.get("output_tokens")
        c = (raw.get("input_tokens_details") or {}).get("cached_tokens")
        r = (raw.get("output_tokens_details") or {}).get("reasoning_tokens")
    else:
        i, o = raw.get("prompt_tokens"), raw.get("completion_tokens")
        c = (raw.get("prompt_tokens_details") or {}).get("cached_tokens")
        r = (raw.get("completion_tokens_details") or {}).get("reasoning_tokens")
    if not nonneg(i) or not nonneg(o) or i == 0:
        raise InfraError("invalid native input/output token counters")
    if raw.get("total_tokens") != i + o:
        raise InfraError("native totals disagree")
    if c is not None and (not nonneg(c) or c > i):
        raise InfraError("invalid native cache subset")
    if r is not None and (not nonneg(r) or r > o):
        raise InfraError("invalid native reasoning subset")
    return {"input": i, "output": o, "cached_input": c, "reasoning_output": r}


LOCAL_KINDS = {"vllm", "llamacpp"}


def check_llama_props(cfg, p, props):
    settings = props.get("default_generation_settings") or {}
    n = settings.get("n_ctx")
    if (
        props.get("model_alias") != cfg["model"]
        or props.get("total_slots") != 1
        or not nonneg(n)
        or n < p["max_input"] + p["max_output"]
        or not isinstance(props.get("chat_template"), str)
        or not props["chat_template"]
        or sha(props["chat_template"].encode()) != cfg["template_sha256"]
    ):
        raise InfraError("llama.cpp actual model/template/slot context differs from enrollment")


def count_request(cfg, ms):
    if cfg["kind"] == "llamacpp":
        return "/chat/completions/input_tokens", {"model": cfg["model"], "messages": ms}
    if cfg["kind"] == "responses":
        reasoning = cfg["sampling"].get("reasoning")
        return "/responses/input_tokens", {
            "model": cfg["model"],
            "input": ms,
            **({"reasoning": reasoning} if reasoning else {}),
        }
    return "/tokenize", {"model": cfg["model"], "messages": ms, "add_generation_prompt": True}


def generation_request(cfg, p, ms):
    if cfg["kind"] == "responses":
        return "/responses", {
            "model": cfg["model"],
            "input": ms,
            "max_output_tokens": p["max_output"],
            "store": False,
            "service_tier": "default",
            "prompt_cache_retention": "in_memory",
            **cfg["sampling"],
        }
    return "/chat/completions", {
        "model": cfg["model"],
        "messages": ms,
        "max_tokens": p["max_output"],
        "n": 1,
        "stream": False,
        **cfg["sampling"],
    }


def decode(cfg, params, resp, predicted, marginal):
    kind = cfg["kind"]
    if kind == "responses":
        if resp.get("service_tier") != "default":
            raise UncertainRequest("returned service tier differs from enrolled Standard")
        if resp.get("status") not in ("completed", "incomplete"):
            raise UncertainRequest("frontier did not complete normally")
        history = []
        final = []
        refused = False
        phased = False
        for item in resp.get("output", []):
            if item.get("type") == "reasoning":
                continue
            if item.get("type") != "message" or item.get("role", "assistant") != "assistant":
                raise UncertainRequest("unexpected non-text response item")
            phase = item.get("phase")
            if phase not in (None, "final_answer", "commentary"):
                raise UncertainRequest("unknown Responses phase")
            phased |= phase is not None
            pieces = []
            for v in item["content"]:
                if v["type"] == "output_text" and isinstance(v.get("text"), str):
                    pieces.append(v["text"])
                elif v["type"] == "refusal" and isinstance(v.get("refusal"), str):
                    pieces.append(v["refusal"])
                    if phase != "commentary":
                        refused = True
                else:
                    raise UncertainRequest("unknown message content type")
            content = "".join(pieces)
            history.append(
                {"role": "assistant", "content": content, **({"phase": phase} if phase else {})}
            )
            if phase != "commentary":
                final.append(content)
        if phased and any("phase" not in v for v in history) or len(final) > 1:
            raise UncertainRequest("ambiguous final answer")
        source = final[0] if final and not refused else ""
        reason = (resp.get("incomplete_details") or {}).get("reason")
        finish = (
            "length"
            if reason == "max_output_tokens"
            else "refusal"
            if refused or not source or reason
            else "stop"
        )
        if resp["status"] == "incomplete" and not reason:
            raise UncertainRequest("incomplete response lacks a reason")
    else:
        choices = resp.get("choices", [])
        if len(choices) != 1:
            raise UncertainRequest("expected a single completion")
        finish = choices[0].get("finish_reason")
        source = choices[0].get("message", {}).get("content") or ""
        history = [{"role": "assistant", "content": source}]
        if finish not in ("stop", "length", "content_filter"):
            raise UncertainRequest("unknown local finish reason")
    if resp.get("model") != cfg["model"] or not isinstance(resp.get("id"), str) or not resp["id"]:
        raise UncertainRequest("returned model or response ID does not match enrollment")
    use = parse_usage(resp.get("usage"), kind)
    if use["cached_input"] is None:
        raise UncertainRequest("native cached input is required, including explicit zero")
    if (
        not (0 < predicted <= params["max_input"])
        or use["input"] != predicted
        or use["output"] > params["max_output"]
    ):
        raise UncertainRequest("actual usage differs from native input count or caps")
    if (
        kind == "responses"
        and (resp["usage"].get("input_tokens_details") or {}).get("cache_write_tokens", 0) != 0
    ):
        raise UncertainRequest("unpriced cache-write usage in pre-5.6 pricing profile")
    if not isinstance(source, str):
        raise UncertainRequest("unexpected content shape")
    return {
        "text": source,
        "assistant_history": history,
        "finish": finish,
        "model": resp["model"],
        "response_id": resp["id"],
        "usage": use,
        "native_usage": resp["usage"],
        "spec_marginal": marginal,
        "native_input_count": predicted,
        "settings": cfg["sampling"],
        "fingerprint": resp.get("system_fingerprint"),
    }


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *_):
        return None


class Model:
    def __init__(self, config, params, transport=None, audit=None):
        self.cfg = config
        self.p = params
        self.transport = transport or self._send
        self.audit = audit
        self.kind = config["kind"]
        self.id = config["model"]
        if self.kind not in {"responses", *LOCAL_KINDS}:
            raise ValueError("unsupported provider")
        self.url = (
            "https://api.openai.com/v1"
            if self.kind == "responses"
            else config["base_url"].rstrip("/")
        )
        u = urlsplit(self.url)
        if self.kind in LOCAL_KINDS and (
            u.scheme != "http"
            or u.hostname not in ("127.0.0.1", "localhost", "::1")
            or u.username
            or u.password
            or u.query
            or u.fragment
            or u.path != "/v1"
        ):
            raise ValueError("local model server must use a dedicated loopback /v1 endpoint")

    def _send(self, path, payload):
        headers = {"Content-Type": "application/json", "X-Client-Request-Id": self.client_id}
        if self.kind == "responses":
            key = os.environ.get("OPENAI_API_KEY")
            if not key:
                raise InfraError("OPENAI_API_KEY not supplied")
            headers["Authorization"] = "Bearer " + key
        req = urllib.request.Request(
            (self.url.removesuffix("/v1") if path in ("/tokenize", "/props") else self.url) + path,
            data=json.dumps(payload).encode() if payload is not None else None,
            headers=headers,
        )
        try:
            # Avoid inherited HTTP proxies, redirects and retries; never log headers or exception bodies.
            with urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect).open(
                req, timeout=180
            ) as response:
                self.server_id = response.headers.get("x-request-id")
                raw = response.read(4 * 1024 * 1024 + 1)
        except urllib.error.HTTPError as ex:
            raise UncertainRequest(
                "provider returned HTTP " + str(ex.code) + "; no automatic retry"
            ) from None
        except OSError:
            raise UncertainRequest(
                "provider transport failed; do not retry an ambiguously billed request"
            ) from None
        if len(raw) > 4 * 1024 * 1024:
            raise UncertainRequest("provider reply exceeds 4 MiB")
        try:
            return json.loads(raw)
        except (ValueError, UnicodeError):
            raise UncertainRequest("invalid provider JSON") from None

    def exchange(self, path, payload):
        self.client_id = str(uuid.uuid4())
        self.server_id = None
        if self.audit:
            self.audit(
                "http_request",
                {"endpoint": path, "client_request_id": self.client_id, "body": payload},
            )
        original = self.transport(path, payload)
        if self.audit:

            def scrub(v):
                if isinstance(v, list):
                    return [scrub(x) for x in v]
                if not isinstance(v, dict):
                    return v
                if v.get("type") == "reasoning":
                    return {k: v[k] for k in ("id", "type", "status") if k in v}
                return {
                    k: scrub(x)
                    for k, x in v.items()
                    if k
                    not in (
                        "reasoning_content",
                        "reasoning",
                        "encrypted_content",
                        "reasoning_text",
                        "obfuscation",
                        "tokens",
                        "token_strs",
                    )
                }

            self.audit(
                "http_response",
                {
                    "endpoint": path,
                    "client_request_id": self.client_id,
                    "server_request_id": self.server_id,
                    "body_sha256": sha(canonical(original)),
                    "evidence_sha256": sha(canonical(scrub(original))),
                    "body": scrub(original),
                },
            )
        return original

    def count(self, ms):
        path, body = count_request(self.cfg, ms)
        d = self.exchange(path, body)
        n = d.get("count" if self.kind == "vllm" else "input_tokens")
        if not nonneg(n) or not n:
            raise InfraError("native count endpoint did not supply a positive count")
        if self.kind == "vllm":
            if (
                not nonneg(d.get("max_model_len"))
                or d["max_model_len"] < self.p["max_input"] + self.p["max_output"]
            ):
                raise InfraError(
                    "live vLLM context cannot admit the full common input and output reservation"
                )
        return n

    def complete(self, ms):
        if self.kind == "llamacpp":
            check_llama_props(self.cfg, self.p, self.exchange("/props", None))
        predicted = self.count(ms)
        if predicted > self.p["max_input"]:
            raise InfraError("input cap reached before generation; no paid request sent")
        marginal = 0
        if ms[0]["content"] != BASE:
            stripped = copy.deepcopy(ms)
            stripped[0]["content"] = BASE
            marginal = predicted - self.count(stripped)
            if not 0 < marginal <= predicted:
                raise InfraError("invalid paired native spec count")
        path, body = generation_request(self.cfg, self.p, ms)
        resp = self.exchange(path, body)
        return decode(self.cfg, self.p, resp, predicted, marginal)
