//! Validate normal build and run behavior in a disposable workspace.
use std::fs;
use std::path::PathBuf;
use std::process::Command;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A private scratch directory: the build cache rejects parents other users could write, and a
/// umask of 002 would otherwise make the directory group-writable.
fn scratch(name: &str) -> Scratch {
    let path = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    #[cfg(unix)]
    let builder = {
        let mut b = fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        b
    };
    #[cfg(not(unix))]
    let builder = fs::DirBuilder::new();
    builder.create(&path).unwrap();
    Scratch(path)
}

#[test]
fn isolated_build_and_run() {
    let root = scratch("thorn-build-test");
    fs::write(root.0.join("sample.th"), "print(17)\n").unwrap();
    let run = |cache: &str, args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_thorn"));
        cmd.current_dir(&root.0)
            .env("THORN_CACHE", cache)
            .env_remove("THORN_CACHE_MAX_BYTES")
            .args(args);
        #[cfg(unix)]
        cmd.env("XDG_CACHE_HOME", root.0.join("xdg"));
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    };
    assert_eq!(run("", &["run", "sample.th"]), b"17\n");
    assert_eq!(run("local-cache", &["run", "sample.th"]), b"17\n");
    let name = if cfg!(windows) {
        "sample.exe"
    } else {
        "sample-bin"
    };
    run("", &["build", "sample.th", "-o", name]);
    let out = Command::new(root.0.join(name)).output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"17\n");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for cache in ["xdg/thorn/build-v2", "local-cache/build-v2"] {
            let path = root.0.join(cache);
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
            let artifacts = fs::read_dir(path)
                .unwrap()
                .filter(|e| e.as_ref().unwrap().file_name() != ".usage-v1")
                .count();
            assert_eq!(artifacts, 1);
        }
    }
}

