//! Differential test of guarded loops (`compiler/src/codegen/guarded.rs`), which run a loop
//! without its checks when one test at entry proves them unneeded. It writes random programs whose
//! loops index lists and strings in the forms the proof accepts and in nearby forms it must
//! refuse, runs each with a reference compiler and a candidate, and reports every program whose
//! output, error message or exit status differs. The reference should be a compiler already
//! trusted on these loops, such as main's.
//!
//! ```sh
//! nice -n 10 target/release/guardfuzz --reference ../thorn-main/target/release/thorn \
//!   --candidate target/release/thorn --seed 23 --count 2500 --trace
//! ```
//!
//! `--trace` also builds the candidate's C with a line printed each time a guarded version is
//! entered, to count the loops that ran without their checks. Programs, inputs and outputs stay in
//! `--dir` (default `bench/.work/guardfuzz/seed-N`). `THORN_CC` reaches both compilers, so
//! `THORN_CC="gcc -fsanitize=address,undefined"` runs every program under the sanitizers.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// xorshift64: the same programs for the same seed on every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.below(xs.len() as u64) as usize]
    }
}

const INTS: [&str; 3] = ["a", "b", "c"];

/// One random program: int lists `a`, `b`, `c` and float list `f` of lengths near the input `n`,
/// strings `s` and `t` (ASCII or not), an offset `w`, and three to five loops.
fn program(r: &mut Rng) -> String {
    let strs = [
        "abracadabracadabra",
        "kittenkittenkitten",
        "",
        "a",
        "cafécafécafé",
        "naïve",
        "日本語x",
        "sittingsittingsitting",
    ];
    let mut p = String::from("n=int(stdin.trim)\n");
    let _ = writeln!(p, "w={}", r.below(4) as i64 - 1);
    let _ = writeln!(p, "s=\"{}\"\nt=\"{}\"", r.pick(&strs), r.pick(&strs));
    let _ = writeln!(p, "a=[1]*(n+{})", r.below(7));
    let _ = writeln!(p, "b=[2]*{}", 1 + r.below(18));
    let _ = writeln!(p, "c=[0]*(n+{})", 2 + r.below(5));
    let _ = writeln!(p, "f=[0.5]*(n+{})\nx=0", 2 + r.below(4));
    for _ in 0..3 + r.below(3) {
        let (start, end, step) = match r.below(10) {
            0 => ("n-1", "-1", ",-1"),
            1 => ("n", "0", ",-1"),
            _ => (
                r.pick(&["0", "0", "1", "2", "-1", "n", "w", "n-1"]),
                r.pick(&["n", "n", "n+1", "n-1", "3", "8", "w+4", "0"]),
                r.pick(&["", "", "", "", ",1", ",-1", ",2", ",-2", ",3"]),
            ),
        };
        let _ = writeln!(p, "for i in range({start},{end}{step}):");
        for _ in 0..1 + r.below(4) {
            stmt(r, &mut p, &["i"], 1);
        }
    }
    p.push_str("print(a,b,c,f,x,w)\n");
    p
}

/// An index: the loop variable with or without an offset, an offset alone, a constant (maybe
/// negative), or forms the proof must refuse (`n-1-i`, an index read from a list).
fn index(r: &mut Rng, ctr: &[&str]) -> String {
    let i = r.pick(ctr);
    let k = r.below(4);
    match r.below(16) {
        0..=2 | 14 | 15 => i.to_string(),
        3 | 4 => format!("{i}+{k}"),
        5 => format!("{i}-{k}"),
        6 => format!("{k}+{i}"),
        7 => format!("{i}+w"),
        8 => format!("{i}-w"),
        9 => "w".into(),
        10 => format!("w+{k}"),
        11 => format!("{}", k as i64 - 2),
        12 => format!("n-1-{i}"),
        _ => format!("a[{i}]%3"),
    }
}

