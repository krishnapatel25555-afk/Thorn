//! Phase 4 scorecard: the run time, peak memory and build time of every benchmark task, built by
//! one or more Thorn compilers and by the C++ and Rust baselines, with runs measured as whole
//! processes on the large input.
//!
//! ```text
//! cargo build --release -p thorn-scorecard
//! nice -n 10 target/release/scorecard --pin 4 [--rounds 11] [--build-rounds 3] [-t 07 ...]
//!     [--suite phase1|phase4] [--thorn LABEL=PATH[,FLAG...] ...] [--no-rust] [--json OUT.json]
//!     [--md OUT.md]
//! ```
//!
//! Tasks come from `bench/tasks` (suite `phase1`, the frozen Phase 1 corpus) and
//! `bench/tasks-phase4` (suite `phase4`, larger tasks added in Phase 4); `--suite` picks one.
//!
//! Builds use the same commands as `bench/run.py`: `thorn build`, `$CXX` (else clang++ or g++)
//! with `-O2 -std=c++17`, and `rustc -C opt-level=3`. Without `--thorn`, the Thorn build is this
//! checkout's `target/release/thorn`, labelled `th`. `--thorn base=/other/thorn` adds another
//! compiler, and flags after a comma go to its `thorn build` (`new=target/release/thorn,--v1`).
//! `--exe-dir LABEL=DIR` adds executables built some other way, one per task named after it
//! (`DIR/07-anagrams`), for experiments such as hand-edited generated C.
//!
//! Each program is built `--build-rounds` times (default 3) in a fresh random order, and the
//! median wall time of its builds is its build time. Every Thorn build starts with an empty
//! executable cache but keeps the compiled runtime, which a compiler that has one builds once per
//! C compiler and flags, as Rust's and C++'s standard libraries come compiled. Each Thorn compiler
//! first builds the first task once with both caches empty; that time, which includes compiling
//! the runtime, is reported as `first_build_ms`. `rustc` may use several threads, so builds run
//! before `--pin` pins this process, and so every run, to one CPU; `taskset` instead would pin the
//! builds too.
//!
//! Every build of a task runs once as a warmup, then once per round in a fresh random order.
//! Each run reads `tests/3.in` as a file and writes its output to a file, which must match
//! `tests/3.out` up to trailing whitespace (as `bench/run.py` compares) after every run.
//!
//! Wall time is measured around fork, exec and wait. Peak memory is the kernel's maximum
//! resident set size for the child (`wait4`). The child is forked, not spawned with vfork, and
//! this process holds no large buffers, so the peak counts the benchmark's own pages rather than
//! this process's; `true` is measured first as the floor for a dynamically linked C program.
//! A task meets a baseline on time when its median wall time is at most the baseline's, on memory
//! when its median peak is, and on build time when its median build is. Only Unix is supported.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Args {
    rounds: usize,
    seed: u64,
    tasks: Vec<String>,
    thorns: Vec<ThornBuild>,
    /// Prebuilt executables, one per task, named after the task: (label, directory).
    prebuilt: Vec<(String, PathBuf)>,
    rust: bool,
    json: Option<PathBuf>,
    md: Option<PathBuf>,
    max_busy: f64,
    /// Cold builds of each program; 0 builds once without timing.
    build_rounds: usize,
    suites: Vec<String>,
    /// The CPU the runs are pinned to, after the builds.
    pin: Option<usize>,
}

#[derive(Clone)]
struct ThornBuild {
    label: String,
    compiler: PathBuf,
    flags: Vec<String>,
}

fn usage() -> ! {
    eprintln!(
        "usage: scorecard [--rounds N] [--build-rounds N] [--seed N] [-t TASK]... [--suite NAME]...\n\
         \x20                [--thorn LABEL=PATH[,FLAG...]]... [--exe-dir LABEL=DIR]... [--no-rust]\n\
         \x20                [--pin CPU] [--json OUT] [--md OUT] [--max-busy PERCENT]"
    );
    std::process::exit(2)
}

