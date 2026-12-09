"""Registry of LLM tokenizers used to measure source-code token cost.

Every tokenizer is pinned to an exact file revision so results are reproducible.
Hugging Face files are downloaded once into the local HF cache.
"""

from __future__ import annotations

from dataclasses import dataclass
from functools import cache
from typing import Callable


@dataclass(frozen=True)
class TokenizerSpec:
    key: str          # short id used in tables
    family: str       # models that use this vocabulary
    source: str       # tiktoken encoding name or Hugging Face repo
    revision: str     # tiktoken version or Hugging Face commit sha


TOKENIZERS: tuple[TokenizerSpec, ...] = (
    TokenizerSpec("o200k", "OpenAI GPT-4o / GPT-4.1 / GPT-5", "tiktoken:o200k_base", "tiktoken-0.14.0"),
    TokenizerSpec("cl100k", "OpenAI GPT-4 / GPT-3.5", "tiktoken:cl100k_base", "tiktoken-0.14.0"),
    TokenizerSpec("llama3", "Meta Llama 3.x", "unsloth/Meta-Llama-3.1-8B-Instruct", "a2856192dd7c25b842431f39c179a6c2c2f627d1"),
    TokenizerSpec("qwen", "Qwen2.5 / Qwen3 (incl. Coder)", "Qwen/Qwen2.5-Coder-7B-Instruct", "c03e6d358207e414f1eca0bb1891e29f1db0e242"),
    TokenizerSpec("deepseek", "DeepSeek V3 / R1", "deepseek-ai/DeepSeek-V3", "e815299b0bcbac849fa540c768ef21845365c9eb"),
    TokenizerSpec("mistral", "Mistral Nemo (Tekken)", "mistralai/Mistral-Nemo-Instruct-2407", "04d8a90549d23fc6bd7f642064003592df51e9b3"),
    TokenizerSpec("starcoder2", "StarCoder2 (code model)", "bigcode/starcoder2-15b", "46d44742909c03ac8cee08eb03fdebce02e193ec"),
)

KEYS: tuple[str, ...] = tuple(t.key for t in TOKENIZERS)


@cache
def encoder(key: str) -> Callable[[str], int]:
    """Return a function mapping text -> token count for the given tokenizer key."""
    spec = next(t for t in TOKENIZERS if t.key == key)
    if spec.source.startswith("tiktoken:"):
        import tiktoken

        enc = tiktoken.get_encoding(spec.source.removeprefix("tiktoken:"))
        return lambda text: len(enc.encode(text, disallowed_special=()))

    from huggingface_hub import hf_hub_download
    from tokenizers import Tokenizer

    path = hf_hub_download(spec.source, "tokenizer.json", revision=spec.revision)
    tok = Tokenizer.from_file(path)
    return lambda text: len(tok.encode(text, add_special_tokens=False).ids)


def count(text: str, keys: tuple[str, ...] = KEYS) -> dict[str, int]:
    """Token count of `text` under each tokenizer, plus the mean across them."""
    counts = {k: encoder(k)(text) for k in keys}
    counts["mean"] = round(sum(counts.values()) / len(keys), 2)
    return counts
