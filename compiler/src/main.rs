//! `thorn` command-line interface.

mod formatter;
mod lsp;
mod output;
mod project;

use std::io;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use thorn::diag::{render_check_read_error_json, Source, CHECK_JSON_SUCCESS};
use thorn::driver::{build_cached, CCompiler};
use thorn::Options;

const USAGE: &str = "\
thorn — compiler for the Thorn language

usage:
  thorn new [--lib] NAME                   create a new v1 application or library
  thorn lsp [--v1]                         editor server on stdin/stdout
  thorn fmt [--v1] [--check] [FILE.th ...] compact sources or report pending edits
  thorn add vendor/NAME                    add a local source dependency
  thorn deps | lock                        list pins or explicitly update them
  thorn build | run [-- ARGS...] | test   use the nearest thorn.toml
  thorn check [--diagnostic-format json]  check the project without building
  thorn run [--v1] FILE.th [ARGS...]     compile (cached) and run
  thorn build [--v1] FILE.th [-o OUT]    compile to an executable
  thorn check [--v1 [--library]] [--diagnostic-format text|json] FILE.th
                                          type-check only
  thorn emit-c [--v1] FILE.th [-o OUT]   write the generated C
  thorn version

--library also checks public functions with declared parameter types in the
entry file and its imports. Generic functions still need callers.
--v1 enables Thorn v1 (spec/thorn.md): errors as values (`T!E`, `?`, `??`),
`&` parameters, fixed-width numbers, wrapping operators, modules and function
values. Without it the compiler accepts v0.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(msg) => {
            eprint!("{msg}");
            if !msg.ends_with('\n') {
                eprintln!();
            }
            ExitCode::from(1)
        }
    }
}

fn read_source(path: &str) -> io::Result<Source> {
    let text = std::fs::read_to_string(path)?;
    Ok(Source::new(path, text.replace("\r\n", "\n")))
}

fn load(path: &str) -> Result<Source, String> {
    read_source(path).map_err(|e| format!("error: cannot read {path}: {e}"))
}

#[derive(Clone, Copy, Default)]
enum DiagnosticFormat {
    #[default]
    Text,
    Json,
}

fn check_args<'a>(
    args: &'a [String],
    opts: &mut Options,
) -> Result<(Option<&'a str>, DiagnosticFormat, bool), String> {
    let mut parts = args.iter().map(String::as_str);
    let mut file = None;
    let mut format = None;
    let mut library = false;
    while let Some(arg) = parts.next() {
        let value = if arg == "--v1" {
            opts.v1 = true;
            continue;
        } else if arg == "--library" {
            if library {
                return Err(format!("error: repeated --library\n{USAGE}"));
            }
            library = true;
            continue;
        } else if arg == "--" {
            file = match (file, parts.next(), parts.next()) {
                (None, Some(path), None) => Some(path),
                _ => return Err(format!("error: expected one FILE.th\n{USAGE}")),
            };
            break;
        } else if arg == "--diagnostic-format" {
            parts
                .next()
                .ok_or_else(|| format!("error: expected text or json after {arg}\n{USAGE}"))?
        } else if let Some(value) = arg.strip_prefix("--diagnostic-format=") {
            value
        } else if arg.starts_with('-') || file.replace(arg).is_some() {
            return Err(format!("error: unexpected check argument {arg:?}\n{USAGE}"));
        } else {
            continue;
        };
        let selected = match value {
            "text" => DiagnosticFormat::Text,
            "json" => DiagnosticFormat::Json,
            _ => {
                return Err(format!(
                    "error: unknown diagnostic format {value:?}\n{USAGE}"
                ))
            }
        };
        if format.replace(selected).is_some() {
            return Err(format!("error: repeated --diagnostic-format\n{USAGE}"));
        }
    }
    if library && !opts.v1 && file.is_some() {
        return Err(format!("error: --library requires --v1\n{USAGE}"));
    }
    Ok((file, format.unwrap_or_default(), library))
}

