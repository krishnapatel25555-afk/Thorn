//! Golden tests: every Thorn program in the repository is compiled to C, built and run.
//!
//! - `tests/run/X.th`: standard output must equal `X.out` (standard input comes from `X.in` when
//!   that exists).
//! - `tests/panic/X.th`: a first line `# panic: msg` means exit code 101 with `msg` on standard
//!   error; `# exit: N` means exit code N.
//! - `tests/fail/X.th`: a first line `# error: msg` means compiling fails with `msg`.
//! - `bench/tasks/*/sol.th` and `bench/tasks-phase4/*/sol.th`: every `tests/N.in` must produce
//!   `tests/N.out`, compared the way `bench/run.py` compares them (ignoring trailing whitespace on
//!   lines and at the end). Phase 1's large inputs exist only after `bench/prepare_large.py`.
//!   Phase 4's come from fixed seeds: before running, this test checks the committed medium
//!   inputs (`2.in`) against their generator and writes any large input (`3.in`) that is missing
//!   or stale, the same as `cargo run --release -p thorn-scorecard --bin gen-inputs`.
//!
//! Programs with expected output also run a second time, built with the runtime's debug allocator
//! (`THORN_DEBUG_ALLOC`), which fails on any leak, double free or use of a freed object. (Large
//! benchmark inputs, `3.in`, are skipped there: that allocator never reuses memory.)
//!
//! Needs a C compiler (see `CCompiler::find`; set `THORN_CC` to choose one).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use thorn::diag::Source;
use thorn::driver::{build_cached, CCompiler};
use thorn::Options;

/// The Phase 4 input generators, shared with `gen-inputs` without a Cargo dependency.
#[path = "../../bench/scorecard/src/inputs.rs"]
mod phase4_inputs;

enum Expect {
    /// Expected standard output, with the standard input to give; whether to ignore trailing
    /// whitespace.
    Output(Vec<(Option<PathBuf>, PathBuf)>, bool),
    Panic(String),
    /// Exit code, and text that standard error must contain (`# stderr:`).
    Exit(i32, Option<String>),
    CompileError(String),
}

struct Case {
    path: PathBuf,
    expect: Expect,
    /// Compile with `--v1`.
    v1: bool,
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the compiler lives in a workspace")
        .to_path_buf()
}

fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    out.retain(|p| p.extension().is_some_and(|e| e == ext));
    out.sort();
    out
}

/// The value after `# key:` in the comment lines that open a test file.
fn header(path: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .take_while(|l| l.starts_with('#'))
        .find_map(|l| l.strip_prefix(&format!("# {key}:")))
        .map(|v| v.trim().to_string())
}

/// The golden tests in `dir` (`run/`, `panic/` and `fail/`).
fn dir_cases(dir: &Path, v1: bool, out: &mut Vec<Case>) {
    for th in files(&dir.join("run"), "th") {
        let input = th.with_extension("in");
        let input = input.exists().then_some(input);
        let expect = Expect::Output(vec![(input, th.with_extension("out"))], false);
        out.push(Case {
            path: th,
            expect,
            v1,
        });
    }
    for th in files(&dir.join("panic"), "th") {
        let expect = match (header(&th, "panic"), header(&th, "exit")) {
            (Some(msg), _) => Expect::Panic(msg),
            (None, Some(code)) => Expect::Exit(
                code.parse().expect("`# exit:` takes a number"),
                header(&th, "stderr"),
            ),
            _ => panic!(
                "{} needs a `# panic:` or `# exit:` first line",
                th.display()
            ),
        };
        out.push(Case {
            path: th,
            expect,
            v1,
        });
    }
    for th in files(&dir.join("fail"), "th") {
        let msg = header(&th, "error")
            .unwrap_or_else(|| panic!("{} needs a `# error:` first line", th.display()));
        out.push(Case {
            path: th,
            expect: Expect::CompileError(msg),
            v1,
        });
    }
}

