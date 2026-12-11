//! Deterministic inputs for the Phase 4 tasks in bench/tasks-phase4.
//!
//! `gen-inputs` writes every task's large input, `tests/3.in`, which is too big to commit;
//! `gen-inputs --medium` rewrites the committed medium inputs, `tests/2.in`. The bytes depend only
//! on this file: each task draws from its own SplitMix64 stream with a fixed seed, and no floating
//! point is involved. `--check` regenerates in memory and fails if a file on disk differs.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

struct Rng(u64);

impl Rng {
    fn new(name: &str) -> Rng {
        // FNV-1a of the stream name
        let mut h: u64 = 0xcbf29ce484222325;
        for b in name.bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
        Rng(h)
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + self.below((hi - lo + 1) as u64) as i64
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn word(&mut self, alphabet: &[u8], lo: i64, hi: i64) -> String {
        let n = self.range(lo, hi);
        (0..n).map(|_| *self.pick(alphabet) as char).collect()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Size {
    Medium,
    Large,
}

const LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";

/// 23-vm: one program, with the loop counts as parameters.
fn vm(size: Size) -> String {
    let (collatz, hash, gcd) = match size {
        Size::Medium => (300, 2000, 1500),
        Size::Large => (12000, 400000, 150000),
    };
    format!(
        "\
# Thorn Phase 4 benchmark program
# r1 counter, r2 total, r5 hash, r6 limit
push 1
store r1
push 0
store r2
collatz_loop:
load r1
push {c1}
lt
jz collatz_done
load r1
call collatz
load r2
add
store r2
load r1
push 1
add
store r1
jmp collatz_loop
collatz_done:
load r2
print

# hash: h = (h*31 + i*i + 7) mod 1000003 for i in 0..{hash}
push 0
store r5
push 0
store r1
hash_loop:
load r1
push {hash}
eq
jnz hash_done
load r5
push 31
mul
load r1
dup
mul
add
push 7
add
push 1000003
mod
store r5
load r1
push 1
add
store r1
jmp hash_loop
hash_done:
load r5
print

# gcd sum: sum of gcd(i, 360) for i in 1..{gcd}, then its difference from the hash
push 0
store r2
push 1
store r1
gcd_loop:
load r1
push {gcd}
gt
jnz gcd_done
push 360
load r1
call gcd
load r2
add
store r2
load r1
push 1
add
store r1
jmp gcd_loop
gcd_done:
load r2
dup
print
load r5
swap
sub
push -7
div
print
halt

# collatz: n -> the number of steps to reach 1
collatz:
store r3
push 0
store r4
c_loop:
load r3
push 1
gt
jz c_end
load r3
push 2
mod
jz c_even
load r3
push 3
mul
push 1
add
store r3
jmp c_next
c_even:
load r3
push 2
div
store r3
c_next:
load r4
push 1
add
store r4
jmp c_loop
c_end:
load r4
ret

# gcd: a b -> gcd(a, b)
gcd:
g_loop:
dup
jz g_end
swap
over
mod
jmp g_loop
g_end:
pop
ret
",
        c1 = collatz + 1,
    )
}

/// 24-json: a document of records with nested values, escapes and varied whitespace.
fn json(size: Size) -> String {
    let items = match size {
        Size::Medium => 25,
        Size::Large => 30000,
    };
    let mut r = Rng::new(match size {
        Size::Medium => "24-json/medium",
        Size::Large => "24-json/large",
    });
    let keys: Vec<String> = (0..40)
        .map(|i| format!("k{}{}", i, ["a", "bb", "ccc", "x_y"][i % 4]))
        .collect();
    let mut out = String::new();
    out.push_str("{\"version\": 3, \"items\": [");
    for i in 0..items {
        if i > 0 {
            out.push(',');
        }
        ws(&mut r, &mut out);
        write!(out, "{{\"id\": {}, \"name\": ", i + 1).unwrap();
        string(&mut r, &mut out);
        out.push_str(", \"tags\": [");
        for t in 0..r.range(0, 4) {
            if t > 0 {
                out.push_str(", ");
            }
            string(&mut r, &mut out);
        }
        write!(
            out,
            "], \"price\": {}, \"active\": {}, \"parent\": ",
            r.range(-50000, 99999),
            r.chance(60)
        )
        .unwrap();
        if r.chance(30) {
            out.push_str("null");
        } else {
            write!(out, "{}", r.range(1, 99999)).unwrap();
        }
        out.push_str(", \"attrs\":");
        ws(&mut r, &mut out);
        object(&mut r, &mut out, &keys, 1);
        out.push('}');
    }
    out.push_str("\n], \"empty\": {}, \"none\": [], \"end\": null}\n");
    out
}

fn ws(r: &mut Rng, out: &mut String) {
    out.push_str(r.pick::<&str>(&["", "", " ", "\n", "\n  ", "\t", " \r\n "]));
}

fn string(r: &mut Rng, out: &mut String) {
    out.push('"');
    for _ in 0..r.range(0, 14) {
        match r.below(20) {
            0 => out.push_str("\\\""),
            1 => out.push_str("\\\\"),
            2 => out.push_str(r.pick::<&str>(&["\\n", "\\t", "\\/", "\\b", "\\f", "\\r"])),
            3 => out
                .push_str(r.pick::<&str>(&["\\u00e9", "\\u4e2d", "\\u0041", "\\u00FC", "\\u20ac"])),
            4 => out.push_str(r.pick::<&str>(&["é", "ü", "中", "€"])),
            5 => out.push(' '),
            _ => out.push_str(&r.word(LOWER, 1, 7)),
        }
    }
    out.push('"');
}

/// An object whose keys are distinct after decoding (RFC 8259 recommends it, and parsers differ
/// on duplicates). Some keys spell an `a` as `a`, so decoding decides which keys are equal.
fn object(r: &mut Rng, out: &mut String, keys: &[String], depth: u32) {
    out.push('{');
    let mut used: Vec<&str> = Vec::new();
    for k in 0..r.range(0, 4) {
        let key = loop {
            let key = r.pick(keys).as_str();
            if !used.contains(&key) {
                break key;
            }
        };
        used.push(key);
        if k > 0 {
            out.push(',');
        }
        ws(r, out);
        if key.contains('a') && r.chance(20) {
            write!(out, "\"{}\":", key.replace('a', "\\u0061")).unwrap();
        } else {
            write!(out, "\"{key}\":").unwrap();
        }
        ws(r, out);
        value(r, out, keys, depth + 1);
    }
    ws(r, out);
    out.push('}');
}

fn value(r: &mut Rng, out: &mut String, keys: &[String], depth: u32) {
    let kind = if depth >= 7 {
        r.range(3, 9)
    } else {
        r.range(0, 9)
    };
    match kind {
        0 | 1 => object(r, out, keys, depth),
        2 => {
            out.push('[');
            for k in 0..r.range(0, 5) {
                if k > 0 {
                    out.push(',');
                    ws(r, out);
                }
                value(r, out, keys, depth + 1);
            }
            out.push(']');
        }
        3 | 4 => string(r, out),
        5 | 6 => write!(out, "{}", r.range(-99999, 99999)).unwrap(),
        7 => out.push_str(if r.chance(50) { "true" } else { "false" }),
        _ => out.push_str("null"),
    }
}

/// 25-edit-distance: pairs over a small alphabet, about two in three derived by edits.
fn edit_distance(size: Size) -> String {
    let (pairs, lo, hi) = match size {
        Size::Medium => (40, 0, 40),
        Size::Large => (1200, 60, 260),
    };
    let mut r = Rng::new(match size {
        Size::Medium => "25-edit-distance/medium",
        Size::Large => "25-edit-distance/large",
    });
    let mut out = format!("{pairs}\n");
    for _ in 0..pairs {
        let a = r.word(b"acgt", lo, hi);
        let b = if r.chance(35) {
            r.word(b"acgt", lo, hi)
        } else {
            let mut b: Vec<u8> = Vec::new();
            for &c in a.as_bytes() {
                match r.below(12) {
                    0 => {}
                    1 => b.push(*r.pick(b"acgt")),
                    2 => {
                        b.push(c);
                        b.push(*r.pick(b"acgt"));
                    }
                    _ => b.push(c),
                }
            }
            String::from_utf8(b).unwrap()
        };
        // an empty word is written as "-"
        let show = |w: &str| {
            if w.is_empty() {
                "-".to_string()
            } else {
                w.to_string()
            }
        };
        writeln!(out, "{} {}", show(&a), show(&b)).unwrap();
    }
    out
}

/// 26-kmeans: points around random centres, written with three decimals.
fn kmeans(size: Size) -> String {
    let (n, k, iters) = match size {
        Size::Medium => (300, 4, 6),
        Size::Large => (150000, 16, 12),
    };
    let mut r = Rng::new(match size {
        Size::Medium => "26-kmeans/medium",
        Size::Large => "26-kmeans/large",
    });
    let centres: Vec<(i64, i64)> = (0..k + 2)
        .map(|_| (r.range(-900_000, 900_000), r.range(-900_000, 900_000)))
        .collect();
    let mut out = format!("{n} {k} {iters}\n");
    for _ in 0..n {
        let (cx, cy) = *r.pick(&centres);
        let noise = |r: &mut Rng| (0..3).map(|_| r.range(-60_000, 60_000)).sum::<i64>();
        let x = cx + noise(&mut r);
        let y = cy + noise(&mut r);
        writeln!(out, "{} {}", milli(x), milli(y)).unwrap();
    }
    out
}

fn milli(v: i64) -> String {
    let sign = if v < 0 { "-" } else { "" };
    format!("{sign}{}.{:03}", v.abs() / 1000, v.abs() % 1000)
}

/// 27-orders: a product table and the order lines that refer to it.
fn orders(size: Size) -> String {
    let (products, customers, lines) = match size {
        Size::Medium => (30, 25, 400),
        Size::Large => (2000, 5000, 160000),
    };
    let mut r = Rng::new(match size {
        Size::Medium => "27-orders/medium",
        Size::Large => "27-orders/large",
    });
    let cats = [
        "tools", "garden", "kitchen", "toys", "books", "audio", "office", "sports", "pets", "bath",
        "lights", "paint",
    ];
    let mut out = String::from("products\nid,name,category,price\n");
    for i in 1..=products {
        let name = format!("{} {}", r.word(LOWER, 3, 8), r.word(LOWER, 2, 6));
        writeln!(
            out,
            "P{i:04},{name},{},{}",
            r.pick(&cats),
            r.range(99, 99999)
        )
        .unwrap();
    }
    let names: Vec<String> = (0..customers).map(|_| r.word(LOWER, 3, 9)).collect();
    out.push_str("orders\norder,customer,product,qty,date\n");
    for i in 1..=lines {
        let month = r.range(1, 24);
        writeln!(
            out,
            "O{i:06},{},P{:04},{},{}-{:02}-{:02}",
            r.pick(&names),
            r.range(1, products),
            r.range(1, 9),
            2023 + (month - 1) / 12,
            (month - 1) % 12 + 1,
            r.range(1, 28)
        )
        .unwrap();
    }
    out
}

/// 28-mst: a sparse weighted graph; the last nodes are left isolated.
fn mst(size: Size) -> String {
    let (n, m) = match size {
        Size::Medium => (300, 900),
        Size::Large => (150000, 500000),
    };
    let mut r = Rng::new(match size {
        Size::Medium => "28-mst/medium",
        Size::Large => "28-mst/large",
    });
    let used = n - n / 100;
    let mut out = format!("{n} {m}\n");
    for _ in 0..m {
        let u = r.range(1, used);
        let mut v = r.range(1, used);
        if v == u {
            v = u % used + 1;
        }
        writeln!(out, "{u} {v} {}", r.range(1, 1_000_000)).unwrap();
    }
    out
}

type Gen = fn(Size) -> String;
const TASKS: [(&str, Gen); 6] = [
    ("23-vm", vm),
    ("24-json", json),
    ("25-edit-distance", edit_distance),
    ("26-kmeans", kmeans),
    ("27-orders", orders),
    ("28-mst", mst),
];

fn root() -> PathBuf {
    // bench/scorecard -> the repository root
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let size = if args.iter().any(|a| a == "--medium") {
        Size::Medium
    } else {
        Size::Large
    };
    let check = args.iter().any(|a| a == "--check");
    if let Some(a) = args
        .iter()
        .find(|a| !matches!(a.as_str(), "--medium" | "--check"))
    {
        eprintln!("unknown argument {a}; usage: gen-inputs [--medium] [--check]");
        return ExitCode::from(2);
    }
    let file = if size == Size::Medium { "2.in" } else { "3.in" };
    let mut bad = 0;
    for (task, gen) in TASKS {
        let path = root()
            .join("bench/tasks-phase4")
            .join(task)
            .join("tests")
            .join(file);
        let text = gen(size);
        if check {
            if fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
                eprintln!("differs: {}", path.display());
                bad += 1;
            }
        } else if let Err(e) =
            fs::create_dir_all(path.parent().unwrap()).and_then(|()| fs::write(&path, &text))
        {
            eprintln!("{}: {e}", path.display());
            bad += 1;
        } else {
            println!("wrote {} ({} bytes)", path.display(), text.len());
        }
    }
    if bad > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