fn expr(r: &mut Rng, ctr: &[&str], depth: u32) -> String {
    let top = if depth >= 2 { 4 } else { 9 };
    match r.below(top) {
        0 => format!("{}", r.below(10)),
        1 => "x".into(),
        2 | 3 => {
            let l = r.pick(&INTS);
            format!("{l}[{}]", index(r, ctr))
        }
        4 => format!("{}+{}", expr(r, ctr, depth + 1), expr(r, ctr, depth + 1)),
        5 => format!(
            "min({},{})",
            expr(r, ctr, depth + 1),
            expr(r, ctr, depth + 1)
        ),
        6 => r.pick(ctr).to_string(),
        7 => format!("({})%7", expr(r, ctr, depth + 1)),
        _ => format!(
            "max({},{})-1",
            expr(r, ctr, depth + 1),
            expr(r, ctr, depth + 1)
        ),
    }
}

fn stmt(r: &mut Rng, out: &mut String, ctr: &[&str], ind: usize) {
    let pad = " ".repeat(ind);
    let i = ctr[0];
    let l = r.pick(&INTS);
    match r.below(18) {
        0 | 1 => {
            let (a, e) = (index(r, ctr), expr(r, ctr, 0));
            let _ = writeln!(out, "{pad}{l}[{a}]={e}");
        }
        2 | 3 => {
            let (a, e) = (index(r, ctr), expr(r, ctr, 0));
            let _ = writeln!(out, "{pad}{l}[{a}]+={e}");
        }
        // recurrences: counting up, counting down, and in floats
        4 => {
            let e = expr(r, ctr, 1);
            let _ = writeln!(out, "{pad}{l}[{i}+1]={l}[{i}]+{e}");
        }
        5 => {
            let _ = writeln!(out, "{pad}{l}[{i}-1]=({l}[{i}]*2+1)%1000");
        }
        6 => {
            let _ = writeln!(out, "{pad}f[{i}+1]=f[{i}]*1.5-f[{i}+1]");
        }
        7 => {
            let e = expr(r, ctr, 0);
            let _ = writeln!(out, "{pad}x+={e}");
        }
        8 => {
            let e = expr(r, ctr, 1);
            let _ = writeln!(out, "{pad}if {e}>{}:break", r.below(12));
        }
        9 => {
            let e = expr(r, ctr, 1);
            let _ = writeln!(out, "{pad}if {e}>{}:continue", r.below(12));
        }
        10 | 11 if ctr.len() == 1 => {
            let lo = r.pick(&["0", "1", "2", "i", "i+1"]);
            let hi = 1 + r.below(6);
            let _ = writeln!(out, "{pad}for j in range({lo},{hi}):");
            for _ in 0..1 + r.below(2) {
                stmt(r, out, &[i, "j"], ind + 1);
            }
        }
        12 | 13 => {
            let (p, q) = (index(r, ctr), index(r, ctr));
            let _ = writeln!(out, "{pad}if s[{p}]==t[{q}]:x+=1");
        }
        14 => {
            let p = index(r, ctr);
            let c = r.pick(&["\"a\"", "\"b\"", "\"é\""]);
            let _ = writeln!(out, "{pad}if s[{p}]!={c}:x+=2");
        }
        // the offset changes: assigned, or the variable of a loop inside
        15 => {
            let _ = writeln!(out, "{pad}w={}", r.below(3));
        }
        16 if ctr.len() == 1 => {
            let _ = writeln!(out, "{pad}for w in range(2):x+=w");
        }
        _ => {
            let (a, e) = (index(r, ctr), expr(r, ctr, 0));
            let _ = writeln!(out, "{pad}{l}[{a}]-={e}");
        }
    }
}