fn cases() -> Vec<Case> {
    let root = root();
    let mut out = Vec::new();
    dir_cases(&root.join("tests"), false, &mut out);
    dir_cases(&root.join("tests/v1"), true, &mut out);
    let mut task_dirs: Vec<PathBuf> = ["bench/tasks", "bench/tasks-phase4"]
        .iter()
        .flat_map(|d| {
            std::fs::read_dir(root.join(d))
                .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect())
                .unwrap_or_else(|_| Vec::new())
        })
        .collect();
    task_dirs.sort();
    for dir in task_dirs {
        let sol = dir.join("sol.th");
        if !sol.exists() {
            continue;
        }
        let pairs = files(&dir.join("tests"), "in")
            .into_iter()
            .map(|i| {
                let o = i.with_extension("out");
                (Some(i), o)
            })
            .collect();
        out.push(Case {
            path: sol,
            expect: Expect::Output(pairs, true),
            v1: false,
        });
    }
    // Every v0 program must mean the same under `--v1`.
    let v0: Vec<Case> = out
        .iter()
        .filter(|c| !c.v1)
        .map(|c| Case {
            path: c.path.clone(),
            expect: match &c.expect {
                Expect::Output(p, l) => Expect::Output(p.clone(), *l),
                Expect::Panic(m) => Expect::Panic(m.clone()),
                Expect::Exit(n, m) => Expect::Exit(*n, m.clone()),
                Expect::CompileError(m) => Expect::CompileError(m.clone()),
            },
            v1: true,
        })
        .collect();
    out.extend(v0);
    out
}

struct Ran {
    code: i32,
    stdout: Vec<u8>,
    stderr: String,
}

