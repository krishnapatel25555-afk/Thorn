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
            assert_eq!(fs::read_dir(path).unwrap().count(), 1);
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