fn parse_args() -> Args {
    let mut a = Args {
        rounds: 11,
        seed: 34501,
        tasks: Vec::new(),
        thorns: Vec::new(),
        prebuilt: Vec::new(),
        rust: true,
        json: None,
        md: None,
        max_busy: 25.0,
        build_rounds: 3,
        suites: Vec::new(),
        pin: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = || it.next().unwrap_or_else(|| usage());
        match arg.as_str() {
            "--rounds" => a.rounds = value().parse().unwrap_or_else(|_| usage()),
            "--seed" => a.seed = value().parse().unwrap_or_else(|_| usage()),
            "-t" | "--task" => a.tasks.push(value()),
            "--thorn" => {
                let v = value();
                let (label, rest) = v.split_once('=').unwrap_or_else(|| usage());
                let mut parts = rest.split(',');
                let compiler = PathBuf::from(parts.next().unwrap_or_else(|| usage()));
                a.thorns.push(ThornBuild {
                    label: label.to_string(),
                    compiler,
                    flags: parts.map(String::from).collect(),
                });
            }
            "--exe-dir" => {
                let v = value();
                let (label, dir) = v.split_once('=').unwrap_or_else(|| usage());
                a.prebuilt.push((label.to_string(), PathBuf::from(dir)));
            }
            "--no-rust" => a.rust = false,
            "--json" => a.json = Some(PathBuf::from(value())),
            "--md" => a.md = Some(PathBuf::from(value())),
            "--max-busy" => a.max_busy = value().parse().unwrap_or_else(|_| usage()),
            "--build-rounds" => a.build_rounds = value().parse().unwrap_or_else(|_| usage()),
            "--suite" => a.suites.push(value()),
            "--pin" => a.pin = Some(value().parse().unwrap_or_else(|_| usage())),
            _ => usage(),
        }
    }
    if a.rounds < 3 {
        eprintln!("use at least three rounds");
        usage();
    }
    if a.thorns.is_empty() {
        a.thorns.push(ThornBuild {
            label: "th".into(),
            compiler: root().join("target/release/thorn"),
            flags: Vec::new(),
        });
    }
    a
}

/// Compare outputs the way bench/run.py does: trailing whitespace is ignored at the end of every
/// line and at the end of the output. This streams, so no output is held in memory.
#[derive(Default)]
struct Normalised {
    hash: u64,
    len: u64,
    pending_ws: Vec<u8>,
    pending_newlines: u64,
}

impl Normalised {
    fn new() -> Self {
        Normalised {
            hash: 0xcbf2_9ce4_8422_2325,
            ..Default::default()
        }
    }
    fn emit(&mut self, b: u8) {
        self.hash = (self.hash ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        self.len += 1;
    }
    fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if b == b'\n' {
                self.pending_ws.clear();
                self.pending_newlines += 1;
            } else if matches!(b, b' ' | b'\t' | b'\r' | 0x0b | 0x0c) {
                self.pending_ws.push(b);
            } else {
                for _ in 0..self.pending_newlines {
                    self.emit(b'\n');
                }
                self.pending_newlines = 0;
                let ws = std::mem::take(&mut self.pending_ws);
                for &w in &ws {
                    self.emit(w);
                }
                self.pending_ws = ws;
                self.pending_ws.clear();
                self.emit(b);
            }
        }
    }
    fn finish(self) -> (u64, u64) {
        (self.hash, self.len)
    }
}

fn fingerprint(path: &Path) -> io::Result<(u64, u64)> {
    let mut f = File::open(path)?;
    let mut buf = [0u8; 1 << 16];
    let mut n = Normalised::new();
    loop {
        let k = f.read(&mut buf)?;
        if k == 0 {
            return Ok(n.finish());
        }
        n.feed(&buf[..k]);
    }
}

struct Sample {
    wall_ns: u64,
    cpu_ns: u64,
    rss_kib: u64,
}

#[cfg(unix)]
mod child {
    use super::Sample;
    use std::fs::File;
    use std::io;
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    #[repr(C)]
    #[derive(Default)]
    struct Timeval {
        sec: i64,
        usec: i64,
    }

    /// `struct rusage` on 64-bit Linux and macOS: two timevals, then fourteen longs.
    #[repr(C)]
    #[derive(Default)]
    struct Rusage {
        utime: Timeval,
        stime: Timeval,
        maxrss: i64,
        rest: [i64; 13],
    }

