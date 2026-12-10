//! The Thorn compiler: source text → tokens → AST → typed IR → C → native executable.

pub mod ast;
pub mod check;
mod check_builtins;
pub mod codegen;
pub mod diag;
pub mod driver;
pub mod format;
pub mod lexer;
pub mod parser;
pub mod tir;
pub mod types;

use diag::{Diag, DiagnosticCode, Source};

/// Parse and type-check without committing to an error presentation.
pub fn check_source_diagnostic(src: &Source) -> Result<tir::TProgram, (DiagnosticCode, Diag)> {
    let ast = parser::parse(&src.text).map_err(|d| (DiagnosticCode::Parse, d))?;
    check::check(&ast).map_err(|d| (DiagnosticCode::Type, d))
}

/// Parse and type-check a program, returning the rendered diagnostic on failure.
pub fn check_source(src: &Source) -> Result<tir::TProgram, String> {
    check_source_diagnostic(src).map_err(|(_, d)| src.render(&d))
}

/// Compile a program to a self-contained C translation unit.
pub fn compile_to_c(src: &Source) -> Result<String, String> {
    let program = check_source(src)?;
    Ok(codegen::generate(program, src))
}
