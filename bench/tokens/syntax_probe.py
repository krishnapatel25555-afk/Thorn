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
    # Phase 3 (semantics v1): candidate spellings for errors, in-place parameters, fixed-width
    # arithmetic and modules. Each variant has the same meaning; baselines from other languages
    # show what models already know.
    ("p3-propagate", "Phase 3: pass a parse failure up to the caller", [
        ("postfix ?", "pt(l)=\n a,b=l.split\n (int(a)?,int(b)?)\n"),
        ("prefix try", "pt(l)=\n a,b=l.split\n (try int(a),try int(b))\n"),
        ("python (implicit exceptions)", "def pt(l):\n    a, b = l.split()\n    return int(a), int(b)\n"),
        ("rust ?", "fn pt(l: &str) -> Result<(i64, i64), ParseIntError> {\n    let (a, b) = l.split_once(' ').unwrap();\n"
         "    Ok((a.parse()?, b.parse()?))\n}\n"),
        ("go", "func pt(l string) (int, int, error) {\n\tf := strings.Fields(l)\n\ta, err := strconv.Atoi(f[0])\n"
         "\tif err != nil {\n\t\treturn 0, 0, err\n\t}\n\tb, err := strconv.Atoi(f[1])\n\tif err != nil {\n\t\treturn 0, 0, err\n\t}\n"
         "\treturn a, b, nil\n}\n"),
    ]),
    ("p3-fallback", "Phase 3: use 0 when a number does not parse", [
        ("elvis ?:", "n=int(s)?:0\n"),
        ("coalesce ??", "n=int(s)??0\n"),
        ("zig catch", "n=int(s) catch 0\n"),
        ("method or", "n=int(s).or(0)\n"),
        ("rust unwrap_or", "let n = s.parse().unwrap_or(0);\n"),
        ("python try/except", "try:\n    n = int(s)\nexcept ValueError:\n    n = 0\n"),
    ]),
    ("p3-skip", "Phase 3: skip lines that do not parse", [
        ("elvis continue", "for l in ls:\n n=int(l)?:continue\n t+=n\n"),
        ("coalesce continue (v1)", "for l in ls:\n n=int(l)??continue\n t+=n\n"),
        ("zig catch continue", "for l in ls:\n n=int(l) catch continue\n t+=n\n"),
        ("rust let-else", "for l in ls {\n    let Ok(n) = l.parse::<i64>() else { continue };\n    t += n;\n}\n"),
        ("python try/except", "for l in ls:\n    try:\n        n = int(l)\n    except ValueError:\n        continue\n    t += n\n"),
    ]),
    ("p3-raise", "Phase 3: fail with a message", [
        ("return Err", "if b==0:return Err(\"division by zero\")\n"),
        ("Err(..)? expression", "if b==0:Err(\"division by zero\")?\n"),
        ("err() call", "if b==0:err(\"division by zero\")\n"),
        ("fail keyword", "if b==0:fail \"division by zero\"\n"),
        ("raise keyword", "if b==0:raise \"division by zero\"\n"),
        ("throw keyword", "if b==0:throw \"division by zero\"\n"),
    ]),
    ("p3-context", "Phase 3: replace a failure with a message that names the input", [
        ("elvis return Err", "n=int(s)?:return Err(\"bad number {s}\")\n"),
        ("coalesce return Err (v1)", "n=int(s)??return Err(\"bad number {s}\")\n"),
        ("elvis Err(..)?", "n=int(s)?:Err(\"bad number {s}\")?\n"),
        ("rust map_err", "let n: i64 = s.parse().map_err(|_| format!(\"bad number {s}\"))?;\n"),
        ("rust anyhow context", "let n: i64 = s.parse().with_context(|| format!(\"bad number {s}\"))?;\n"),
        ("python raise from", "try:\n    n = int(s)\nexcept ValueError as e:\n    raise ValueError(f\"bad number {s}\") from e\n"),
    ]),
    ("p3-handle", "Phase 3: inspect a failure", [
        ("match Ok/Err", "match pt(l):\n Ok(p):print(p)\n Err(e):print(\"bad: {e}\")\n"),
        ("match ok/err", "match pt(l):\n ok(p):print(p)\n err(e):print(\"bad: {e}\")\n"),
        ("python try/except", "try:\n    print(pt(l))\nexcept ValueError as e:\n    print(f\"bad: {e}\")\n"),
        ("rust match", "match pt(l) {\n    Ok(p) => println!(\"{:?}\", p),\n    Err(e) => println!(\"bad: {}\", e),\n}\n"),
    ]),
    ("p3-resulttype", "Phase 3: annotate a function that returns an int or a str error", [
        ("int!str", "parse(s:str):int!str=\n"),
        ("Result[int,str]", "parse(s:str):Result[int,str]=\n"),
        ("str!int (zig order)", "parse(s:str):str!int=\n"),
        ("rust", "fn parse(s: &str) -> Result<i64, String> {\n"),
    ]),
    ("p3-inplace", "Phase 3: change the caller's list through a helper (definition and call)", [
        ("v0 return and reassign", "add(xs,v)=\n xs.push(v)\n xs\nys=add(ys,1)\n"),
        ("v0 concatenate and reassign", "add(xs,v)=xs+[v]\nys=add(ys,1)\n"),
        ("& parameter, & argument", "add(&xs,v)=xs.push(v)\nadd(&ys,1)\n"),
        ("& parameter, method call", "add(&xs,v)=xs.push(v)\nys.add(1)\n"),
        ("mut parameter, plain call", "add(mut xs,v)=xs.push(v)\nadd(ys,1)\n"),
        ("inout parameter, & argument", "add(inout xs,v)=xs.push(v)\nadd(&ys,1)\n"),
        ("python (reference semantics)", "def add(xs, v):\n    xs.append(v)\nadd(ys, 1)\n"),
        ("rust &mut", "fn add(xs: &mut Vec<i64>, v: i64) {\n    xs.push(v);\n}\nadd(&mut ys, 1);\n"),
        ("swift inout", "func add(_ xs: inout [Int], _ v: Int) {\n    xs.append(v)\n}\nadd(&ys, 1)\n"),
    ]),
    ("p3-inplace-record", "Phase 3: move a particle stored in a list", [
        ("v0 reassign element", "mv(p,t)=\n p.x+=p.u*t\n p\nb[i]=mv(b[i],dt)\n"),
        ("& parameter", "mv(&p,t)=p.x+=p.u*t\nmv(&b[i],dt)\n"),
        ("& parameter, method call", "mv(&p,t)=p.x+=p.u*t\nb[i].mv(dt)\n"),
    ]),
    ("p3-wrap", "Phase 3: one 32-bit FNV-1a step with wrapping multiplication", [
        ("*% operator (zig)", "h=(h^b)*%p\n"),
        ("&* operator (swift)", "h=(h^b)&*p\n"),
        ("method wmul", "h=(h^b).wmul(p)\n"),
        ("wrapping by default (u32 wraps)", "h=(h^b)*p\n"),
        ("v0 mask", "h=((h^b)*p)&0xFFFFFFFF\n"),
        ("v0 modulo", "h=((h^b)*p)%4294967296\n"),
        ("rust wrapping_mul", "h = (h ^ b).wrapping_mul(p);\n"),
        ("python mask", "h = ((h ^ b) * p) & 0xFFFFFFFF\n"),
        ("c unsigned", "h = (h ^ b) * p;\n"),
    ]),
    ("p3-numtypes", "Phase 3: fixed-width number type names in an annotation", [
        ("u8 i32 u64 f32", "f(a:u8,b:i32,c:u64,d:f32)=\n"),
        ("byte int32 uint64 float32", "f(a:byte,b:int32,c:uint64,d:float32)=\n"),
        ("rust", "fn f(a: u8, b: i32, c: u64, d: f32) {\n"),
    ]),
    ("p3-import", "Phase 3: import a module and call one of its functions", [
        ("use, unqualified", "use geo\nd=dist(a,b)\n"),
        ("use, qualified", "use geo\nd=geo.dist(a,b)\n"),
        ("python import", "import geo\nd = geo.dist(a, b)\n"),
        ("python from-import", "from geo import dist\nd = dist(a, b)\n"),
        ("rust use", "use geo::dist;\nlet d = dist(a, b);\n"),
        ("go import", "import \"geo\"\nd := geo.Dist(a, b)\n"),
    ]),
    ("p3-fntype", "Phase 3: annotate an empty list of int-to-int functions", [
        ("int->int", "fs:[int->int]=[]\n"),
        ("(int)->int", "fs:[(int)->int]=[]\n"),
        ("fn(int)->int", "fs:[fn(int)->int]=[]\n"),
        ("fn(int):int", "fs:[fn(int):int]=[]\n"),
        ("python Callable", "fs: list[Callable[[int], int]] = []\n"),
        ("typescript", "const fs: ((x: number) => number)[] = [];\n"),
        ("rust Box<dyn Fn>", "let mut fs: Vec<Box<dyn Fn(i64) -> i64>> = Vec::new();\n"),
    ]),
    ("p3-dispatch", "Phase 3: pick an operation by name and apply it", [
        ("v1 map of lambdas", "ops={\"+\":{a,b->a+b},\"-\":{a,b->a-b},\"*\":{a,b->a*b}}\nr=ops[o](a,b)\n"),
        ("v0 match on the name", "ap(o,a,b)=match o:\n \"+\":a+b\n \"-\":a-b\n \"*\":a*b\nr=ap(o,a,b)\n"),
        ("python dict of lambdas", "ops = {\"+\": lambda a, b: a + b, \"-\": lambda a, b: a - b, \"*\": lambda a, b: a * b}\nr = ops[o](a, b)\n"),
        ("python operator module", "ops = {\"+\": operator.add, \"-\": operator.sub, \"*\": operator.mul}\nr = ops[o](a, b)\n"),
        ("rust match", "let r = match o {\n    \"+\" => a + b,\n    \"-\" => a - b,\n    \"*\" => a * b,\n    _ => unreachable!(),\n};\n"),
    ]),
    ("p3-callback", "Phase 3: a record that holds a callback, and calling it", [
        ("field call b.on(x)", "type Btn(label,on:str->())\nb.on(b.label)\n"),
        ("parenthesized (b.on)(x)", "type Btn(label,on:str->())\n(b.on)(b.label)\n"),
        ("python dataclass", "@dataclass\nclass Btn:\n    label: str\n    on: Callable[[str], None]\nb.on(b.label)\n"),
        ("rust struct", "struct Btn {\n    label: String,\n    on: Box<dyn Fn(&str)>,\n}\n(b.on)(&b.label);\n"),
    ]),
    ("p3-private", "Phase 3: a helper that other files cannot use", [
        ("_ prefix", "_nm(v)=v/v.len\n"),
        ("priv keyword", "priv nm(v)=v/v.len\n"),
        ("pub on the others (none here)", "nm(v)=v/v.len\n"),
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
