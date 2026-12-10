"""Collect the pilot's answers and Claude-native token usage from Claude Code subagent transcripts.

Usage:
    python eval/phase3/collect.py RUN OUT_DIR TRANSCRIPT.jsonl...    (OUT_DIR is eval/phase3 here)

Each trial ran as one subagent. The first instruction in its transcript names the prompt file
(`prompts/v1-02-rpn.md`); every later instruction is the repair turn. For each attempt this writes
OUT_DIR/answers/RUN/MODEL-SPEC-TASK/tryN/ with the program files, taken from the `Write` calls when
the subagent wrote files and otherwise from the code blocks of its reply (a block preceded by
`FILE: name.th` is that file; a lone block is main.th). It also writes OUT_DIR/results/usage-RUN.json:
the tools each attempt called and the native token counts the API reported for it.

Native counts: `read` is how much the context grew across the call that read the prompt: that
call's own output (`read_call_out`, kept in context), the file as shown (with line numbers), and the
instructions Claude Code adds after a subagent's first tool result, which summarize.py subtracts
using a calibration run. `repair_in` is the growth caused by the repair message; `out` is every
output token, thinking included. The subagent's fixed context (system prompt, tool list,
instruction) and the re-reading of context on each call are not task costs; they are reported
apart, as `base` and `calls`.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

PROMPT = re.compile(r"prompts/(v[01])-([\w-]+)\.md")
BLOCK = re.compile(r"```[^\n]*\n(.*?)```", re.S)
FILE_LINE = re.compile(r"FILE:\s*`?([\w.]+\.th)`?\s*$")


def records(path: Path) -> list[dict]:
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]


def attempts(recs: list[dict]) -> list[list[dict]]:
    """Split a transcript at each instruction (a user message with text, not a tool result)."""
    out: list[list[dict]] = []
    for r in recs:
        if r.get("type") == "user" and isinstance(r["message"]["content"], str):
            out.append([])
        if out:
            out[-1].append(r)
    return out


def files_from_reply(text: str) -> dict[str, str]:
    blocks = list(BLOCK.finditer(text))
    if not blocks:
        return {"main.th": text.strip() + "\n"} if text.strip() else {}
    files: dict[str, str] = {}
    for i, b in enumerate(blocks):
        before = text[: b.start()].rstrip().split("\n")[-1]
        m = FILE_LINE.search(before)
        name = m.group(1) if m else ("main.th" if i == 0 else f"extra{i}.th")
        files[name] = b.group(1)
    return files


def attempt_summary(recs: list[dict]) -> dict:
    calls: dict[str, dict] = {}  # message id -> usage and content, in order of first appearance
    tools, writes, text = [], {}, ""
    model = None
    for r in recs:
        if r.get("type") != "assistant":
            continue
        m = r["message"]
        model = m.get("model", model)
        call = calls.setdefault(m["id"], {"usage": m.get("usage", {}), "reads": False})
        for block in m.get("content", []):
            if block.get("type") == "tool_use":
                path = block["input"].get("file_path", "")
                tools.append({"name": block["name"], "path": Path(path).name})
                call["reads"] |= block["name"] == "Read"
                if block["name"] == "Write":
                    writes[Path(path).name] = block["input"]["content"]
            elif block.get("type") == "text":
                text = block["text"]

    def total_in(u: dict) -> int:
        return u.get("input_tokens", 0) + u.get("cache_creation_input_tokens", 0) + u.get(
            "cache_read_input_tokens", 0)

    seq = list(calls.values())
    out = sum(c["usage"].get("output_tokens", 0) for c in seq)
    thinking = sum(c["usage"].get("output_tokens_details", {}).get("thinking_tokens", 0) for c in seq)
    read = read_call_out = None
    for i, c in enumerate(seq[:-1]):
        if c["reads"]:
            read = total_in(seq[i + 1]["usage"]) - total_in(c["usage"])
            read_call_out = c["usage"].get("output_tokens", 0)
    return {
        "model": model,
        "tools": tools,
        "files": writes if writes else files_from_reply(text),
        "calls": len(seq),
        "first_in": total_in(seq[0]["usage"]) if seq else 0,
        "last_end": (total_in(seq[-1]["usage"]) + seq[-1]["usage"].get("output_tokens", 0)) if seq else 0,
        "read": read,
        "read_call_out": read_call_out,
        "out": out,
        "thinking": thinking,
    }


def main() -> None:
    run, out_dir, paths = sys.argv[1], Path(sys.argv[2]), [Path(p) for p in sys.argv[3:]]
    usage = []
    for path in sorted(paths):
        recs = records(path)
        parts = attempts(recs)
        found = PROMPT.search(parts[0][0]["message"]["content"]) if parts else None
        if not found:
            continue
        spec, task = found.groups()
        tries = [attempt_summary(p) for p in parts]
        model = tries[0]["model"].split("-")[1]  # claude-haiku-5-5 -> haiku
        trial = f"{model}-{spec}-{task}"
        row = {"trial": trial, "model_id": tries[0]["model"], "tries": []}
        prev_end = None
        for n, t in enumerate(tries, 1):
            folder = out_dir / "answers" / run / trial / f"try{n}"
            folder.mkdir(parents=True, exist_ok=True)
            for name, content in t["files"].items():
                (folder / name).write_text(content, encoding="utf-8")
            entry = {k: t[k] for k in ("tools", "calls", "read", "read_call_out", "out", "thinking")}
            entry["files"] = sorted(t["files"])
            if n == 1:
                entry["base"] = t["first_in"]
            else:
                entry["repair_in"] = t["first_in"] - prev_end
            prev_end = t["last_end"]
            row["tries"].append(entry)
        usage.append(row)
    (out_dir / "results").mkdir(parents=True, exist_ok=True)
    (out_dir / "results" / f"usage-{run}.json").write_text(json.dumps(usage, indent=1) + "\n", encoding="utf-8")
    print(f"{len(usage)} trials, {sum(len(r['tries']) for r in usage)} attempts")


if __name__ == "__main__":
    main()