fn execute(exe: &Path, input: Option<&Path>) -> Result<Ran, String> {
    let data = match input {
        Some(p) => std::fs::read(p).map_err(|e| format!("cannot read {}: {e}", p.display()))?,
        None => Vec::new(),
    };
    let mut child = Command::new(exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start the program: {e}"))?;
    let mut stdin = child.stdin.take().expect("piped");
    // feed input from another thread so a program that writes a lot cannot deadlock the test
    let feeder = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = child
        .wait_with_output()
        .map_err(|e| format!("cannot wait for the program: {e}"))?;
    let _ = feeder.join();
    Ok(Ran {
        code: out.status.code().unwrap_or(-1),
        stdout: out.stdout,
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

/// `bench/run.py`'s comparison: trailing whitespace at line ends and at the end does not count.
fn normalise(out: &[u8]) -> String {
    String::from_utf8_lossy(out)
        .trim_end()
        .split('\n')
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Describe the first line where `got` and `want` differ.
fn first_difference(got: &[u8], want: &[u8]) -> String {
    let (g, w) = (String::from_utf8_lossy(got), String::from_utf8_lossy(want));
    let (gl, wl): (Vec<&str>, Vec<&str>) = (g.split('\n').collect(), w.split('\n').collect());
    for i in 0..gl.len().max(wl.len()) {
        let (a, b) = (gl.get(i), wl.get(i));
        if a != b {
            let show = |x: Option<&&str>| x.map_or("<end>".to_string(), |s| format!("{s:?}"));
            return format!("line {}: got {}, want {}", i + 1, show(a), show(b));
        }
    }
    "outputs differ".into()
}

fn check_outputs(
    exe: &Path,
    pairs: &[(Option<PathBuf>, PathBuf)],
    loose: bool,
    how: &str,
) -> Result<(), String> {
    for (input, out) in pairs {
        let want = std::fs::read(out).map_err(|e| format!("cannot read {}: {e}", out.display()))?;
        let ran = execute(exe, input.as_deref())?;
        let name = input
            .as_ref()
            .and_then(|i| i.file_name())
            .map_or(String::new(), |n| format!(" on {}", n.to_string_lossy()));
        if ran.code != 0 {
            return Err(format!("exit code {}{name}{how}: {}", ran.code, ran.stderr));
        }
        let same = if loose {
            normalise(&ran.stdout) == normalise(&want)
        } else {
            ran.stdout == want
        };
        if !same {
            return Err(format!(
                "wrong output{name}{how}: {}",
                first_difference(&ran.stdout, &want)
            ));
        }
    }
    Ok(())
}

fn run_case(case: &Case, cc: &CCompiler) -> Result<(), String> {
    let text = std::fs::read_to_string(&case.path)
        .map_err(|e| format!("cannot read: {e}"))?
        .replace("\r\n", "\n");
    let rel = case.path.strip_prefix(root()).unwrap_or(&case.path);
    let mut src = Source::new(rel.display().to_string().replace('\\', "/"), text);
    src.dir = case
        .path
        .parent()
        .expect("a test file is in a folder")
        .into();
    let c = thorn::compile_to_c(&mut src, Options { v1: case.v1 });
    if let Expect::CompileError(want) = &case.expect {
        return match c {
            Ok(_) => Err("compiled, but it should fail to".into()),
            Err(msg) if msg.contains(want.as_str()) => Ok(()),
            Err(msg) => Err(format!("failed with a different error:\n{msg}")),
        };
    }
    let c = c?;
    let exe = build_cached(&c, cc, "-O2")?;
    match &case.expect {
        Expect::Output(pairs, loose) => {
            check_outputs(&exe, pairs, *loose, "")?;
            let debug = build_cached(&format!("#define THORN_DEBUG_ALLOC 1\n{c}"), cc, "-O1")?;
            let small: Vec<_> = pairs
                .iter()
                .filter(|(i, _)| !i.as_ref().is_some_and(|i| i.ends_with("3.in")))
                .cloned()
                .collect();
            check_outputs(&debug, &small, *loose, " (debug allocator)")
        }
        Expect::Panic(msg) => {
            let ran = execute(&exe, None)?;
            if ran.code != 101 || !ran.stderr.contains(msg.as_str()) {
                return Err(format!(
                    "expected exit code 101 and {msg:?}; got exit code {} and {:?}",
                    ran.code, ran.stderr
                ));
            }
            Ok(())
        }
        Expect::Exit(code, msg) => {
            let ran = execute(&exe, None)?;
            if ran.code != *code {
                return Err(format!("expected exit code {code}, got {}", ran.code));
            }
            if let Some(msg) = msg.as_ref().filter(|m| !ran.stderr.contains(m.as_str())) {
                return Err(format!(
                    "expected {msg:?} on standard error, got {:?}",
                    ran.stderr
                ));
            }
            Ok(())
        }
        Expect::CompileError(_) => unreachable!(),
    }
}

/// Checks each Phase 4 task's committed medium input against its generator, and writes its large
/// input when the file is missing or differs (through a temporary file, so no reader sees part of
/// it).
fn phase4_inputs(root: &Path) -> Result<(), String> {
    use phase4_inputs::{Size, TASKS};
    for (task, gen) in TASKS {
        let tests = root.join("bench/tasks-phase4").join(task).join("tests");
        let medium = tests.join("2.in");
        if std::fs::read(&medium).ok() != Some(gen(Size::Medium).into_bytes()) {
            return Err(format!(
                "{} differs from its generator, bench/scorecard/src/inputs.rs",
                medium.display()
            ));
        }
        let large = tests.join("3.in");
        let text = gen(Size::Large);
        if std::fs::read(&large).ok().as_deref() != Some(text.as_bytes()) {
            let tmp = tests.join(format!("3.in.{}.tmp", std::process::id()));
            std::fs::write(&tmp, &text)
                .and_then(|()| std::fs::rename(&tmp, &large))
                .map_err(|e| format!("{}: {e}", large.display()))?;
        }
    }
    Ok(())
}

#[test]
fn golden() {
    let cc = CCompiler::find().unwrap_or_else(|e| panic!("{e}"));
    phase4_inputs(&root()).unwrap_or_else(|e| panic!("{e}"));
    let cases = cases();
    assert!(cases.len() > 20, "found only {} test programs", cases.len());
    let queue = Mutex::new(cases.iter().collect::<Vec<_>>());
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let Some(case) = queue.lock().unwrap().pop() else {
                    break;
                };
                if let Err(e) = run_case(case, &cc) {
                    let mode = if case.v1 { " [--v1]" } else { "" };
                    failures
                        .lock()
                        .unwrap()
                        .push(format!("{}{mode}: {e}", case.path.display()));
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(
        failures.is_empty(),
        "{} of {} golden tests failed:\n\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n\n")
    );
}