#[derive(PartialEq, Eq)]
struct Outcome {
    /// The exit code, or None for a signal or a timeout.
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Run `cmd` with `input` on stdin and its output in files beside `stem`, for at most `limit`.
fn run(mut cmd: Command, input: &Path, stem: &Path, tag: &str, limit: Duration) -> Outcome {
    let out = stem.with_extension(format!("{tag}.out"));
    let err = stem.with_extension(format!("{tag}.err"));
    let spawned = (|| {
        cmd.stdin(fs::File::open(input)?)
            .stdout(fs::File::create(&out)?)
            .stderr(fs::File::create(&err)?);
        cmd.spawn()
    })();
    let code = match spawned {
        Ok(mut child) => {
            let start = Instant::now();
            loop {
                match child.try_wait() {
                    Ok(Some(st)) => break st.code(),
                    Ok(None) if start.elapsed() < limit => {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break None;
                    }
                }
            }
        }
        Err(e) => {
            let _ = fs::write(&err, format!("could not start: {e}"));
            Some(-1)
        }
    };
    Outcome {
        code,
        stdout: fs::read(&out).unwrap_or_default(),
        stderr: fs::read(&err).unwrap_or_default(),
    }
}

/// What tracing found in one program: loops the candidate versioned, those whose guarded version
/// ran, and of those, how many carry an element and how many read string bytes.
#[derive(Default, Clone, Copy)]
struct Trace {
    versioned: usize,
    ran: usize,
    carried: usize,
    strings: usize,
}

const MARK: &str = "/* guarded list loop */ if (";

fn trace(candidate: &Path, prog: &Path, input: &Path, stem: &Path, cc: &str) -> Option<Trace> {
    let c = stem.with_extension("c");
    let ok = Command::new(candidate)
        .arg("emit-c")
        .arg(prog)
        .arg("-o")
        .arg(&c)
        .stderr(Stdio::null())
        .status()
        .ok()?
        .success();
    if !ok {
        return Some(Trace::default());
    }
    let text = fs::read_to_string(&c).ok()?;
    let lines: Vec<&str> = text.lines().collect();
    let mut patched = String::with_capacity(text.len() + 4096);
    let mut versioned = 0;
    for l in &lines {
        if l.contains(MARK) && l.ends_with(") {") {
            versioned += 1;
            patched.push_str(l);
            patched.push_str(" fprintf(stderr, \"guarded at %d\\n\", __LINE__);\n");
        } else {
            patched.push_str(l);
            patched.push('\n');
        }
    }
    let tc = stem.with_extension("t.c");
    let exe = stem.with_extension("t");
    fs::write(&tc, patched).ok()?;
    let built = Command::new(cc)
        .args(["-O1", "-std=gnu11", "-w", "-ffp-contract=off"])
        .arg(&tc)
        .arg("-o")
        .arg(&exe)
        .arg("-lm")
        .status()
        .ok()?
        .success();
    if !built {
        return None;
    }
    let o = run(
        Command::new(&exe),
        input,
        stem,
        "t",
        Duration::from_secs(30),
    );
    let mut seen: Vec<usize> = String::from_utf8_lossy(&o.stderr)
        .lines()
        .filter_map(|l| l.strip_prefix("guarded at ")?.trim().parse().ok())
        .collect();
    seen.sort_unstable();
    seen.dedup();
    let mut t = Trace {
        versioned,
        ran: seen.len(),
        ..Trace::default()
    };
    for line in seen {
        // __LINE__ counts from 1; the line after a guard holds a carried element's first load
        let guard = lines.get(line - 1).copied().unwrap_or("");
        let next = lines.get(line).copied().unwrap_or("").trim_start();
        t.strings += usize::from(guard.contains("str_is_ascii("));
        t.carried += usize::from(next.starts_with("if (") && next.contains(")->data["));
    }
    for p in [&c, &tc, &exe] {
        let _ = fs::remove_file(p);
    }
    Some(t)
}

/// One program's result: whether both compilers agreed, the reference's exit code, and the
/// candidate's trace when asked for.
struct Checked {
    k: usize,
    same: bool,
    code: Option<i32>,
    trace: Option<Trace>,
}

struct Args {
    reference: PathBuf,
    candidate: PathBuf,
    seed: u64,
    count: usize,
    jobs: usize,
    dir: Option<PathBuf>,
    trace: bool,
}

fn args() -> Result<Args, String> {
    let mut a = Args {
        reference: PathBuf::new(),
        candidate: PathBuf::new(),
        seed: 1,
        count: 500,
        jobs: std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).max(1)),
        dir: None,
        trace: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        if k == "--trace" {
            a.trace = true;
            continue;
        }
        let v = it.next().ok_or(format!("{k} needs a value"))?;
        let num = |v: &str| {
            v.parse::<u64>()
                .map_err(|_| format!("{k}: not a number: {v}"))
        };
        match k.as_str() {
            "--reference" => a.reference = v.into(),
            "--candidate" => a.candidate = v.into(),
            "--seed" => a.seed = num(&v)?,
            "--count" => a.count = num(&v)? as usize,
            "--jobs" => a.jobs = (num(&v)? as usize).max(1),
            "--dir" => a.dir = Some(v.into()),
            _ => return Err(format!("unknown option {k}")),
        }
    }
    if a.reference.as_os_str().is_empty() || a.candidate.as_os_str().is_empty() {
        return Err(
            "usage: guardfuzz --reference THORN --candidate THORN [--seed N] [--count N] \
                    [--jobs N] [--dir DIR] [--trace]"
                .into(),
        );
    }
    Ok(a)
}

