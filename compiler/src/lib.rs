//! The Thorn compiler: source text → tokens → AST → typed IR → C → native executable.

pub mod ast;
pub mod check;
mod check_builtins;
pub mod codegen;
pub mod diag;
pub mod driver;
pub mod format;
pub mod lexer;
pub mod modules;
pub mod native;
pub mod parser;
// Only the Unix build path splits a program in two files; the unit tests run everywhere.
#[cfg_attr(not(unix), allow(dead_code))]
mod parts;
mod task_check;
pub mod tir;
pub mod types;

use diag::{Diag, DiagnosticCode, Source};

/// Language options chosen on the command line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Enable Thorn v1 (`--v1`): errors as values, `&` parameters, fixed-width numbers, wrapping
    /// operators, modules and function values. v1 accepts v0 programs; the few exceptions are in
    /// docs/migration-v1.md.
    pub v1: bool,
}

/// Parse and type-check without committing to an error presentation. Under `--v1` this loads the
/// modules the program uses into `src`, so render a diagnostic with the same `src`.
pub fn check_source_diagnostic(
    src: &mut Source,
    opts: Options,
) -> Result<tir::TProgram, (DiagnosticCode, Diag)> {
    let result = modules::load(src, opts.v1)
        .and_then(|ast| check::check(&ast, opts).map_err(|d| (DiagnosticCode::Type, d)));
    match result {
        Err((code, d)) if !opts.v1 && is_v1_program(src) => {
            let path = &src.main().path;
            let help = format!(
                "this program is Thorn v1: compile it with `--v1`, e.g. `thorn run --v1 {path}`"
            );
            Err((code, d.help(help)))
        }
        r => r,
    }
}

/// Check a v1 source graph including public functions with declared argument types.
pub fn check_library_diagnostic(
    src: &mut Source,
) -> Result<check::LibraryReport, (DiagnosticCode, Diag)> {
    let prog = modules::load(src, true)?;
    check::check_library(&prog).map_err(|d| (DiagnosticCode::Type, d))
}

/// Whether a program that v0 rejects is a valid v1 program (checked on a copy of its main file).
fn is_v1_program(src: &Source) -> bool {
    let main = src.main();
    let mut copy = Source::new(main.path.clone(), main.text.clone());
    modules::load(&mut copy, true).is_ok_and(|ast| check::check(&ast, Options { v1: true }).is_ok())
}

/// Parse and type-check a program, returning the rendered diagnostic on failure.
pub fn check_source(src: &mut Source, opts: Options) -> Result<tir::TProgram, String> {
    check_source_diagnostic(src, opts).map_err(|(_, d)| src.render(&d))
}

/// Compile a program to a self-contained C translation unit.
pub fn compile_to_c(src: &mut Source, opts: Options) -> Result<String, String> {
    let program = check_source(src, opts)?;
    Ok(codegen::generate(program, src))
}
