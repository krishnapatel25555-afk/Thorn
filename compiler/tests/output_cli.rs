//! User-facing output guards; all inputs and outputs below are disposable fixtures.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const SRC: &str = "print(17)\n";

fn invoke(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_thorn"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

#[test]
fn output_paths_preserve_sources() {
    let dir = std::env::temp_dir().join(format!("thorn-output-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("sample.th");
    fs::write(&input, SRC).unwrap();
    fs::hard_link(&input, dir.join("alias")).unwrap();

    let reject = |args: &[&str]| {
        let result = invoke(&dir, args);
        assert_eq!(result.status.code(), Some(1), "{args:?}");
        assert!(
            String::from_utf8_lossy(&result.stderr).contains("pass -o"),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(fs::read(&input).unwrap(), SRC.as_bytes());
    };
    for cmd in ["build", "emit-c"] {
        reject(&[cmd, "sample.th", "-o", "./sample.th"]);
        reject(&[cmd, "sample.th", "-o", "alias"]);
        #[cfg(unix)]
        {
            let name = format!("{cmd}-link");
            std::os::unix::fs::symlink("sample.th", dir.join(&name)).unwrap();
            reject(&[cmd, "sample.th", "-o", &name]);
        }
    }
    let name = if cfg!(windows) {
        "script.exe"
    } else {
        "script"
    };
    fs::write(dir.join(name), SRC).unwrap();
    reject(&["build", name]);
    assert_eq!(fs::read(dir.join(name)).unwrap(), SRC.as_bytes());

    fs::write(dir.join("moda.th"), "value()=3\n").unwrap();
    fs::write(dir.join("modules.th"), "use moda\nprint(moda.value())\n").unwrap();
    reject(&["build", "--v1", "modules.th", "-o", "moda.th"]);
    assert_eq!(
        fs::read_to_string(dir.join("moda.th")).unwrap(),
        "value()=3\n"
    );

    // On Unix a backslash can be part of a directory name. A normalized display
    // name for a module must not be confused with the path from which it was read.
    #[cfg(unix)]
    {
        let component = r"project\demo";
        fs::create_dir(dir.join(component)).unwrap();
        fs::write(dir.join(component).join("base.th"), "value()=3\n").unwrap();
        fs::write(
            dir.join(component).join("main.th"),
            "use base\nprint(base.value())\n",
        )
        .unwrap();
        let built = invoke(
            &dir,
            &[
                "build",
                "--v1",
                r"project\demo/main.th",
                "-o",
                "module-program",
            ],
        );
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let run = Command::new(dir.join("module-program")).output().unwrap();
        assert!(run.status.success());
        assert_eq!(String::from_utf8(run.stdout).unwrap().trim(), "3");
    }
    // Normal default output, replacement of that output, and explicit -o still work.
    let default = Path::new("sample.th").with_extension(std::env::consts::EXE_EXTENSION);
    for args in [
        &["build", "sample.th"][..],
        &["build", "sample.th"],
        &["build", name, "-o", "other.exe"],
    ] {
        let result = invoke(&dir, args);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    for out in [default.as_path(), Path::new("other.exe")] {
        let run = Command::new(dir.join(out)).output().unwrap();
        assert!(run.status.success());
        assert_eq!(String::from_utf8(run.stdout).unwrap().trim(), "17");
    }
    fs::remove_dir_all(dir).unwrap();
}
