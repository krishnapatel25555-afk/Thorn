//! Phase 4 scorecard: the run time and peak memory of every benchmark task, built by one or more
//! Thorn compilers and by the C++ and Rust baselines, measured as whole processes on the large input.
//!
//! ```text
//! cargo build --release -p thorn-scorecard
//! nice -n 10 taskset -c 2 target/release/scorecard [--rounds 11] [-t 07 ...]
//!     [--thorn LABEL=PATH[,FLAG...] ...] [--no-rust] [--json OUT.json] [--md OUT.md]
//! ```
//!
//! Builds use the same commands as `bench/run.py`: `thorn build`, `$CXX` (else clang++ or g++)
//! with `-O2 -std=c++17`, and `rustc -C opt-level=3`. Without `--thorn`, the Thorn build is this
//! checkout's `target/release/thorn`, labelled `th`. `--thorn base=/other/thorn` adds another
//! compiler, and flags after a comma go to its `thorn build` (`new=target/release/thorn,--v1`).
//! `--exe-dir LABEL=DIR` adds executables built some other way, one per task named after it
//! (`DIR/07-anagrams`), for experiments such as hand-edited generated C.
//!
//! Every build of a task runs once as a warmup, then once per round in a fresh random order.
//! Each run reads `tests/3.in` as a file and writes its output to a file, which must match
//! `tests/3.out` up to trailing whitespace (as `bench/run.py` compares) after every run.
//!
//! Wall time is measured around fork, exec and wait. Peak memory is the kernel's maximum
//! resident set size for the child (`wait4`). The child is forked, not spawned with vfork, and
//! this process holds no large buffers, so the peak counts the benchmark's own pages rather than
//! this process's; `true` is measured first as the floor for a dynamically linked C program.
//! A task meets C++ on time when its median wall time is at most C++'s, and on memory when its
//! median peak is at most C++'s. Only Unix is supported.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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
}

#[derive(Clone)]
struct ThornBuild {
    label: String,
    compiler: PathBuf,
    flags: Vec<String>,
}

fn usage() -> ! {
    eprintln!(
        "usage: scorecard [--rounds N] [--seed N] [-t TASK]... [--thorn LABEL=PATH[,FLAG...]]...\n\
         \x20                [--exe-dir LABEL=DIR]... [--no-rust] [--json OUT] [--md OUT] [--max-busy PERCENT]"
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
    dir: PathBuf,
    input: PathBuf,
    expected: (u64, u64),
}

fn tasks(selected: &[String]) -> Result<Vec<Task>, String> {
    let dir = root().join("bench/tasks");
    let mut names: Vec<String> = fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| selected.is_empty() || selected.iter().any(|s| n.starts_with(s.as_str())))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let d = dir.join(&name);
            let input = d.join("tests/3.in");
            let out = d.join("tests/3.out");
            if !input.is_file() || !out.is_file() {
                return Err(format!(
                    "{name}: missing tests/3.in or 3.out; run python bench/prepare_large.py"
                ));
            }
            let expected = fingerprint(&out).map_err(|e| format!("{}: {e}", out.display()))?;
            Ok(Task {
                name,
                dir: d,
                input,
                expected,
            })
        })
        .collect()
}

/// Per Thorn build: time and memory ratios to C++, the tasks at or below C++ on both, and how
/// many tasks meet C++ on time and on memory.
type Summary = (Vec<f64>, Vec<f64>, Vec<String>, usize, usize);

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
    let tasks = tasks(&args.tasks)?;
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

/// The builds compared with C++: every Thorn compiler, then every prebuilt directory.
fn compared(args: &Args) -> Vec<String> {
    let mut v: Vec<String> = args.thorns.iter().map(|t| t.label.clone()).collect();
    v.extend(args.prebuilt.iter().map(|(l, _)| l.clone()));
    v
}