fn run_check(args: &[String], mut opts: Options) -> Result<ExitCode, String> {
    if matches!(args, [flag] if flag == "--help" || flag == "-h") {
        print!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let (path, format, mut library) = check_args(args, &mut opts)?;
    let src = match path {
        Some(path) => read_source(path).map_err(|e| format!("cannot read source: {e}")),
        None => {
            opts.v1 = true;
            project::Project::here().map(|p| {
                library |= p.library;
                p.main()
            })
        }
    };
    let mut src = match src {
        Ok(src) => src,
        Err(message) => {
            let name = path.unwrap_or(project::MANIFEST);
            if matches!(format, DiagnosticFormat::Json) {
                println!("{}", render_check_read_error_json(name, &message));
                return Ok(ExitCode::FAILURE);
            }
            return Err(format!("error: {name}: {message}"));
        }
    };
    let result = if library {
        thorn::check_library_diagnostic(&mut src).map(Some)
    } else {
        thorn::check_source_diagnostic(&mut src, opts).map(|_| None)
    };
    match result {
        Ok(report) => {
            match (format, report) {
                (DiagnosticFormat::Json, Some(r)) => {
                    println!("{}", thorn::diag::render_library_json(&r))
                }
                (DiagnosticFormat::Json, None) => println!("{CHECK_JSON_SUCCESS}"),
                (DiagnosticFormat::Text, Some(r)) => {
                    if r.checked.is_empty() {
                        println!("checked: (none)");
                    } else {
                        println!("checked: {}", r.checked.join(", "));
                    }
                    if !r.generic.is_empty() {
                        println!(
                            "generic: {} (checked only at call sites)",
                            r.generic.join(", ")
                        );
                    }
                }
                (DiagnosticFormat::Text, None) => {}
            }
            Ok(ExitCode::SUCCESS)
        }
        Err((_, d)) if matches!(format, DiagnosticFormat::Text) => Err(src.render(&d)),
        Err((code, d)) => {
            println!("{}", src.render_check_json(&d, code));
            Ok(ExitCode::FAILURE)
        }
    }
}

fn output_flag(rest: &[String]) -> Result<Option<PathBuf>, String> {
    match rest {
        [] => Ok(None),
        [flag, out] if flag == "-o" => Ok(Some(PathBuf::from(out))),
        _ => Err(format!("error: unexpected arguments {rest:?}\n{USAGE}")),
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    // `--v1` goes before the command or right after it, never among a program's own arguments
    let mut opts = Options::default();
    let mut args = args.to_vec();
    if args.first().is_some_and(|a| a == "--v1") {
        opts.v1 = true;
        args.remove(0);
    }
    if args.get(1).is_some_and(|a| a == "--v1") {
        opts.v1 = true;
        args.remove(1);
    }
    let args = &args[..];
    let Some(cmd) = args.first() else {
        return Err(USAGE.into());
    };
    let file = || {
        args.get(1)
            .cloned()
            .ok_or_else(|| format!("error: missing FILE.th\n{USAGE}"))
    };
    match cmd.as_str() {
        "version" | "--version" | "-V" => {
            println!("thorn {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        "new" if args.len() == 2 => {
            project::new(std::path::Path::new(&args[1]), false)?;
            Ok(ExitCode::SUCCESS)
        }
        "new" if args.len() == 3 && args[1] == "--lib" => {
            project::new(std::path::Path::new(&args[2]), true)?;
            Ok(ExitCode::SUCCESS)
        }
        "add" if args.len() == 2 => {
            project::packages::manage(Some(&args[1]), false)?;
            Ok(ExitCode::SUCCESS)
        }
        "lock" | "deps" if args.len() == 1 => {
            project::packages::manage(None, cmd == "deps")?;
            Ok(ExitCode::SUCCESS)
        }
        "build" if args.len() == 1 => {
            project::Project::here()?.build()?;
            Ok(ExitCode::SUCCESS)
        }
        "run" if args.len() == 1 || args[1] == "--" => {
            project::Project::here()?.run(args.get(2..).unwrap_or_default())
        }
        "test" if args.len() == 1 => {
            project::Project::here()?.test()?;
            Ok(ExitCode::SUCCESS)
        }
        "fmt" => {
            formatter::run(&args[1..], opts.v1)?;
            Ok(ExitCode::SUCCESS)
        }
        "lsp" if args.len() == 1 => {
            lsp::run(opts.v1)?;
            Ok(ExitCode::SUCCESS)
        }
        "check" => run_check(&args[1..], opts),
        "emit-c" => {
            let mut src = load(&file()?)?;
            let c = thorn::compile_to_c(&mut src, opts)?;
            match output_flag(&args[2..])? {
                Some(out) => output::write_c(&src, &out, &c)?,
                None => print!("{c}"),
            }
            Ok(ExitCode::SUCCESS)
        }
        "build" => {
            let path = file()?;
            let mut src = load(&path)?;
            let c = thorn::compile_to_c(&mut src, opts)?;
            let out = output_flag(&args[2..])?.unwrap_or_else(|| {
                PathBuf::from(&path).with_extension(std::env::consts::EXE_EXTENSION)
            });
            // Diagnose an obviously colliding default even when no C compiler is installed.
            if out == std::path::Path::new(&path) {
                return Err(format!(
                    "error: output is input {path}; pass -o with a different output path"
                ));
            }
            let cc = CCompiler::find()?;
            let exe = build_cached(&c, &cc, "-O2")?;
            output::copy_executable(&src, &out, &exe)?;
            Ok(ExitCode::SUCCESS)
        }
        "run" => {
            let mut src = load(&file()?)?;
            let c = thorn::compile_to_c(&mut src, opts)?;
            let cc = CCompiler::find()?;
            let exe = build_cached(&c, &cc, "-O2")?;
            let status = Command::new(&exe)
                .args(&args[2..])
                .status()
                .map_err(|e| format!("error: cannot run program: {e}"))?;
            Ok(ExitCode::from(
                status.code().unwrap_or(1).clamp(0, 255) as u8
            ))
        }
        other => Err(format!("error: unknown command `{other}`\n{USAGE}")),
    }
}