/// A umask that lets the group write new files (the default for many Linux users) must not
/// make every fresh build fail the cache's permission check.
#[cfg(unix)]
#[test]
fn build_under_group_writable_umask() {
    let root = scratch("thorn-umask-test");
    fs::write(root.0.join("sample.th"), "print(23)\n").unwrap();
    let out = Command::new("sh")
        .arg("-c")
        .arg("umask 002 && exec \"$0\" run sample.th")
        .arg(env!("CARGO_BIN_EXE_thorn"))
        .current_dir(&root.0)
        .env("THORN_CACHE", root.0.join("cache"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, b"23\n");
}

#[cfg(unix)]
mod eviction {
    use super::scratch;
    use std::fs::{self, File, TryLockError};
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant, UNIX_EPOCH};

    fn cli(root: &Path, limit: u64) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_thorn"));
        cmd.current_dir(root)
            .env("THORN_CACHE", root.join("cache"))
            .env("THORN_CACHE_MAX_BYTES", limit.to_string())
            .env_remove("THORN_WHOLE");
        cmd
    }

    fn run(root: &Path, n: usize, limit: u64) {
        fs::write(root.join("n.th"), format!("print({n})\n")).unwrap();
        let out = cli(root, limit).args(["run", "n.th"]).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.stdout, format!("{n}\n").as_bytes());
    }

    fn paths(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect()
    }

    fn executables(root: &Path) -> Vec<PathBuf> {
        paths(&root.join("cache/build-v2"))
            .into_iter()
            .filter(|p| {
                p.file_name().unwrap().as_encoded_bytes().starts_with(b"t")
                    && p.extension().is_none()
            })
            .collect()
    }

    fn bytes(files: &[PathBuf]) -> u64 {
        files.iter().map(|p| fs::metadata(p).unwrap().len()).sum()
    }

    #[test]
    fn hot_hits_survive_and_repeated_edits_stay_under_budget() {
        let tmp = scratch("thorn-cache-lru");
        let root = &tmp.0;
        run(root, 0, u64::MAX);
        let first = executables(root).pop().unwrap();
        run(root, 1, u64::MAX);
        let cold = executables(root).into_iter().find(|p| *p != first).unwrap();
        run(root, 2, u64::MAX);
        let third = executables(root)
            .into_iter()
            .find(|p| *p != first && *p != cold)
            .unwrap();
        let runtime = paths(&root.join("cache/runtime-v1")).pop().unwrap();
        let runtime_bytes = bytes(&paths(&runtime));
        let budget = runtime_bytes + bytes(&executables(root)) - fs::metadata(&cold).unwrap().len();
        // No sleeps or assumptions about the filesystem clock resolution:
        // a hit must refresh the oldest entry, leaving the second oldest cold.
        for (file, seconds) in [(&first, 60), (&cold, 120), (&third, 180)] {
            File::open(file)
                .unwrap()
                .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
        }
        run(root, 0, budget);
        assert!(first.exists());
        assert!(!cold.exists());
        assert_eq!(executables(root).len(), 2);
        for i in 3..10 {
            run(root, i, budget);
            assert!(runtime.exists());
            assert!(bytes(&executables(root)) + runtime_bytes <= budget);
        }
    }

    #[test]
    fn runtime_is_counted_as_a_unit_and_build_output_survives() {
        let tmp = scratch("thorn-cache-runtime");
        let root = &tmp.0;
        run(root, 42, u64::MAX);
        let rt = root.join("cache/runtime-v1");
        let bundle = paths(&rt).pop().unwrap();
        File::open(&bundle)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(60))
            .unwrap();
        // Every byte matters here, including GCC's optional precompiled header.
        let total = bytes(&paths(&bundle)) + bytes(&executables(root));
        run(root, 42, total - 1);
        assert!(paths(&rt).is_empty());
        assert_eq!(executables(root).len(), 1);
        let out = cli(root, 0)
            .args(["build", "n.th", "-o", "answer"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(executables(root).is_empty());
        assert_eq!(
            Command::new(root.join("answer")).output().unwrap().stdout,
            b"42\n"
        );
    }

    #[test]
    fn concurrent_publishers_and_a_running_program() {
        let tmp = scratch("thorn-cache-concurrent");
        let root = &tmp.0;
        fs::write(root.join("reader.th"), "print(stdin.len)\n").unwrap();
        let mut reader = cli(root, 0)
            .args(["run", "reader.th"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // Keep an actual 'thorn run' alive on stdin until the other builds
        // finish. Wait for its lease rather than guessing how long GCC takes.
        let deadline = Instant::now() + Duration::from_secs(60);
        let active = loop {
            assert!(reader.try_wait().unwrap().is_none());
            if root.join("cache/build-v2").exists() {
                if let Some(path) = executables(root).pop() {
                    if matches!(
                        File::open(&path).unwrap().try_lock(),
                        Err(TryLockError::WouldBlock)
                    ) {
                        break path;
                    }
                }
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        };
        fs::write(root.join("parallel.th"), "print(17)\n").unwrap();
        let peers: Vec<_> = (0..3)
            .map(|_| {
                cli(root, 0)
                    .args(["run", "parallel.th"])
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap()
            })
            .collect();
        for p in peers {
            let out = p.wait_with_output().unwrap();
            assert!(out.status.success());
            assert_eq!(out.stdout, b"17\n");
        }
        assert_eq!(executables(root), [active]);
        reader.stdin.take().unwrap().write_all(b"abcd").unwrap();
        let result = reader.wait_with_output().unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, b"4\n");
        assert!(executables(root).is_empty());
        assert!(paths(&root.join("cache/runtime-v1")).is_empty());
    }

    #[test]
    fn preserve_diagnostics_unknown_files_and_incomplete_entries() {
        let tmp = scratch("thorn-cache-unexpected");
        let root = &tmp.0;
        fs::write(root.join("n.th"), "print(7)\n").unwrap();
        let out = cli(root, 0)
            .env("THORN_CC", "false")
            .args(["run", "n.th"])
            .output()
            .unwrap();
        assert!(!out.status.success());
        let build = root.join("cache/build-v2");
        let diagnostic = paths(&build)
            .into_iter()
            .find(|p| p.extension().is_some_and(|x| x == "c"))
            .unwrap();
        let before = fs::read(&diagnostic).unwrap();
        let rt = root.join("cache/runtime-v1");
        let incomplete = rt.join("r0000000000000000");
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&incomplete)
            .unwrap();
        let keep = [
            build.join("notes"),
            build.join("t0000000000000000-1-2.exe"),
            build.join(".usage-v1"),
            incomplete.join("thorn_rt.h"),
            root.join("outside"),
        ];
        for file in &keep {
            fs::write(file, b"not a cache entry").unwrap();
        }
        run(root, 7, 0);
        assert!(executables(root).is_empty());
        assert_eq!(paths(&rt), [incomplete]);
        for file in keep {
            assert_eq!(fs::read(file).unwrap(), b"not a cache entry");
        }
        assert_eq!(fs::read(diagnostic).unwrap(), before);
    }

    #[test]
    fn skip_leased_runtimes_and_bundles_with_extra_files() {
        let tmp = scratch("thorn-cache-bundle");
        let root = &tmp.0;
        run(root, 12, u64::MAX);
        let rt = root.join("cache/runtime-v1");
        let bundle = paths(&rt).pop().unwrap();
        let budget = bytes(&paths(&bundle)) + bytes(&executables(root)) - 1;
        let held = File::open(&bundle).unwrap();
        held.lock_shared().unwrap();
        run(root, 12, 0);
        assert!(bundle.join("thorn_rt.o").exists());
        assert!(executables(root).is_empty());
        drop(held);

        fs::set_permissions(&bundle, fs::Permissions::from_mode(0o500)).unwrap();
        run(root, 13, 0);
        assert!(bundle.join("thorn_rt.o").exists());
        fs::set_permissions(&bundle, fs::Permissions::from_mode(0o700)).unwrap();
        let extra = bundle.join("notes");
        fs::write(&extra, "keep").unwrap();
        run(root, 13, 0);
        assert!(bundle.join("thorn_rt.h").exists());
        assert_eq!(fs::read(&extra).unwrap(), b"keep");
        assert!(executables(root).is_empty());

        // Once the extra file goes away the runtime is eligible again.
        fs::remove_file(extra).unwrap();
        run(root, 12, budget);
        let used =
            paths(&rt).iter().map(|p| bytes(&paths(p))).sum::<u64>() + bytes(&executables(root));
        assert!(used <= budget);
    }

    #[test]
    fn retry_accounting_after_a_read_only_meter() {
        let tmp = scratch("thorn-cache-readonly-meter");
        let root = &tmp.0;
        run(root, 0, 0);
        let meter = root.join("cache/build-v2/.usage-v1");
        fs::set_permissions(&meter, fs::Permissions::from_mode(0o400)).unwrap();
        run(root, 1, u64::MAX);
        assert_eq!(executables(root).len(), 1);
        fs::set_permissions(&meter, fs::Permissions::from_mode(0o600)).unwrap();
        run(root, 1, 0);
        assert!(executables(root).is_empty());
        assert!(paths(&root.join("cache/runtime-v1")).is_empty());
    }
}