fn measure(args: &Args, tasks: &[Task], work: &Path) -> Result<(), String> {
    let cxx = cxx();
    // Builds: label -> how to make it from a task directory.
    let mut labels: Vec<String> = args.thorns.iter().map(|t| t.label.clone()).collect();
    labels.extend(args.prebuilt.iter().map(|(l, _)| l.clone()));
    labels.push("cpp".into());
    if args.rust {
        labels.push("rs".into());
    }
    let mut exes: BTreeMap<(usize, String), PathBuf> = BTreeMap::new();
    for (i, task) in tasks.iter().enumerate() {
        for t in &args.thorns {
            let exe = work.join(format!("{i}-{}", t.label));
            let cache = work.join(format!("cache-{i}-{}", t.label));
            let mut cmd = Command::new(&t.compiler);
            cmd.arg("build")
                .args(&t.flags)
                .arg(task.dir.join("sol.th"))
                .arg("-o")
                .arg(&exe)
                .env("THORN_CACHE", &cache);
            checked(&mut cmd, &format!("{}/{}", task.name, t.label))?;
            exes.insert((i, t.label.clone()), exe);
        }
        for (label, dir) in &args.prebuilt {
            let exe = dir.join(&task.name);
            if !exe.is_file() {
                return Err(format!("{}: no {}", task.name, exe.display()));
            }
            exes.insert((i, label.clone()), exe);
        }
        let exe = work.join(format!("{i}-cpp"));
        checked(
            Command::new(&cxx)
                .args(["-O2", "-std=c++17", "-o"])
                .arg(&exe)
                .arg(task.dir.join("sol.cpp")),
            &format!("{}/cpp", task.name),
        )?;
        exes.insert((i, "cpp".into()), exe);
        if args.rust {
            let exe = work.join(format!("{i}-rs"));
            checked(
                Command::new("rustc")
                    .args(["--edition", "2021", "-C", "opt-level=3", "-o"])
                    .arg(&exe)
                    .arg(task.dir.join("sol.rs")),
                &format!("{}/rs", task.name),
            )?;
            exes.insert((i, "rs".into()), exe);
        }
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
    let mut rng = Rng(args.seed | 1);
    let mut md = String::new();
    let _ = writeln!(
        md,
        "| task | {} |",
        labels
            .iter()
            .map(|l| format!("{l} ms | {l} MiB"))
            .collect::<Vec<_>>()
            .join(" | ")
    );
    let _ = writeln!(md, "|---|{}", "---:|".repeat(labels.len() * 2));
    let mut json_tasks = Vec::new();
    // per thorn label: (time ratios, memory ratios, tasks meeting both)
    let mut summary: BTreeMap<String, Summary> = BTreeMap::new();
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
        let mut row = format!("| {} |", task.name);
        for l in &labels {
            let _ = write!(
                row,
                " {:.2} | {:.2} |",
                stats(&wall(l)).median,
                stats(&rss(l)).median
            );
        }
        let cpp_t = stats(&wall("cpp")).median;
        let cpp_m = stats(&rss("cpp")).median;
        let mut line = format!("{:18}", task.name);
        for label in compared(args) {
            let t = ThornBuild {
                label: label.clone(),
                compiler: PathBuf::new(),
                flags: Vec::new(),
            };
            let tw = stats(&wall(&t.label));
            let tm = stats(&rss(&t.label)).median;
            let faster = samples[&t.label]
                .iter()
                .zip(&samples["cpp"])
                .filter(|(a, b)| a.wall_ns <= b.wall_ns)
                .count();
            let e = summary.entry(t.label.clone()).or_default();
            e.0.push(tw.median / cpp_t);
            e.1.push(tm / cpp_m);
            let time_ok = tw.median <= cpp_t;
            let mem_ok = tm <= cpp_m;
            e.3 += time_ok as usize;
            e.4 += mem_ok as usize;
            if time_ok && mem_ok {
                e.2.push(task.name.clone());
            }
            let _ = write!(
                line,
                " {}: {:8.2} ms ({:5.2}x C++, faster in {faster}/{}) {:7.2} MiB ({:5.2}x){}",
                t.label,
                tw.median,
                tw.median / cpp_t,
                args.rounds,
                tm,
                tm / cpp_m,
                if time_ok && mem_ok { " BOTH" } else { "" }
            );
        }
        let _ = write!(
            line,
            " | cpp {cpp_t:8.2} ms {cpp_m:7.2} MiB{}",
            if args.rust {
                format!(
                    " | rs {:8.2} ms {:7.2} MiB",
                    stats(&wall("rs")).median,
                    stats(&rss("rs")).median
                )
            } else {
                String::new()
            }
        );
        println!("{line}");
        let _ = writeln!(md, "{row}");
        let mut j = format!("{{\"task\": {}, \"orders\": [", json_str(&task.name));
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
                format!(
                    "{}: {{\"wall_ms_median\": {:.4}, \"wall_ms_min\": {:.4}, \"wall_ms_p25\": {:.4}, \
                     \"wall_ms_p75\": {:.4}, \"rss_mib_median\": {:.4}, \"wall_ns\": [{}], \
                     \"cpu_ns\": [{}], \"rss_kib\": [{}]}}",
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
    let mut sums = Vec::new();
    for label in compared(args) {
        let t = ThornBuild {
            label,
            compiler: PathBuf::new(),
            flags: Vec::new(),
        };
        let (tr, mr, both, tok, mok) = &summary[&t.label];
        let s = format!(
            "{}: at or below C++ on both time and memory in {}/{} tasks ({}); time {}/{}, memory {}/{}; \
             geometric mean {:.3}x C++ time, {:.3}x C++ memory",
            t.label,
            both.len(),
            tasks.len(),
            both.join(", "),
            tok,
            tasks.len(),
            mok,
            tasks.len(),
            geomean(tr),
            geomean(mr)
        );
        println!("{s}");
        let _ = writeln!(md, "\n{s}");
        sums.push(format!(
            "{}: {{\"both\": [{}], \"time_ok\": {tok}, \"memory_ok\": {mok}, \
             \"geomean_time_vs_cpp\": {:.5}, \"geomean_memory_vs_cpp\": {:.5}}}",
            json_str(&t.label),
            both.iter()
                .map(|b| json_str(b))
                .collect::<Vec<_>>()
                .join(", "),
            geomean(tr),
            geomean(mr)
        ));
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
                    "{}: {{\"compiler\": {}, \"flags\": [{}], \"version\": {}}}",
                    json_str(&t.label),
                    json_str(&t.compiler.display().to_string()),
                    t.flags
                        .iter()
                        .map(|f| json_str(f))
                        .collect::<Vec<_>>()
                        .join(", "),
                    json_str(&version(&[&t.compiler.display().to_string()]))
                )
            })
            .collect();
        let doc = format!(
            "{{\"schema\": 1, \"rounds\": {}, \"seed\": {}, \"floor_true_kib\": {floor}, \
             \"busy_before\": {busy_before:?}, \"busy_after\": {busy_after:?}, \
             \"cxx\": {}, \"rustc\": {}, \"thorn\": {{{}}}, \"summary\": {{{}}}, \"tasks\": [\n{}\n]}}\n",
            args.rounds,
            args.seed,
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