fn main() -> ExitCode {
    let a = match args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let dir = a
        .dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(format!("bench/.work/guardfuzz/seed-{}", a.seed)));
    if let Err(e) = fs::create_dir_all(&dir) {
        eprintln!("{}: {e}", dir.display());
        return ExitCode::from(2);
    }
    let mut rng = Rng(a.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    for k in 0..a.count {
        let prog = program(&mut rng);
        let n = rng.below(13);
        let stem = dir.join(format!("p{k}"));
        if fs::write(stem.with_extension("th"), prog)
            .and_then(|()| fs::write(stem.with_extension("in"), format!("{n}\n")))
            .is_err()
        {
            eprintln!("cannot write {}", stem.display());
            return ExitCode::from(2);
        }
    }
    let cc = std::env::var("CC").unwrap_or_else(|_| "gcc".into());
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Checked>> = Mutex::new(vec![]);
    let limit = Duration::from_secs(60);
    std::thread::scope(|s| {
        for _ in 0..a.jobs {
            s.spawn(|| loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                if k >= a.count {
                    break;
                }
                let stem = dir.join(format!("p{k}"));
                let (prog, input) = (stem.with_extension("th"), stem.with_extension("in"));
                let go = |bin: &Path, tag| {
                    let mut c = Command::new(bin);
                    c.arg("run").arg(&prog);
                    run(c, &input, &stem, tag, limit)
                };
                let reference = go(&a.reference, "ref");
                let candidate = go(&a.candidate, "cand");
                let traced = a
                    .trace
                    .then(|| trace(&a.candidate, &prog, &input, &stem, &cc))
                    .flatten();
                let same = reference == candidate;
                results.lock().expect("results").push(Checked {
                    k,
                    same,
                    code: reference.code,
                    trace: traced,
                });
            });
        }
    });
    let mut results = results.into_inner().expect("results");
    results.sort_by_key(|r| r.k);
    let mut codes: Vec<(Option<i32>, usize)> = vec![];
    for r in &results {
        match codes.iter_mut().find(|(c, _)| *c == r.code) {
            Some(e) => e.1 += 1,
            None => codes.push((r.code, 1)),
        }
    }
    codes.sort();
    let differ: Vec<usize> = results.iter().filter(|r| !r.same).map(|r| r.k).collect();
    println!(
        "guardfuzz: seed {}, {} programs in {}",
        a.seed,
        a.count,
        dir.display()
    );
    let codes: Vec<String> = codes
        .iter()
        .map(|(c, n)| match c {
            Some(c) => format!("{c}: {n}"),
            None => format!("signal or timeout: {n}"),
        })
        .collect();
    println!("reference exit codes: {}", codes.join(", "));
    if a.trace {
        let (mut t, mut programs, mut failed) = (Trace::default(), 0, 0);
        for r in &results {
            match r.trace {
                Some(x) => {
                    t.versioned += x.versioned;
                    t.ran += x.ran;
                    t.carried += x.carried;
                    t.strings += x.strings;
                    programs += usize::from(x.ran > 0);
                }
                None => failed += 1,
            }
        }
        println!(
            "candidate: {} loops versioned; {} ran unchecked ({} carrying an element, {} reading \
             string bytes) in {} programs{}",
            t.versioned,
            t.ran,
            t.carried,
            t.strings,
            programs,
            if failed > 0 {
                format!("; {failed} programs could not be traced")
            } else {
                String::new()
            }
        );
    }
    println!("programs that differ: {}", differ.len());
    for k in differ.iter().take(10) {
        println!("  {}", dir.join(format!("p{k}.th")).display());
    }
    if differ.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
