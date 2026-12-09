"""Syntax probe: token cost of alternative spellings of the same construct.

Each experiment holds variants that express the same meaning. The probe counts
every variant under every registered tokenizer, so syntax decisions for Thorn
rest on measured tokenizer behaviour rather than intuition.

Usage:
    python bench/tokens/syntax_probe.py [--json OUT.json] [--markdown OUT.md]
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from registry import KEYS, count  # noqa: E402

# The same function body at its nesting depths; only the block syntax varies.
BODY: tuple[tuple[int, str], ...] = (
    (0, "def count_evens(rows):"),
    (1, "total = 0"),
    (1, "for row in rows:"),
    (2, "for x in row:"),
    (3, "if x % 2 == 0:"),
    (4, "total += 1"),
    (1, "return total"),
)


def indented(unit: str, colon: bool = True) -> str:
    return "".join(unit * depth + (line if colon else line.rstrip(":")) + "\n" for depth, line in BODY)


EXPERIMENTS: list[tuple[str, str, list[tuple[str, str]]]] = [
    ("blocks", "Block structure (same statements, different block syntax)", [
        ("indent 4 spaces", indented("    ")),
        ("indent 2 spaces", indented("  ")),
        ("indent 1 space", indented(" ")),
        ("indent tab", indented("\t")),
        ("indent 1 space, no colon", indented(" ", colon=False)),
        ("braces, 4-space indent",
         "def count_evens(rows) {\n    total = 0\n    for row in rows {\n        for x in row {\n            if x % 2 == 0 {\n"
         "                total += 1\n            }\n        }\n    }\n    return total\n}\n"),
        ("braces, no indent",
         "def count_evens(rows) {\ntotal = 0\nfor row in rows {\nfor x in row {\nif x % 2 == 0 {\ntotal += 1\n}\n}\n}\nreturn total\n}\n"),
        ("braces, one line",
         "def count_evens(rows) { total = 0; for row in rows { for x in row { if x % 2 == 0 { total += 1 } } }; return total }\n"),
    ]),
    ("calls", "Call syntax", [
        ("f(a, b) with spaces", "print(max(a, b), min(a, b))\n"),
        ("f(a,b) no spaces", "print(max(a,b),min(a,b))\n"),
        ("juxtaposition f a b", "print (max a b) (min a b)\n"),
        ("f(a b) space-separated", "print(max(a b) min(a b))\n"),
        ("f[a;b] (K style)", "print[max[a;b];min[a;b]]\n"),
    ]),
    ("pipeline", "Filter, map, sum over a list", [
        ("Python generator", "total = sum(x * 2 for x in xs if x > 3)\n"),
        ("JS method chain", "const total = xs.filter(x => x > 3).map(x => x * 2).reduce((a, b) => a + b, 0);\n"),
        ("Rust iterator", "let total: i64 = xs.iter().filter(|&&x| x > 3).map(|x| x * 2).sum();\n"),
        ("method chain, _ lambdas", "total = xs.filter(_ > 3).map(_ * 2).sum\n"),
        ("method chain, tight", "total=xs.filter(_>3).map(_*2).sum\n"),
        ("pipe | with _", "total = xs|filter _>3|map _*2|sum\n"),
        ("pipe |> sections", "total = xs |> filter (> 3) |> map (* 2) |> sum\n"),
        ("nested calls", "total = sum(map(_*2, filter(_>3, xs)))\n"),
        ("numpy mask", "total = (xs[xs > 3] * 2).sum()\n"),
        ("array style", "total = sum xs[xs>3]*2\n"),
        ("APL-ish", "total←+/2×xs/⍨xs>3\n"),
    ]),
    ("lambda", "Lambda forms (argument to map)", [
        ("python lambda", "ys = map(lambda x: x * 2 + 1, xs)\n"),
        ("arrow =>", "ys = map(xs, x => x * 2 + 1)\n"),
        ("rust |x|", "ys = map(xs, |x| x * 2 + 1)\n"),
        ("haskell \\x ->", "ys = map(xs, \\x -> x * 2 + 1)\n"),
        ("fn(x)", "ys = map(xs, fn(x) x * 2 + 1)\n"),
        ("kotlin {it}", "ys = map(xs, {it * 2 + 1})\n"),
        ("placeholder _", "ys = map(xs, _ * 2 + 1)\n"),
        ("placeholder _, tight", "ys=map(xs,_*2+1)\n"),
        ("swift $0", "ys = map(xs, {$0 * 2 + 1})\n"),
    ]),
    ("fndef", "Function definition: scale(a, b) = a + b*2", [
        ("python def", "def scale(a, b):\n    return a + b * 2\n"),
        ("rust fn typed", "fn scale(a: i64, b: i64) -> i64 {\n    a + b * 2\n}\n"),
        ("js function", "function scale(a, b) {\n  return a + b * 2;\n}\n"),
        ("js arrow const", "const scale = (a, b) => a + b * 2;\n"),
        ("haskell f a b =", "scale a b = a + b * 2\n"),
        ("f(a,b)= tight", "scale(a,b)=a+b*2\n"),
        ("f(a, b) =", "scale(a, b) = a + b * 2\n"),
        ("fn f a b =", "fn scale a b = a + b * 2\n"),
    ]),
    ("spacing", "Operator spacing", [
        ("spaced", "x = a + b * c - d / e\n"),
        ("tight", "x=a+b*c-d/e\n"),
    ]),
    ("format", "String formatting: name, score, 2-decimal percentage", [
        ("python f-string", 'print(f"{name}: {score} ({pct:.2f}%)")\n'),
        ("implicit interpolation", 'print("{name}: {score} ({pct:.2f}%)")\n'),
        ("implicit, juxtaposed call", 'print "{name}: {score} ({pct:.2f}%)"\n'),
        ("rust println!", 'println!("{}: {} ({:.2}%)", name, score, pct);\n'),
        ("js template", "console.log(`${name}: ${score} (${pct.toFixed(2)}%)`);\n"),
        ("dollar interpolation", 'print "$name: $score (${pct:.2}%)"\n'),
        ("concatenation", 'print(name + ": " + str(score) + " (" + fmt(pct, 2) + "%)")\n'),
    ]),
    ("symbols", "ASCII vs Unicode operators (in context)", [
        ("->", "f = a -> b\n"), ("→", "f = a → b\n"),
        ("!=", "if a != b\n"), ("≠", "if a ≠ b\n"),
        ("<=", "if a <= b\n"), ("≤", "if a ≤ b\n"),
        ("\\x", "g = \\x x\n"), ("λx", "g = λx x\n"),
        ("sum", "t = sum xs\n"), ("Σ", "t = Σ xs\n"), ("+/", "t = +/xs\n"),
        ("jelly S", "t = Sxs\n"), ("jelly Ɗ", "t = Ɗxs\n"), ("jelly €", "t = €xs\n"), ("jelly ḟ", "t = ḟxs\n"),
    ]),
    ("keywords", "Keyword cost (in context ' kw x')", [
        (kw, f"y = 1\n{kw} x\n") for kw in [
            "function", "fn", "def", "func", "return", "ret", "let", "const", "var", "mut", "true", "false",
            "null", "none", "nil", "elif", "else if", "while", "loop", "match", "case", "struct", "type",
            "enum", "import", "use", "each", "for", "in", "and", "&&", "or", "||", "not", "!"]
    ]),
    ("types", "Type annotations", [
        ("none", "fn build(names, scores) {\n"),
        ("rust full", "fn build(names: &[String], scores: &[i64]) -> HashMap<String, i64> {\n"),
        ("short types", "fn build(names: [str], scores: [int]) -> {str: int} {\n"),
    ]),
    ("struct", "Struct definition and construction", [
        ("rust", "struct Point { x: f64, y: f64 }\nlet p = Point { x: 1.0, y: 2.0 };\n"),
        ("python dataclass", "@dataclass\nclass Point:\n    x: float\n    y: float\n\np = Point(1.0, 2.0)\n"),
        ("go", "type Point struct {\n\tX, Y float64\n}\n\np := Point{X: 1.0, Y: 2.0}\n"),
        ("untyped fields, positional", "Point = {x y}\np = Point 1.0 2.0\n"),
        ("typed fields, positional", "Point{x y: f64}\np = Point(1.0, 2.0)\n"),
        ("type kw, positional", "type Point x y\np = Point 1 2\n"),
    ]),
    ("counter", "Increment a counter in a map", [
        ("python get", "counts[word] = counts.get(word, 0) + 1\n"),
        ("defaulting +=", "counts[word] += 1\n"),
        ("rust entry", "*counts.entry(word).or_insert(0) += 1;\n"),
        ("short names", "c[w] += 1\n"),
    ]),
    ("parse", "Parse an integer from a line with error propagation", [
        ("rust ?", "let n: i64 = line.trim().parse()?;\n"),
        ("python int()", "n = int(line)\n"),
        ("method ?", "n = line.int?\n"),
        ("juxtaposed ?", "n = int line?\n"),
    ]),
    ("loop-kv", "Iterate a map's key/value pairs", [
        ("python items()", "for k, v in m.items():\n    print(k, v)\n"),
        ("rust", "for (k, v) in &m {\n    println!(\"{} {}\", k, v);\n}\n"),
        ("implicit pairs", "for k, v in m:\n print k v\n"),
        ("each lambda", "m|each k v -> print k v\n"),
    ]),
    ("names", "Identifier style (same statement)", [
        ("snake_case", "word_counts = count_words(input_lines)\n"),
        ("camelCase", "wordCounts = countWords(inputLines)\n"),
        ("short words", "counts = count(lines)\n"),
        ("abbreviations", "wc = cw(ls)\n"),
        ("single letters", "c = f(l)\n"),
    ]),
    # Round 2: finalists for Thorn v0, written in the tight style round 1 favoured.
    ("r2-lambda", "Round 2: trailing lambda block vs argument lambda", [
        ("{_*2} trailing", "ys=xs.map{_*2+1}\n"),
        ("{it*2} trailing", "ys=xs.map{it*2+1}\n"),
        ("(_*2) argument", "ys=xs.map(_*2+1)\n"),
        ("{x->x*2} trailing", "ys=xs.map{x->x*2+1}\n"),
        ("(x=>x*2) argument", "ys=xs.map(x=>x*2+1)\n"),
    ]),
    ("r2-zeroarg", "Round 2: zero-argument calls", [
        ("method, no parens", "t=xs.sort.rev.sum\n"),
        ("method, parens", "t=xs.sort().rev().sum()\n"),
        ("nested calls", "t=sum(rev(sort(xs)))\n"),
    ]),
    ("r2-print", "Round 2: statement-level call", [
        ("print(x)", "print(x)\n"),
        ("print x", "print x\n"),
        ("x.print", "x.print\n"),
    ]),
    ("r2-range", "Round 2: counting loop", [
        ("range(n)", "for i in range(n):print(i)\n"),
        ("0..n", "for i in 0..n:print(i)\n"),
    ]),
    ("r2-cond", "Round 2: conditional expression", [
        ("python a if c else b", "y=a if c else b\n"),
        ("c?a:b", "y=c?a:b\n"),
    ]),
    ("r2-logic", "Round 2: boolean operators", [
        ("words", "ok=a>0 and not b or c\n"),
        ("symbols", "ok=a>0&&!b||c\n"),
    ]),
    ("r2-maplit", "Round 2: map literal", [
        ("python {k:v}", 'm={"a":1,"b":2}\n'),
        ("swift [k:v]", 'm=["a":1,"b":2]\n'),
    ]),
    ("r2-typedef", "Round 2: typed record definition + construction", [
        ("typed fields", "type Point(x:float,y:float)\np=Point(1.0,2.0)\n"),
        ("untyped fields", "type Point(x,y)\np=Point(1.0,2.0)\n"),
    ]),
]


def run() -> list[dict]:
    results = []
    for exp_id, title, variants in EXPERIMENTS:
        rows = [{"label": label, "code": code, **count(code)} for label, code in variants]
        results.append({"id": exp_id, "title": title, "variants": rows})
    return results


def to_markdown(results: list[dict]) -> str:
    out = ["# Syntax probe results", "",
           f"Token counts per tokenizer ({', '.join(KEYS)}). Lower is better. Generated by `bench/tokens/syntax_probe.py`.", ""]
    for exp in results:
        out += [f"## {exp['title']}", "", "| variant | " + " | ".join(KEYS) + " | mean |",
                "|---|" + "---:|" * (len(KEYS) + 1)]
        for r in sorted(exp["variants"], key=lambda r: r["mean"]):
            label = r["label"].replace("|", "\\|")
            out.append(f"| {label} | " + " | ".join(str(r[k]) for k in KEYS) + f" | **{r['mean']}** |")
        out.append("")
    return "\n".join(out)


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--json", type=Path)
    ap.add_argument("--markdown", type=Path)
    args = ap.parse_args()
    results = run()
    if args.json:
        args.json.write_text(json.dumps(results, indent=2, ensure_ascii=False), encoding="utf-8")
    md = to_markdown(results)
    if args.markdown:
        args.markdown.write_text(md, encoding="utf-8")
    sys.stdout.reconfigure(encoding="utf-8")
    print(md)


if __name__ == "__main__":
    main()
