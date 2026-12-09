//! Source positions and compiler diagnostics.
//!
//! Diagnostics are rendered compactly (one header line, the source line, a caret line and an
//! optional help line) because their main reader is an AI agent paying for every token.

use std::fmt;

/// A half-open byte range `[lo, hi)` in the source text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub lo: u32,
    pub hi: u32,
}

impl Span {
    pub fn new(lo: usize, hi: usize) -> Span {
        Span {
            lo: lo as u32,
            hi: hi as u32,
        }
    }

    /// The smallest span covering both `self` and `other`.
    pub fn to(self, other: Span) -> Span {
        Span {
            lo: self.lo.min(other.lo),
            hi: self.hi.max(other.hi),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub span: Span,
    pub msg: String,
    pub help: Option<String>,
}

impl Diag {
    pub fn new(span: Span, msg: impl Into<String>) -> Diag {
        Diag {
            span,
            msg: msg.into(),
            help: None,
        }
    }

    pub fn help(mut self, help: impl Into<String>) -> Diag {
        self.help = Some(help.into());
        self
    }
}

pub type Result<T> = std::result::Result<T, Diag>;

/// A source file with a precomputed line index.
pub struct Source {
    pub path: String,
    pub text: String,
    line_starts: Vec<usize>,
}

impl Source {
    pub fn new(path: impl Into<String>, text: impl Into<String>) -> Source {
        let text: String = text.into();
        let line_starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Source {
            path: path.into(),
            text,
            line_starts,
        }
    }

    /// 1-based line and column of a byte offset.
    pub fn line_col(&self, pos: u32) -> (usize, usize) {
        let pos = (pos as usize).min(self.text.len());
        let line = self.line_starts.partition_point(|&s| s <= pos) - 1;
        let col = self.text[self.line_starts[line]..pos].chars().count() + 1;
        (line + 1, col)
    }

    pub fn line_text(&self, line: usize) -> &str {
        let start = self.line_starts[line - 1];
        let end = self
            .line_starts
            .get(line)
            .copied()
            .unwrap_or(self.text.len());
        self.text[start..end].trim_end_matches(['\n', '\r'])
    }

    pub fn render(&self, d: &Diag) -> String {
        let (line, col) = self.line_col(d.span.lo);
        let text = self.line_text(line);
        let (end_line, end_col) = self.line_col(d.span.hi.max(d.span.lo + 1));
        let width = if end_line == line {
            end_col.saturating_sub(col).max(1)
        } else {
            1
        };
        let gutter = line.to_string();
        let mut out = format!("{}:{}:{}: error: {}\n", self.path, line, col, d.msg);
        out += &format!("{} | {}\n", gutter, text);
        out += &format!(
            "{} | {}{}\n",
            " ".repeat(gutter.len()),
            " ".repeat(col - 1),
            "^".repeat(width)
        );
        if let Some(help) = &d.help {
            out += &format!("help: {}\n", help);
        }
        out
    }
}

impl fmt::Display for Diag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.msg)
    }
}
