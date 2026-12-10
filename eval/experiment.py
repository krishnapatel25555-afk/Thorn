"""Shared protocol. Model-facing prompts have no path to the hidden fixture objects."""

from __future__ import annotations
import hashlib
import json
import random
import re
from dataclasses import dataclass
from pathlib import Path

LANGS = {
    "th": "Thorn v0",
    "py": "Python 3",
    "js": "JavaScript (Node.js)",
    "rs": "Rust",
    "cpp": "C++17",
}
PROTOCOL = "thorn-agent-eval-v2"
BASE = "Write a complete runnable, single-file program in the requested language. Use the standard library only. Read stdin and write stdout. Return only full source, not an explanation or patch. You cannot access files, tools, or hidden tests."


def sha(data):
    return hashlib.sha256(data).hexdigest()


def canonical(x):
    return json.dumps(x, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def jsonl(path):
    # U+0085 and U+2028 are ordinary characters inside JSON strings, not record boundaries.
    parts = path.read_bytes().split(b"\n")
    if parts.pop() != b"" or not parts or any(not line for line in parts):
        raise ValueError("incomplete or malformed LF-delimited transcript")
    return [json.loads(line) for line in parts]


def retry_prompt(prompt, answer, feedback):
    # Only assistant-visible text, never private reasoning or hidden verdicts, is replayed.
    history = answer.get("assistant_history", [{"role": "assistant", "content": answer["text"]}])
    return [
        *prompt,
        *history,
        {
            "role": "user",
            "content": "Visible example feedback:\n"
            + feedback[:1600]
            + "\nReturn the complete corrected source only.",
        },
    ]


def nonneg(v):
    return type(v) is int and v >= 0


@dataclass(frozen=True)
class PublicTask:
    task_id: str
    category: str
    group: str
    spec: str
    examples: tuple[tuple[str, str], ...]
    starter: str | None


class Corpus:
    def __init__(self, root, expected):
        self.root = Path(root).resolve()
        raw = (self.root / "manifest.json").read_bytes()
        if not re.fullmatch("[0-9a-f]{64}", expected) or sha(raw) != expected:
            raise ValueError("corpus commitment differs")
        self.hash = expected
        self.m = json.loads(raw)
        self.rows = {}
        if self.m.get("schema") != 1:
            raise ValueError("unsupported corpus schema")
        refs = set()
        groups = {}
        for row in self.m["tasks"]:
            k = row["id"]
            if (
                not re.fullmatch(r"[a-z0-9][a-z0-9-]*", k)
                or k in self.rows
                or row["split"] not in ("dev", "confirmation")
            ):
                raise ValueError("invalid task identity")
            if groups.setdefault(row["group"], row["split"]) != row["split"]:
                raise ValueError("task family crosses splits")
            self.rows[k] = row
            refs.add(row["task"])
            vis, hid = row["examples"], row["hidden"]
            if not vis or not hid or len(set(vis + hid)) != len(vis + hid):
                raise ValueError("empty or overlapping fixtures")
            for stub in vis + hid:
                refs.update([stub + ".in", stub + ".out"])
            if "starters" in row:
                if set(row["starters"]) != set(LANGS):
                    raise ValueError("missing maintenance language")
                refs.update(row["starters"].values())
        if not self.rows or refs != set(self.m["sha256"]):
            raise ValueError("manifest must hash precisely all referenced files")
        if any(self._content(path) is None for path in refs):
            raise ValueError("missing file")

    def _content(self, name):
        p = (self.root / name).resolve()
        if not p.is_relative_to(self.root) or Path(name).is_absolute():
            raise ValueError("path outside the corpus")
        data = p.read_bytes()
        if sha(data) != self.m["sha256"][name]:
            raise ValueError("fixture changed: " + name)
        return data.decode("utf-8")

    def public(self, k, lang):
        r = self.rows[k]
        return PublicTask(
            k,
            r["category"],
            r["group"],
            self._content(r["task"]),
            tuple((self._content(v + ".in"), self._content(v + ".out")) for v in r["examples"]),
            self._content(r["starters"][lang]) if "starters" in r else None,
        )

    def hidden(self, k):
        for stub in self.rows[k]["hidden"]:
            yield self._content(stub + ".in"), self._content(stub + ".out")


def messages(task, lang, spec):
    teach = "\n\nLanguage reference:\n" + spec if lang == "th" else ""
    prompt = f"Language: {LANGS[lang]}\n\n{task.spec}"
    if task.starter is not None:
        prompt += "\nLegacy source (modify it; preserve all other behavior):\n" + task.starter
    for i, (inp, out) in enumerate(task.examples, 1):
        prompt += f"\nVisible example {i}, stdin:\n{inp}\nExpected stdout:\n{out}"
    return [{"role": "system", "content": BASE + teach}, {"role": "user", "content": prompt}]


def extract(source):
    if not isinstance(source, str) or not source.strip():
        return None
    s = source.strip("\r\n")
    if s.startswith("\x60\x60\x60"):
        m = re.fullmatch(r"\x60{3}[A-Za-z0-9+#.-]*[ \t]*\r?\n(.*)\r?\n\x60{3}", s, flags=re.S)
        if not m:
            return None
        s = m[1]
    if "\x00" in s or len(s.encode()) > 131072:
        return None
    return s + "\n"


def schedule(corpus, split, models, repeats, seed):
    if (
        split not in ("dev", "confirmation")
        or not 1 <= repeats <= 20
        or not models
        or len(set(models)) != len(models)
    ):
        raise ValueError("invalid experiment design")
    cells = [
        (key, lang, model, rep)
        for key, r in sorted(corpus.rows.items())
        if r["split"] == split
        for lang in LANGS
        for model in sorted(models)
        for rep in range(repeats)
    ]
    random.Random(seed).shuffle(cells)
    return cells


def code_status(text):
    """Heuristic detail only; never use a host Grader exception as a model failure."""
    t = text.lower()
    if any(
        x in t
        for x in (
            "syntaxerror",
            "syntax error",
            "unexpected token",
            "expected expression",
            "unclosed delimiter",
            "expected one of",
            "expected ':'",
            "parse error",
        )
    ):
        return "syntax"
    if any(
        x in t
        for x in (
            "mismatched types",
            "type mismatch",
            "cannot infer",
            "typeerror",
            "unknown name",
            "not declared",
            "incompatible types",
            "cannot find value",
        )
    ):
        return "type"
    return "compile_other"


class InfraError(RuntimeError):
    pass


class UncertainRequest(InfraError):
    pass


def visible_feedback(status, index):
    feedback = {
        "pass": "",
        "truncated": "The reply reached its output limit.",
        "refusal": "No usable program was returned.",
        "format": "Return one complete source file without prose.",
        "syntax": "The source has a syntax error.",
        "type": "Compilation or checking reported a type/name error.",
        "compile_other": "Compilation failed.",
        "runtime": "The program exited unsuccessfully.",
        "timeout": "The time limit was reached.",
        "output_limit": "Output exceeded its byte limit.",
        "wrong_output": "The output did not match the expected stdout.",
    }
    if status == "pass" or status in ("truncated", "refusal", "format"):
        return feedback[status]
    if not isinstance(index, int) or index < 1:
        raise ValueError("missing visible example index")
    return f"Visible example {index}: " + feedback[status]


def exercise(*, task, lang, spec, adapter, judge, hidden, attempts, log):
    if not 1 <= attempts <= 8:
        raise ValueError("attempt budget out of range")
    prompt = messages(task, lang, spec)
    for a in range(1, attempts + 1):
        log("request", {"attempt": a, "messages": prompt})
        response = adapter.complete(prompt)
        log("response", {"attempt": a, **response})
        src = extract(response["text"])
        index = None
        if response.get("finish") == "length":
            status, detail = (
                "truncated",
                "The reply reached the output limit. Return a complete program.",
            )
        elif response.get("finish") in ("refusal", "content_filter"):
            status, detail = (
                "refusal",
                "No usable program was returned. Provide a complete source file.",
            )
        elif src is None:
            status, detail = "format", "Return one complete source file without prose."
        else:
            status, detail = "pass", ""
            for index, (inp, want) in enumerate(task.examples, 1):
                status, detail = judge.check(lang, src, inp, want)
                if status != "pass":
                    break
        # Raw diagnostics may vary between honest runs. Record them for inspection, but do
        # not let arbitrary candidate stdout become model instructions on a retry.
        feedback = visible_feedback(status, index)
        log(
            "visible",
            {
                "attempt": a,
                "status": status,
                "example": index,
                "feedback": feedback,
                "diagnostic": detail[:1600],
            },
        )
        if status == "pass":
            # No private verdict, count, output, input or diagnostic ever goes back to the model.
            for inp, want in hidden():
                status, _ = judge.check(lang, src, inp, want)
                if status != "pass":
                    break
            log(
                "finish",
                {"attempt": a, "ok": status == "pass", "status": status, "stage": "hidden"},
            )
            return
        if a != attempts:
            prompt = retry_prompt(prompt, response, feedback)
    log("finish", {"attempt": attempts, "ok": False, "status": status, "stage": "visible"})
