//! Deterministic inputs for the Phase 4 tasks in bench/tasks-phase4.
//!
//! `gen-inputs` writes every task's large input, `tests/3.in`, which is too big to commit;
//! `gen-inputs --medium` rewrites the committed medium inputs, `tests/2.in`. The bytes depend only
//! on [inputs.rs](inputs.rs). `--check` regenerates in memory and fails if a file on disk differs.
//! The golden tests do the same work themselves, so CI checks the large inputs too.

mod inputs;

use inputs::{Size, TASKS};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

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