    extern "C" {
        fn wait4(pid: i32, status: *mut i32, options: i32, rusage: *mut Rusage) -> i32;
    }

    #[cfg(target_os = "linux")]
    extern "C" {
        fn sched_setaffinity(pid: i32, size: usize, mask: *const u64) -> i32;
    }

    /// Pin this process, and so every process it starts afterwards, to one CPU.
    #[cfg(target_os = "linux")]
    pub fn pin(cpu: usize) -> io::Result<()> {
        if cpu >= 1024 {
            return Err(io::Error::other("CPU number too large"));
        }
        let mut mask = [0u64; 16];
        mask[cpu / 64] |= 1 << (cpu % 64);
        // SAFETY: the mask is a valid 1024-bit cpu_set_t, and pid 0 is this process.
        if unsafe { sched_setaffinity(0, std::mem::size_of_val(&mask), mask.as_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    pub fn pin(_: usize) -> io::Result<()> {
        Err(io::Error::other("--pin needs Linux; use taskset instead"))
    }

    /// Run `exe` with stdin from `input` and stdout to `output`; Err on a nonzero exit.
    pub fn run(exe: &Path, input: &Path, output: &Path) -> io::Result<Sample> {
        let mut cmd = Command::new(exe);
        cmd.stdin(File::open(input)?)
            .stdout(File::create(output)?)
            .stderr(Stdio::null());
        // Any pre_exec hook makes the standard library fork instead of using vfork or
        // posix_spawn. A vforked child shares this process's address space until exec, and the
        // kernel would then count this process's resident pages as the child's peak.
        // SAFETY: the hook does nothing, so it is async-signal-safe.
        unsafe {
            cmd.pre_exec(|| Ok(()));
        }
        let start = Instant::now();
        let child = cmd.spawn()?;
        let pid = child.id() as i32;
        let mut status = 0i32;
        let mut ru = Rusage::default();
        loop {
            // SAFETY: pid is our child, and status and ru are valid for writes.
            let r = unsafe { wait4(pid, &mut status, 0, &mut ru) };
            if r == pid {
                break;
            }
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
        let wall = start.elapsed();
        drop(child);
        if status != 0 {
            return Err(io::Error::other(format!(
                "{} exited with status {status:#x}",
                exe.display()
            )));
        }
        let us = |t: &Timeval| (t.sec as u64) * 1_000_000 + t.usec as u64;
        let rss = if cfg!(target_os = "macos") {
            ru.maxrss as u64 / 1024
        } else {
            ru.maxrss as u64
        };
        Ok(Sample {
            wall_ns: wall.as_nanos() as u64,
            cpu_ns: (us(&ru.utime) + us(&ru.stime)) * 1000,
            rss_kib: rss,
        })
    }
}

#[cfg(not(unix))]
mod child {
    use super::Sample;
    use std::io;
    use std::path::Path;
    pub fn run(_: &Path, _: &Path, _: &Path) -> io::Result<Sample> {
        Err(io::Error::other(
            "the scorecard measures peak memory on Unix only",
        ))
    }
    pub fn pin(_: usize) -> io::Result<()> {
        Err(io::Error::other("the scorecard runs on Unix only"))
    }
}

/// xorshift64*: a small deterministic generator for the run order.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

/// Whole-machine busy percent over `ms` milliseconds, from /proc/stat (Linux only).
fn busy_percent(ms: u64) -> Option<f64> {
    fn ticks() -> Option<(u64, u64)> {
        let s = fs::read_to_string("/proc/stat").ok()?;
        let f: Vec<u64> = s
            .lines()
            .next()?
            .split_whitespace()
            .skip(1)
            .take(8)
            .filter_map(|x| x.parse().ok())
            .collect();
        if f.len() < 8 {
            return None;
        }
        let total: u64 = f.iter().sum();
        Some((total - f[3] - f[4], total))
    }
    let a = ticks()?;
    std::thread::sleep(std::time::Duration::from_millis(ms));
    let b = ticks()?;
    (b.1 > a.1).then(|| 100.0 * (b.0 - a.0) as f64 / (b.1 - a.1) as f64)
}

fn checked(cmd: &mut Command, what: &str) -> Result<(), String> {
    let out = cmd
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{what}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "{what} failed:\n{}",
            &err[err.len().saturating_sub(2000)..]
        ));
    }
    Ok(())
}

fn version(argv: &[&str]) -> String {
    Command::new(argv[0])
        .args(&argv[1..])
        .arg("--version")
        .output()
        .ok()
        .and_then(|o| {
            let s = String::from_utf8_lossy(if o.stdout.is_empty() {
                &o.stderr
            } else {
                &o.stdout
            })
            .lines()
            .next()
            .map(String::from);
            s
        })
        .unwrap_or_else(|| "unknown".into())
}

fn cxx() -> String {
    if let Ok(c) = std::env::var("CXX") {
        return c;
    }
    for c in ["clang++", "g++"] {
        if Command::new(c).arg("--version").output().is_ok() {
            return c.into();
        }
    }
    "c++".into()
}

struct Task {
    name: String,
    suite: &'static str,
    dir: PathBuf,
    input: PathBuf,
    expected: (u64, u64),
}

/// The task directories: (suite, directory, how to make its large inputs).
const SUITES: [(&str, &str, &str); 2] = [
    ("phase1", "bench/tasks", "python bench/prepare_large.py"),
    (
        "phase4",
        "bench/tasks-phase4",
        "cargo run --release -p thorn-scorecard --bin gen-inputs",
    ),
];

fn tasks(selected: &[String], suites: &[String]) -> Result<Vec<Task>, String> {
    let mut out = Vec::new();
    for (suite, rel, prepare) in SUITES {
        if !suites.is_empty() && !suites.iter().any(|s| s == suite) {
            continue;
        }
        let dir = root().join(rel);
        if !dir.is_dir() {
            continue;
        }
        let mut names: Vec<String> = fs::read_dir(&dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().join("sol.th").is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| selected.is_empty() || selected.iter().any(|s| n.starts_with(s.as_str())))
            .collect();
        names.sort();
        for name in names {
            let d = dir.join(&name);
            let input = d.join("tests/3.in");
            let out_file = d.join("tests/3.out");
            if !input.is_file() || !out_file.is_file() {
                return Err(format!(
                    "{name}: missing tests/3.in or 3.out; run {prepare}"
                ));
            }
            let expected =
                fingerprint(&out_file).map_err(|e| format!("{}: {e}", out_file.display()))?;
            out.push(Task {
                name,
                suite,
                dir: d,
                input,
                expected,
            });
        }
    }
    Ok(out)
}

struct Stats {
    median: f64,
    min: f64,
    p25: f64,
    p75: f64,
}

fn stats(xs: &[f64]) -> Stats {
    let mut v = xs.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let q = |p: f64| {
        let pos = p * (v.len() - 1) as f64;
        let (lo, hi) = (pos.floor() as usize, pos.ceil() as usize);
        v[lo] + (v[hi] - v[lo]) * (pos - lo as f64)
    };
    Stats {
        median: q(0.5),
        min: v[0],
        p25: q(0.25),
        p75: q(0.75),
    }
}

fn geomean(xs: &[f64]) -> f64 {
    (xs.iter().map(|x| x.ln()).sum::<f64>() / xs.len() as f64).exp()
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn main() {
    if let Err(e) = real_main() {
        eprintln!("scorecard: {e}");
        std::process::exit(1);
    }
}

fn real_main() -> Result<(), String> {
    let args = parse_args();
    let tasks = tasks(&args.tasks, &args.suites)?;
    if tasks.is_empty() {
        return Err("no matching tasks".into());
    }
    let work = std::env::temp_dir().join(format!("thorn-scorecard-{}", std::process::id()));
    // Private whatever the umask: thorn refuses a build cache under a directory others can write.
    #[cfg(unix)]
    let builder = {
        let mut b = fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        b
    };
    #[cfg(not(unix))]
    let builder = fs::DirBuilder::new();
    builder
        .create(&work)
        .map_err(|e| format!("{}: {e}", work.display()))?;
    let result = measure(&args, &tasks, &work);
    let _ = fs::remove_dir_all(&work);
    result
}

/// The builds compared with the baselines: every Thorn compiler, then every prebuilt directory.
fn compared(args: &Args) -> Vec<String> {
    let mut v: Vec<String> = args.thorns.iter().map(|t| t.label.clone()).collect();
    v.extend(args.prebuilt.iter().map(|(l, _)| l.clone()));
    v
}

/// One Thorn build against one baseline, over all tasks.
#[derive(Default)]
struct Versus {
    time: Vec<f64>,
    memory: Vec<f64>,
    build: Vec<f64>,
    /// At or below the baseline on run time and peak memory.
    both: Vec<String>,
    /// ... and on build time.
    all: Vec<String>,
    time_ok: usize,
    memory_ok: usize,
    build_ok: usize,
    worst_time: (f64, String),
    worst_memory: (f64, String),
}

fn baseline_name(b: &str) -> &'static str {
    if b == "cpp" {
        "C++"
    } else {
        "Rust"
    }
}

fn build_command(
    args: &Args,
    cxx: &str,
    label: &str,
    task: &Task,
    exe: &Path,
    cache: &Path,
) -> Command {
    match label {
        "cpp" => {
            let mut c = Command::new(cxx);
            c.args(["-O2", "-std=c++17", "-o"])
                .arg(exe)
                .arg(task.dir.join("sol.cpp"));
            c
        }
        "rs" => {
            let mut c = Command::new("rustc");
            c.args(["--edition", "2021", "-C", "opt-level=3", "-o"])
                .arg(exe)
                .arg(task.dir.join("sol.rs"));
            c
        }
        _ => {
            let t = args
                .thorns
                .iter()
                .find(|t| t.label == label)
                .expect("every compiled label is a Thorn build or a baseline");
            let mut c = Command::new(&t.compiler);
            c.arg("build")
                .args(&t.flags)
                .arg(task.dir.join("sol.th"))
                .arg("-o")
                .arg(exe)
                .env("THORN_CACHE", cache);
            c
        }
    }
}

fn measure(args: &Args, tasks: &[Task], work: &Path) -> Result<(), String> {
    let cxx = cxx();
    // Builds made here, then all builds: label -> executable per task.
    let mut compiled: Vec<String> = args.thorns.iter().map(|t| t.label.clone()).collect();
    compiled.push("cpp".into());
    if args.rust {
        compiled.push("rs".into());
    }
    let mut labels: Vec<String> = args.thorns.iter().map(|t| t.label.clone()).collect();
    labels.extend(args.prebuilt.iter().map(|(l, _)| l.clone()));
    labels.push("cpp".into());
    if args.rust {
        labels.push("rs".into());
    }
    let baselines: Vec<&str> = if args.rust {
        vec!["cpp", "rs"]
    } else {
        vec!["cpp"]
    };
    let mut rng = Rng(args.seed | 1);
    let mut exes: BTreeMap<(usize, String), PathBuf> = BTreeMap::new();
    let mut build_ms: BTreeMap<(usize, String), Vec<f64>> = BTreeMap::new();
    // Each Thorn compiler's cache; its first build, from nothing, also compiles the runtime.
    let cache_of = |label: &str| work.join(format!("cache-{label}"));
    let mut first_build_ms: BTreeMap<String, f64> = BTreeMap::new();
    for t in &args.thorns {
        let cache = cache_of(&t.label);
        let _ = fs::remove_dir_all(&cache);
        let exe = work.join(format!("first-{}", t.label));
        let mut cmd = build_command(args, &cxx, &t.label, &tasks[0], &exe, &cache);
        let start = Instant::now();
        checked(
            &mut cmd,
            &format!("{}/{} (first build)", tasks[0].name, t.label),
        )?;
        first_build_ms.insert(t.label.clone(), start.elapsed().as_secs_f64() * 1e3);
    }
    for (i, task) in tasks.iter().enumerate() {
        for (label, dir) in &args.prebuilt {
            let exe = dir.join(&task.name);
            if !exe.is_file() {
                return Err(format!("{}: no {}", task.name, exe.display()));
            }
            exes.insert((i, label.clone()), exe);
        }
        // Each build starts from nothing (a fresh Thorn cache), in a fresh random order.
        let mut order = compiled.clone();
        for _ in 0..args.build_rounds.max(1) {
            rng.shuffle(&mut order);
            for label in &order {
                let exe = work.join(format!("{i}-{label}"));
                let cache = cache_of(label);
                let _ = fs::remove_dir_all(cache.join("build-v2"));
                let mut cmd = build_command(args, &cxx, label, task, &exe, &cache);
                let start = Instant::now();
                checked(&mut cmd, &format!("{}/{label}", task.name))?;
                if args.build_rounds > 0 {
                    build_ms
                        .entry((i, label.clone()))
                        .or_default()
                        .push(start.elapsed().as_secs_f64() * 1e3);
                }
                exes.insert((i, label.clone()), exe);
            }
        }
    }
    if let Some(cpu) = args.pin {
        child::pin(cpu).map_err(|e| format!("cannot pin the runs to CPU {cpu}: {e}"))?;
    }
    let busy_before: Vec<f64> = (0..3).filter_map(|_| busy_percent(1000)).collect();
    if args.max_busy > 0.0 && busy_before.iter().any(|&b| b > args.max_busy) {
        return Err(format!(
            "machine too busy to time: {busy_before:.1?} percent; retry when it is quieter"
        ));
    }
    let output = work.join("out");
    let floor = child::run(Path::new("/bin/true"), &tasks[0].input, &output)
        .map(|s| s.rss_kib)
        .unwrap_or(0);
    let mut md = String::new();
    let _ = writeln!(
        md,
        "| task | {} |",
        labels
            .iter()
            .map(|l| format!("{l} ms | {l} MiB | {l} build ms"))
            .collect::<Vec<_>>()
            .join(" | ")
    );
    let _ = writeln!(md, "|---|{}", "---:|".repeat(labels.len() * 3));
    let mut json_tasks = Vec::new();
    let mut summary: BTreeMap<(String, String), Versus> = BTreeMap::new();
    for (i, task) in tasks.iter().enumerate() {
        let mut samples: BTreeMap<String, Vec<Sample>> = BTreeMap::new();
        let run_one = |label: &str| -> Result<Sample, String> {
            let exe = &exes[&(i, label.to_string())];
            let s = child::run(exe, &task.input, &output)
                .map_err(|e| format!("{}/{label}: {e}", task.name))?;
            let got = fingerprint(&output).map_err(|e| e.to_string())?;
            if got != task.expected {
                return Err(format!("{}/{label}: wrong output", task.name));
            }
            Ok(s)
        };
        let mut order = labels.clone();
        rng.shuffle(&mut order);
        for l in &order {
            run_one(l)?; // warmup
        }
        let mut orders = Vec::new();
        for _ in 0..args.rounds {
            rng.shuffle(&mut order);
            orders.push(order.clone());
            for l in &order {
                let s = run_one(l)?;
                samples.entry(l.clone()).or_default().push(s);
            }
        }
        let wall =
            |l: &str| -> Vec<f64> { samples[l].iter().map(|s| s.wall_ns as f64 / 1e6).collect() };
        let rss = |l: &str| -> Vec<f64> {
            samples[l]
                .iter()
                .map(|s| s.rss_kib as f64 / 1024.0)
                .collect()
        };
        let med_t = |l: &str| stats(&wall(l)).median;
        let med_m = |l: &str| stats(&rss(l)).median;
        let med_b = |l: &str| build_ms.get(&(i, l.to_string())).map(|v| stats(v).median);
        let mut row = format!("| {} |", task.name);
        for l in &labels {
            let b = med_b(l)
                .map(|b| format!("{b:.0}"))
                .unwrap_or_else(|| "-".into());
            let _ = write!(row, " {:.2} | {:.2} | {b} |", med_t(l), med_m(l));
        }
        let mut line = format!("{:18}", task.name);
        for label in compared(args) {
            let (t, m, bt) = (med_t(&label), med_m(&label), med_b(&label));
            let _ = write!(line, " {label}: {t:7.2} ms {m:6.2} MiB");
            if let Some(bt) = bt {
                let _ = write!(line, " {bt:4.0} ms build");
            }
            for base in &baselines {
                let (ct, cm, cb) = (med_t(base), med_m(base), med_b(base));
                let v = summary
                    .entry((label.clone(), base.to_string()))
                    .or_default();
                let (tr, mr) = (t / ct, m / cm);
                v.time.push(tr);
                v.memory.push(mr);
                let (time_ok, memory_ok) = (t <= ct, m <= cm);
                v.time_ok += time_ok as usize;
                v.memory_ok += memory_ok as usize;
                if tr > v.worst_time.0 {
                    v.worst_time = (tr, task.name.clone());
                }
                if mr > v.worst_memory.0 {
                    v.worst_memory = (mr, task.name.clone());
                }
                let mut build_text = String::new();
                let mut build_ok = None;
                if let (Some(bt), Some(cb)) = (bt, cb) {
                    v.build.push(bt / cb);
                    v.build_ok += (bt <= cb) as usize;
                    build_ok = Some(bt <= cb);
                    build_text = format!(" {:.2}x build", bt / cb);
                }
                let mark = if time_ok && memory_ok {
                    v.both.push(task.name.clone());
                    if build_ok == Some(true) {
                        v.all.push(task.name.clone());
                        " ALL"
                    } else {
                        " BOTH"
                    }
                } else {
                    ""
                };
                let _ = write!(
                    line,
                    " | vs {} {tr:.2}x {mr:.2}x{build_text}{mark}",
                    baseline_name(base)
                );
            }
        }
        for base in &baselines {
            let b = med_b(base)
                .map(|b| format!(" {b:.0} ms build"))
                .unwrap_or_default();
            let _ = write!(
                line,
                " | {base} {:.2} ms {:.2} MiB{b}",
                med_t(base),
                med_m(base)
            );
        }
        println!("{line}");
        let _ = writeln!(md, "{row}");
        let mut j = format!(
            "{{\"task\": {}, \"suite\": {}, \"orders\": [",
            json_str(&task.name),
            json_str(task.suite)
        );
        j.push_str(
            &orders
                .iter()
                .map(|o| {
                    format!(
                        "[{}]",
                        o.iter().map(|l| json_str(l)).collect::<Vec<_>>().join(", ")
                    )
                })
                .collect::<Vec<_>>()
                .join(", "),
        );
        j.push_str("], \"builds\": {");
        let builds: Vec<String> = labels
            .iter()
            .map(|l| {
                let s = &samples[l];
                let list = |f: &dyn Fn(&Sample) -> u64| {
                    s.iter().map(|x| f(x).to_string()).collect::<Vec<_>>().join(", ")
                };
                let st = stats(&wall(l));
                let build = match build_ms.get(&(i, l.clone())) {
                    Some(v) => format!(
                        ", \"build_ms_median\": {:.2}, \"build_ms\": [{}]",
                        stats(v).median,
                        v.iter().map(|x| format!("{x:.2}")).collect::<Vec<_>>().join(", ")
                    ),
                    None => String::new(),
                };
                format!(
                    "{}: {{\"wall_ms_median\": {:.4}, \"wall_ms_min\": {:.4}, \"wall_ms_p25\": {:.4}, \
                     \"wall_ms_p75\": {:.4}, \"rss_mib_median\": {:.4}, \"wall_ns\": [{}], \
                     \"cpu_ns\": [{}], \"rss_kib\": [{}]{build}}}",
                    json_str(l),
                    st.median,
                    st.min,
                    st.p25,
                    st.p75,
                    stats(&rss(l)).median,
                    list(&|x| x.wall_ns),
                    list(&|x| x.cpu_ns),
                    list(&|x| x.rss_kib)
                )
            })
            .collect();
        j.push_str(&builds.join(", "));
        j.push_str("}}");
        json_tasks.push(j);
    }
    let busy_after: Vec<f64> = (0..2).filter_map(|_| busy_percent(1000)).collect();
    println!(
        "\nfloor: /bin/true peaks at {:.2} MiB; machine busy {busy_before:.1?} before, {busy_after:.1?} after",
        floor as f64 / 1024.0
    );
    let n = tasks.len();
    let mut sums = Vec::new();
    for label in compared(args) {
        let mut per_base = Vec::new();
        for base in &baselines {
            let v = &summary[&(label.clone(), base.to_string())];
            let name = baseline_name(base);
            let mut s = format!(
                "{label} vs {name}: at or below on time and memory in {}/{n} tasks ({}); time {}/{n}, \
                 memory {}/{n}",
                v.both.len(),
                v.both.join(", "),
                v.time_ok,
                v.memory_ok
            );
            if !v.build.is_empty() {
                let _ = write!(
                    s,
                    "; build time {}/{n}; all three in {}/{n}",
                    v.build_ok,
                    v.all.len()
                );
            }
            let _ = write!(
                s,
                "; geometric mean {:.3}x time, {:.3}x memory",
                geomean(&v.time),
                geomean(&v.memory)
            );
            if !v.build.is_empty() {
                let _ = write!(s, ", {:.3}x build time", geomean(&v.build));
            }
            let _ = write!(
                s,
                "; worst {:.2}x time ({}), {:.2}x memory ({})",
                v.worst_time.0, v.worst_time.1, v.worst_memory.0, v.worst_memory.1
            );
            println!("{s}");
            let _ = writeln!(md, "\n{s}");
            let names = |xs: &[String]| {
                xs.iter()
                    .map(|b| json_str(b))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            per_base.push(format!(
                "{}: {{\"both\": [{}], \"all\": [{}], \"time_ok\": {}, \"memory_ok\": {}, \
                 \"build_ok\": {}, \"geomean_time\": {:.5}, \"geomean_memory\": {:.5}, \
                 \"geomean_build\": {}, \"worst_time\": [{:.4}, {}], \"worst_memory\": [{:.4}, {}]}}",
                json_str(base),
                names(&v.both),
                names(&v.all),
                v.time_ok,
                v.memory_ok,
                v.build_ok,
                geomean(&v.time),
                geomean(&v.memory),
                if v.build.is_empty() {
                    "null".to_string()
                } else {
                    format!("{:.5}", geomean(&v.build))
                },
                v.worst_time.0,
                json_str(&v.worst_time.1),
                v.worst_memory.0,
                json_str(&v.worst_memory.1)
            ));
        }
        sums.push(format!("{}: {{{}}}", json_str(&label), per_base.join(", ")));
    }
    if let Some(path) = &args.md {
        fs::write(path, &md).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    if let Some(path) = &args.json {
        let thorns: Vec<String> = args
            .thorns
            .iter()
            .map(|t| {
                format!(
                    "{}: {{\"compiler\": {}, \"flags\": [{}], \"version\": {}, \"first_build_ms\": {:.2}}}",
                    json_str(&t.label),
                    json_str(&t.compiler.display().to_string()),
                    t.flags
                        .iter()
                        .map(|f| json_str(f))
                        .collect::<Vec<_>>()
                        .join(", "),
                    json_str(&version(&[&t.compiler.display().to_string()])),
                    first_build_ms.get(&t.label).copied().unwrap_or(f64::NAN)
                )
            })
            .collect();
        let doc = format!(
            "{{\"schema\": 2, \"rounds\": {}, \"build_rounds\": {}, \"seed\": {}, \"pinned_cpu\": {}, \
             \"floor_true_kib\": {floor}, \"busy_before\": {busy_before:?}, \"busy_after\": {busy_after:?}, \
             \"cxx\": {}, \"rustc\": {}, \"thorn\": {{{}}}, \"summary\": {{{}}}, \"tasks\": [\n{}\n]}}\n",
            args.rounds,
            args.build_rounds,
            args.seed,
            args.pin.map(|c| c.to_string()).unwrap_or_else(|| "null".into()),
            json_str(&format!("{cxx}: {}", version(&[&cxx]))),
            json_str(&version(&["rustc"])),
            thorns.join(", "),
            sums.join(", "),
            json_tasks.join(",\n")
        );
        fs::write(path, doc).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Normalised;

    fn norm(s: &str) -> (u64, u64) {
        let mut n = Normalised::new();
        n.feed(s.as_bytes());
        n.finish()
    }

    #[test]
    fn ignores_trailing_whitespace_like_run_py() {
        assert_eq!(norm("a b\nc\n"), norm("a b  \nc\n\n\n"));
        assert_eq!(norm("a\r\nb\r\n"), norm("a\nb"));
        assert_ne!(norm("a b\nc"), norm("a  b\nc"));
        assert_ne!(norm(" a"), norm("a"));
        assert_ne!(norm("a\n\nb"), norm("a\nb"));
        assert_eq!(norm(""), norm("\n \n\t"));
    }
}
