//! Source positions and compiler diagnostics.
//!
//! Diagnostics are rendered compactly (one header line, the source line, a caret line and an
//! optional help line) because their main reader is an AI agent paying for every token.

use std::fmt::{self, Write as _};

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

/// Stable, coarse diagnostic categories for the check CLI.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticCode {
    Parse,
    Type,
    Read,
}

impl DiagnosticCode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Parse => "THORN_PARSE",
            Self::Type => "THORN_TYPE",
            Self::Read => "THORN_READ",
        }
    }
}

pub const CHECK_JSON_SUCCESS: &str = r#"{"version":1,"diagnostics":[]}"#;

fn json_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0}'..='\u{1f}' => write!(out, "\\u{:04x}", u32::from(ch)).unwrap(),
            _ => out.push(ch),
        }
    }
    out.push('"');
}

type Position = (usize, usize);

fn check_json(
    path: &str,
    code: DiagnosticCode,
    message: &str,
    help: Option<&str>,
    span: Option<(Position, Position)>,
) -> String {
    let mut out = String::from(r#"{"version":1,"diagnostics":[{"severity":"error","code":"#);
    json_string(&mut out, code.as_str());
    out.push_str(r#","path":"#);
    json_string(&mut out, path);
    out.push_str(r#","span":"#);
    if let Some(((line, column), (end_line, end_column))) = span {
        write!(
            out,
            r#"{{"start":{{"line":{line},"column":{column}}},"end":{{"line":{end_line},"column":{end_column}}}}}"#
        )
        .unwrap();
    } else {
        out.push_str("null");
    }
    out.push_str(r#","message":"#);
    json_string(&mut out, message);
    out.push_str(r#","help":"#);
    if let Some(help) = help {
        json_string(&mut out, help);
    } else {
        out.push_str("null");
    }
    out.push_str("}]}");
    out
}

/// A file read failure has no source location.
pub fn render_check_read_error_json(path: &str, message: &str) -> String {
    check_json(path, DiagnosticCode::Read, message, None, None)
}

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

    /// 1-based line and code-point column of a byte offset.
    ///
    /// Pin offsets after EOF to EOF and offsets inside a character to its first byte.
    pub fn line_col(&self, pos: u32) -> (usize, usize) {
        let mut pos = (pos as usize).min(self.text.len());
        while !self.text.is_char_boundary(pos) {
            pos -= 1;
        }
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

    fn span_positions(&self, span: Span) -> (Position, Position) {
        (self.line_col(span.lo), self.line_col(span.hi.max(span.lo)))
    }

    /// Emit one check response with a half-open source span.
    pub fn render_check_json(&self, d: &Diag, code: DiagnosticCode) -> String {
        check_json(
            &self.path,
            code,
            &d.msg,
            d.help.as_deref(),
            Some(self.span_positions(d.span)),
        )
    }

    pub fn render(&self, d: &Diag) -> String {
        let ((line, col), (end_line, end_col)) = self.span_positions(d.span);
        let text = self.line_text(line);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_columns_follow_code_point_boundaries() {
        let source = Source::new("unicode.th", "é🐝X\n界");
        let positions = [
            (1, 1),
            (1, 1),
            (1, 2),
            (1, 2),
            (1, 2),
            (1, 2),
            (1, 3),
            (1, 4),
            (2, 1),
            (2, 1),
            (2, 1),
            (2, 2),
        ];
        for (offset, position) in positions.into_iter().enumerate() {
            assert_eq!(source.line_col(offset as u32), position);
        }
        assert_eq!(source.line_col(50), (2, 2));
    }

    #[test]
    fn check_json_escapes_strings_and_preserves_a_half_open_span() {
        let source = Source::new("p\\ath \"é\"\t.th", "é>\n");
        let d = Diag::new(Span::new(2, 3), "quote: \" slash: \\ nul: \0")
            .help("line\nreturn\rform\u{c}tab\t");
        assert_eq!(
            source.render_check_json(&d, DiagnosticCode::Parse),
            concat!(
                r#"{"version":1,"diagnostics":[{"severity":"error","code":"THORN_PARSE","path":"p\\ath \"é\"\t.th","#,
                r#""span":{"start":{"line":1,"column":2},"end":{"line":1,"column":3}},"#,
                r#""message":"quote: \" slash: \\ nul: \u0000","help":"line\nreturn\rform\u000ctab\t"}]}"#
            ),
        );
    }
}
