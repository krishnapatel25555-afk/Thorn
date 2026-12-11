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

#[test]
fn isolated_build_and_run() {
    let root =
        Scratch(std::env::temp_dir().join(format!("thorn-build-test-{}", std::process::id())));
    fs::create_dir(&root.0).unwrap();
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
