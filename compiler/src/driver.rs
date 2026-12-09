//! Turning generated C into an executable: finding a C compiler, caching builds, running them.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

/// A C compiler command, e.g. `["clang"]` or `["python", "-m", "ziglang", "cc"]`.
#[derive(Clone, Debug)]
pub struct CCompiler {
    pub argv: Vec<String>,
}

impl CCompiler {
    /// `$THORN_CC` (split on spaces), else clang / gcc / cc on PATH, else Zig's bundled clang
    /// installed with `pip install ziglang`.
    pub fn find() -> Result<CCompiler, String> {
        if let Ok(cc) = std::env::var("THORN_CC") {
            let argv: Vec<String> = cc.split_whitespace().map(String::from).collect();
            if !argv.is_empty() {
                return Ok(CCompiler { argv });
            }
        }
        for cand in ["clang", "gcc", "cc"] {
            if works(&[cand, "--version"]) {
                return Ok(CCompiler {
                    argv: vec![cand.into()],
                });
            }
        }
        for py in ["python", "python3", "py"] {
            if works(&[py, "-m", "ziglang", "version"]) {
                return Ok(CCompiler {
                    argv: vec![py.into(), "-m".into(), "ziglang".into(), "cc".into()],
                });
            }
        }
        if works(&["zig", "version"]) {
            return Ok(CCompiler {
                argv: vec!["zig".into(), "cc".into()],
            });
        }
        Err("no C compiler found. Install clang or gcc, or run `pip install ziglang`, or set THORN_CC".into())
    }

    pub fn compile(&self, c_file: &Path, exe: &Path, opt: &str) -> Result<(), String> {
        let mut cmd = Command::new(&self.argv[0]);
        cmd.args(&self.argv[1..])
            .arg(opt)
            .arg("-std=gnu11")
            .arg("-w")
            .arg("-o")
            .arg(exe)
            .arg(c_file);
        if !cfg!(windows) {
            cmd.arg("-lm");
        }
        let out = cmd.output().map_err(|e| {
            format!(
                "failed to run the C compiler `{}`: {e}",
                self.argv.join(" ")
            )
        })?;
        if !out.status.success() {
            let msg = String::from_utf8_lossy(&out.stderr);
            return Err(format!(
                "internal error: the generated C did not compile (please report this)\n{}",
                msg.chars().take(4000).collect::<String>()
            ));
        }
        Ok(())
    }
}

fn works(argv: &[&str]) -> bool {
    Command::new(argv[0])
        .args(&argv[1..])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn cache_dir() -> PathBuf {
    let dir = std::env::var_os("THORN_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("thorn-cache"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Build `c_source` into an executable, reusing a cached build of identical C.
pub fn build_cached(c_source: &str, cc: &CCompiler, opt: &str) -> Result<PathBuf, String> {
    let mut h = DefaultHasher::new();
    c_source.hash(&mut h);
    opt.hash(&mut h);
    cc.argv.hash(&mut h);
    let key = format!("{:016x}", h.finish());
    let dir = cache_dir();
    let exe = dir.join(format!("t{key}{}", std::env::consts::EXE_SUFFIX));
    if exe.exists() {
        return Ok(exe);
    }
    // Build under names unique to this attempt, then move the result into place, so concurrent
    // builds (other processes or threads) never see a half-written file.
    static ATTEMPT: AtomicU64 = AtomicU64::new(0);
    let tag = format!(
        "t{key}-{}-{}",
        std::process::id(),
        ATTEMPT.fetch_add(1, Ordering::Relaxed)
    );
    let c_file = dir.join(format!("{tag}.c"));
    std::fs::write(&c_file, c_source)
        .map_err(|e| format!("cannot write {}: {e}", c_file.display()))?;
    let partial = dir.join(format!("{tag}{}", std::env::consts::EXE_SUFFIX));
    // the C file is kept when compiling fails, for the bug report
    cc.compile(&c_file, &partial, opt)?;
    let _ = std::fs::remove_file(&c_file);
    if std::fs::rename(&partial, &exe).is_err() {
        let _ = std::fs::remove_file(&partial);
        if !exe.exists() {
            return Err(format!("cannot move the build into {}", exe.display()));
        }
    }
    Ok(exe)
}
