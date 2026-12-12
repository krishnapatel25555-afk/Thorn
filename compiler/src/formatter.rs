//! Compact layout without reprinting expressions. Keep literal spellings,
//! comments, physical lines and semicolons. A second independent lex and
//! parse must preserve the exact non-trivia stream before a write is allowed.
use crate::project;
use std::fs;
use std::path::PathBuf;
use thorn::lexer::{lex, lex_fragment, Tok, Token};
use thorn::parser;

fn gap(a: &str, b: &str) -> bool {
    // Keyword syntax is easier to recognize this way, even with brackets.
    if matches!(
        a,
        "if" | "elif" | "while" | "for" | "in" | "!in" | "match" | "return" | "type"
    ) || matches!(b, "in" | "!in")
    {
        return true;
    }
    if a.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && b.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
    {
        return true;
    }
    let both = format!("{a}{b}");
    !lex_fragment(&both, 0).is_ok_and(|v| v.len() == 3 && v[0].span.hi as usize == a.len())
}

fn spelling<'a>(src: &'a str, t: &Token) -> &'a str {
    match t.tok {
        Tok::Newline | Tok::Indent | Tok::Dedent | Tok::Eof => "",
        _ => &src[t.span.lo as usize..t.span.hi as usize],
    }
}

pub fn compact(src: &str, v1: bool) -> Result<String, String> {
    parser::parse(src, v1).map_err(|d| d.to_string())?;
    let tokens = lex(src).map_err(|d| d.to_string())?;
    let mut it = tokens.iter().peekable();
    let mut out = String::with_capacity(src.len());
    let mut offset = 0;
    let mut block = 0usize;
    let mut depth = 0usize;
    let mut pending_blank = false;
    let mut widths = vec![0];
    for line in src.split_inclusive('\n') {
        let end = offset + line.len();
        let mut prev = None;
        let mut tail = offset;
        while let Some(t) = it.next_if(|t| (t.span.lo as usize) < end) {
            match t.tok {
                Tok::Indent => {
                    block += 1;
                    widths.push((t.span.hi - t.span.lo) as usize);
                    continue;
                }
                Tok::Dedent => {
                    block -= 1;
                    widths.pop();
                    continue;
                }
                Tok::Newline | Tok::Eof => continue,
                _ => (),
            }
            if matches!(t.tok, Tok::RBrace | Tok::RParen | Tok::RBrack) {
                depth = depth.saturating_sub(1)
            }
            let word = spelling(src, t);
            if let Some(last) = prev {
                if gap(last, word) {
                    out.push(' ');
                }
            } else {
                if pending_blank && !out.is_empty() {
                    out.push('\n');
                }
                pending_blank = false;
                out.extend(std::iter::repeat_n(' ', block + depth));
            }
            out.push_str(word);
            if matches!(t.tok, Tok::LBrace | Tok::LParen | Tok::LBrack) {
                depth += 1;
            }
            prev = Some(word);
            tail = t.span.hi as usize;
        }
        let rest = &src[tail..end];
        let comment = rest.trim_matches([' ', '\t', '\r', '\n']);
        if comment.starts_with('#') {
            if prev.is_some() {
                out.push(' ');
            } else {
                if pending_blank && !out.is_empty() {
                    out.push('\n');
                }
                pending_blank = false;
                let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
                let level = if depth > 0 {
                    block + depth
                } else {
                    widths.partition_point(|&w| w < spaces)
                };
                out.extend(std::iter::repeat_n(' ', level));
            }
            out.push_str(comment);
        } else if !comment.is_empty() {
            return Err("unexpected source fragment; no changes made".into());
        }
        if prev.is_some() || !comment.is_empty() {
            out.push('\n');
        } else {
            pending_blank = true;
        }
        offset = end;
    }
    let after = lex(&out).map_err(|d| d.to_string())?;
    if tokens.len() != after.len()
        || tokens.iter().zip(after.iter()).any(|(a, b)| {
            std::mem::discriminant(&a.tok) != std::mem::discriminant(&b.tok)
                || spelling(src, a) != spelling(&out, b)
        })
    {
        return Err("formatting would change tokens; no changes made".into());
    }
    parser::parse(&out, v1).map_err(|d| d.to_string())?;
    Ok(out)
}

pub fn run(args: &[String], mut v1: bool) -> Result<(), String> {
    let mut check = false;
    let mut files = vec![];
    for arg in args {
        match arg.as_str() {
            "--check" if !check => check = true,
            "--v1" if !v1 => v1 = true,
            s if !s.starts_with('-') && s.ends_with(".th") => files.push(PathBuf::from(s)),
            _ => return Err("usage: thorn fmt [--v1] [--check] [FILE.th ...]".into()),
        }
    }
    if files.is_empty() {
        let root = project::find_root(&std::env::current_dir().map_err(|e| e.to_string())?)?;
        files = project::sources(&root.join("src"), true)?;
        let tests = root.join("tests");
        if tests.try_exists().map_err(|e| e.to_string())? {
            files.extend(project::sources(&tests, true)?);
        }
        v1 = true;
    }
    files.sort();
    files.dedup();
    let mut changes = Vec::new();
    for file in files {
        if !fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
            return Err(format!(
                "{}: expected a regular source file",
                file.display()
            ));
        }
        let text = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let lf = text.replace("\r\n", "\n");
        let mut output = compact(&lf, v1).map_err(|e| format!("{}: {e}", file.display()))?;
        if lf == output {
            continue;
        }
        if text.contains("\r\n") {
            output = output.replace('\n', "\r\n");
        }
        changes.push((file, text, output));
    }
    for (path, before, formatted) in &changes {
        if check {
            println!("{}", path.display());
        } else {
            if fs::read(path).map_err(|e| e.to_string())? != before.as_bytes() {
                return Err(format!("{} changed during formatting", path.display()));
            }
            project::replace(path, formatted)?;
        }
    }
    if check && !changes.is_empty() {
        return Err(format!("{} file(s) need formatting", changes.len()));
    }
    Ok(())
}
#[test]
fn idempotent_corpus() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for dir in [
        "std",
        "../examples",
        "../bench/tasks",
        "../bench/tasks-phase4",
    ] {
        let path = root.join(dir);
        // The corpus explicitly includes examples made of several projects.
        for source in project::scan_sources(&path, true, false).unwrap() {
            let text = fs::read_to_string(&source).unwrap().replace("\r\n", "\n");
            let formatted =
                compact(&text, true).unwrap_or_else(|e| panic!("{}: {e}", source.display()));
            assert_eq!(
                compact(&formatted, true).unwrap(),
                formatted,
                "{}",
                source.display()
            );
        }
    }
}
