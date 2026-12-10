//! Lexer: turns source text into tokens, including the layout tokens `Newline`, `Indent` and
//! `Dedent` that make indentation significant (as in Python). Inside `()`, `[]` and `{}` newlines
//! and indentation are ignored, so bracketed expressions may span lines.

use crate::diag::{Diag, Result, Span};

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    /// Up to `u64::MAX`; whether it fits the type it gets is checked with the types.
    Int(i128),
    Float(f64),
    Str(Vec<StrPart>),
    Ident(String),
    // keywords
    If,
    Elif,
    Else,
    While,
    For,
    In,
    Break,
    Continue,
    Return,
    Match,
    Type,
    True,
    False,
    // layout
    Newline,
    Indent,
    Dedent,
    Eof,
    // punctuation and operators
    LParen,
    RParen,
    LBrack,
    RBrack,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Semi,
    Dot,
    Arrow,
    Question,
    /// `??` (v1): fallback when the left side fails.
    QuestionQuestion,
    Plus,
    Minus,
    Star,
    Slash,
    SlashSlash,
    Percent,
    StarStar,
    Assign,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    SlashSlashEq,
    PercentEq,
    EqEq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    AndAnd,
    OrOr,
    Bang,
    NotIn,
    Amp,
    Pipe,
    Caret,
    Shl,
    Shr,
    // wrapping arithmetic (v1)
    PlusPct,
    MinusPct,
    StarPct,
    ShlPct,
}

/// A piece of a string literal: literal text, or an interpolated expression `{expr:spec}`.
/// Interpolated expressions are kept as source ranges and parsed by the parser.
#[derive(Clone, Debug, PartialEq)]
pub enum StrPart {
    Lit(String),
    Expr {
        lo: usize,
        hi: usize,
        spec: Option<String>,
    },
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

/// Tokens that can begin an expression. After `x?`, any other token means the `?` passes an
/// error up; one of these means `?` starts the conditional `c?a:b`.
pub(crate) fn starts_expr(t: &Tok) -> bool {
    matches!(
        t,
        Tok::Int(_)
            | Tok::Float(_)
            | Tok::Str(_)
            | Tok::Ident(_)
            | Tok::True
            | Tok::False
            | Tok::LParen
            | Tok::LBrack
            | Tok::LBrace
            | Tok::Minus
            | Tok::Bang
            | Tok::If
            | Tok::Match
    )
}

pub fn describe(t: &Tok) -> String {
    match t {
        Tok::Int(n) => format!("number {n}"),
        Tok::Float(f) => format!("number {f}"),
        Tok::Str(_) => "string".into(),
        Tok::Ident(s) => format!("`{s}`"),
        Tok::Newline => "end of line".into(),
        Tok::Indent => "indentation".into(),
        Tok::Dedent => "end of block".into(),
        Tok::Eof => "end of file".into(),
        other => format!("`{}`", symbol(other)),
    }
}

fn symbol(t: &Tok) -> &'static str {
    use Tok::*;
    match t {
        If => "if",
        Elif => "elif",
        Else => "else",
        While => "while",
        For => "for",
        In => "in",
        Break => "break",
        Continue => "continue",
        Return => "return",
        Match => "match",
        Type => "type",
        True => "true",
        False => "false",
        LParen => "(",
        RParen => ")",
        LBrack => "[",
        RBrack => "]",
        LBrace => "{",
        RBrace => "}",
        Comma => ",",
        Colon => ":",
        Semi => ";",
        Dot => ".",
        Arrow => "->",
        Question => "?",
        QuestionQuestion => "??",
        PlusPct => "+%",
        MinusPct => "-%",
        StarPct => "*%",
        ShlPct => "<<%",
        Plus => "+",
        Minus => "-",
        Star => "*",
        Slash => "/",
        SlashSlash => "//",
        Percent => "%",
        StarStar => "**",
        Assign => "=",
        PlusEq => "+=",
        MinusEq => "-=",
        StarEq => "*=",
        SlashEq => "/=",
        SlashSlashEq => "//=",
        PercentEq => "%=",
        EqEq => "==",
        Ne => "!=",
        Lt => "<",
        Gt => ">",
        Le => "<=",
        Ge => ">=",
        AndAnd => "&&",
        OrOr => "||",
        Bang => "!",
        NotIn => "!in",
        Amp => "&",
        Pipe => "|",
        Caret => "^",
        Shl => "<<",
        Shr => ">>",
        _ => "?",
    }
}

fn keyword(s: &str) -> Option<Tok> {
    Some(match s {
        "if" => Tok::If,
        "elif" => Tok::Elif,
        "else" => Tok::Else,
        "while" => Tok::While,
        "for" => Tok::For,
        "in" => Tok::In,
        "break" => Tok::Break,
        "continue" => Tok::Continue,
        "return" => Tok::Return,
        "match" => Tok::Match,
        "type" => Tok::Type,
        "true" => Tok::True,
        "false" => Tok::False,
        _ => return None,
    })
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_ident_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    /// Byte offset added to every span (non-zero when lexing an interpolated expression).
    base: usize,
    depth: usize,
    indents: Vec<usize>,
    out: Vec<Token>,
    layout: bool,
}

/// Tokenize a whole file (with layout tokens).
pub fn lex(src: &str) -> Result<Vec<Token>> {
    lex_at(src, 0)
}

/// Tokenize a whole file whose spans start at `base`.
pub fn lex_at(src: &str, base: usize) -> Result<Vec<Token>> {
    Lexer::new(src, base, true).run()
}

/// Tokenize an interpolated expression found at byte offset `base` (no layout tokens).
pub fn lex_fragment(src: &str, base: usize) -> Result<Vec<Token>> {
    Lexer::new(src, base, false).run()
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str, base: usize, layout: bool) -> Self {
        Lexer {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            base,
            depth: 0,
            indents: vec![0],
            out: Vec::new(),
            layout,
        }
    }

    fn span(&self, lo: usize, hi: usize) -> Span {
        Span::new(lo + self.base, hi + self.base)
    }

    fn err(&self, lo: usize, hi: usize, msg: impl Into<String>) -> Diag {
        Diag::new(self.span(lo, hi), msg)
    }

    fn peek(&self, k: usize) -> u8 {
        *self.bytes.get(self.pos + k).unwrap_or(&0)
    }

    fn push(&mut self, tok: Tok, lo: usize) {
        self.out.push(Token {
            tok,
            span: self.span(lo, self.pos),
        });
    }

    fn last_is_layout(&self) -> bool {
        matches!(
            self.out.last().map(|t| &t.tok),
            None | Some(Tok::Newline | Tok::Indent | Tok::Dedent)
        )
    }

    fn run(mut self) -> Result<Vec<Token>> {
        if self.layout {
            self.line_start()?;
        }
        while self.pos < self.bytes.len() {
            let c = self.peek(0);
            match c {
                b'\n' => {
                    self.pos += 1;
                    if self.depth == 0 && self.layout {
                        if !self.last_is_layout() {
                            self.push(Tok::Newline, self.pos - 1);
                        }
                        self.line_start()?;
                    }
                }
                b' ' | b'\t' | b'\r' => self.pos += 1,
                b'#' => {
                    while self.pos < self.bytes.len() && self.peek(0) != b'\n' {
                        self.pos += 1;
                    }
                }
                b'"' => self.string()?,
                b'0'..=b'9' => self.number()?,
                c if is_ident_start(c) => self.ident(),
                _ => self.punct()?,
            }
        }
        if self.layout {
            if !self.last_is_layout() {
                self.push(Tok::Newline, self.pos);
            }
            while self.indents.len() > 1 {
                self.indents.pop();
                self.push(Tok::Dedent, self.pos);
            }
        }
        self.push(Tok::Eof, self.pos);
        Ok(self.out)
    }

    /// Called at the start of each physical line outside brackets: measures indentation, skips
    /// blank and comment-only lines, and emits Indent/Dedent tokens.
    fn line_start(&mut self) -> Result<()> {
        loop {
            let start = self.pos;
            let mut width = 0;
            while matches!(self.peek(0), b' ' | b'\t') {
                width += 1;
                self.pos += 1;
            }
            match self.peek(0) {
                b'\r' if self.peek(1) == b'\n' => self.pos += 2,
                b'\n' => self.pos += 1,
                b'#' => {
                    while self.pos < self.bytes.len() && self.peek(0) != b'\n' {
                        self.pos += 1;
                    }
                    if self.pos < self.bytes.len() {
                        self.pos += 1;
                    }
                }
                0 if self.pos >= self.bytes.len() => return Ok(()),
                _ => {
                    let top = *self.indents.last().unwrap();
                    if width > top {
                        self.indents.push(width);
                        self.push(Tok::Indent, start);
                    } else {
                        while width < *self.indents.last().unwrap() {
                            self.indents.pop();
                            self.push(Tok::Dedent, self.pos);
                        }
                        if width != *self.indents.last().unwrap() {
                            return Err(self
                                .err(start, self.pos, "indentation does not match any enclosing block")
                                .help("indent each block consistently (one space per level is canonical)"));
                        }
                    }
                    return Ok(());
                }
            }
        }
    }

    fn ident(&mut self) {
        let lo = self.pos;
        while is_ident_char(self.peek(0)) {
            self.pos += 1;
        }
        let word = &self.src[lo..self.pos];
        let tok = keyword(word).unwrap_or_else(|| Tok::Ident(word.to_string()));
        self.push(tok, lo);
    }

    fn number(&mut self) -> Result<()> {
        let lo = self.pos;
        let radix = match (self.peek(0), self.peek(1)) {
            (b'0', b'x' | b'X') => 16,
            (b'0', b'b' | b'B') => 2,
            (b'0', b'o' | b'O') => 8,
            _ => 10,
        };
        if radix != 10 {
            self.pos += 2;
            let start = self.pos;
            while self.peek(0).is_ascii_alphanumeric() || self.peek(0) == b'_' {
                self.pos += 1;
            }
            let digits: String = self.src[start..self.pos]
                .chars()
                .filter(|&c| c != '_')
                .collect();
            let value = i128::from_str_radix(&digits, radix)
                .ok()
                .filter(|&v| v <= u64::MAX as i128)
                .ok_or_else(|| self.err(lo, self.pos, "invalid or too large integer literal"))?;
            self.push(Tok::Int(value), lo);
            return Ok(());
        }
        let mut is_float = false;
        while self.peek(0).is_ascii_digit() || self.peek(0) == b'_' {
            self.pos += 1;
        }
        if self.peek(0) == b'.' && self.peek(1).is_ascii_digit() {
            is_float = true;
            self.pos += 1;
            while self.peek(0).is_ascii_digit() || self.peek(0) == b'_' {
                self.pos += 1;
            }
        }
        if matches!(self.peek(0), b'e' | b'E')
            && (self.peek(1).is_ascii_digit()
                || (matches!(self.peek(1), b'+' | b'-') && self.peek(2).is_ascii_digit()))
        {
            is_float = true;
            self.pos += 2;
            while self.peek(0).is_ascii_digit() {
                self.pos += 1;
            }
        }
        let text: String = self.src[lo..self.pos]
            .chars()
            .filter(|&c| c != '_')
            .collect();
        if is_float {
            let value: f64 = text
                .parse()
                .map_err(|_| self.err(lo, self.pos, "invalid float literal"))?;
            self.push(Tok::Float(value), lo);
        } else {
            let value: i128 = text
                .parse()
                .ok()
                .filter(|&v: &i128| v <= u64::MAX as i128)
                .ok_or_else(|| self.err(lo, self.pos, "integer literal does not fit in 64 bits"))?;
            self.push(Tok::Int(value), lo);
        }
        Ok(())
    }

    fn string(&mut self) -> Result<()> {
        let lo = self.pos;
        self.pos += 1;
        let mut parts = Vec::new();
        let mut lit = String::new();
        loop {
            let c = self.peek(0);
            match c {
                0 if self.pos >= self.bytes.len() => {
                    return Err(self.err(lo, self.pos, "unterminated string"))
                }
                b'\n' => {
                    return Err(self
                        .err(lo, self.pos, "unterminated string")
                        .help("strings cannot span lines; use \\n for a newline"))
                }
                b'"' => {
                    self.pos += 1;
                    break;
                }
                b'\\' => {
                    let esc_lo = self.pos;
                    self.pos += 2;
                    match self.bytes.get(self.pos - 1).copied().unwrap_or(0) {
                        b'n' => lit.push('\n'),
                        b't' => lit.push('\t'),
                        b'r' => lit.push('\r'),
                        b'0' => lit.push('\0'),
                        b'\\' => lit.push('\\'),
                        b'"' => lit.push('"'),
                        b'\'' => lit.push('\''),
                        b'{' => lit.push('{'),
                        b'}' => lit.push('}'),
                        b'x' => {
                            let hex = self.src.get(self.pos..self.pos + 2).unwrap_or("");
                            let v = u8::from_str_radix(hex, 16).map_err(|_| {
                                self.err(esc_lo, self.pos, "\\x needs two hex digits")
                            })?;
                            if v > 0x7f {
                                return Err(self.err(
                                    esc_lo,
                                    self.pos + 2,
                                    "\\x escapes must be ASCII (00-7f); use \\u{...}",
                                ));
                            }
                            lit.push(v as char);
                            self.pos += 2;
                        }
                        b'u' => {
                            let close = self.src[self.pos..].find('}').map(|i| self.pos + i);
                            let ch = (self.peek(0) == b'{')
                                .then_some(close)
                                .flatten()
                                .and_then(|end| {
                                    u32::from_str_radix(&self.src[self.pos + 1..end], 16)
                                        .ok()
                                        .map(|v| (v, end))
                                })
                                .and_then(|(v, end)| char::from_u32(v).map(|c| (c, end)));
                            let (ch, end) = ch.ok_or_else(|| {
                                self.err(esc_lo, self.pos, "expected \\u{hex code point}")
                            })?;
                            lit.push(ch);
                            self.pos = end + 1;
                        }
                        _ => return Err(self.err(esc_lo, self.pos, "unknown escape sequence")),
                    }
                }
                b'{' if self.peek(1) == b'{' => {
                    lit.push('{');
                    self.pos += 2;
                }
                b'}' if self.peek(1) == b'}' => {
                    lit.push('}');
                    self.pos += 2;
                }
                // A `}` outside an interpolation, and a `{` that cannot start an expression (as in
                // "{" or "{}"), are literal text.
                b'}' => {
                    lit.push('}');
                    self.pos += 1;
                }
                b'{' if !starts_interpolation(self.peek(1)) => {
                    lit.push('{');
                    self.pos += 1;
                }
                b'{' => {
                    if !lit.is_empty() {
                        parts.push(StrPart::Lit(std::mem::take(&mut lit)));
                    }
                    parts.push(self.interpolation()?);
                }
                _ => {
                    let ch = self.src[self.pos..].chars().next().unwrap();
                    lit.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
        if !lit.is_empty() || parts.is_empty() {
            parts.push(StrPart::Lit(lit));
        }
        self.push(Tok::Str(parts), lo);
        Ok(())
    }

    /// Scans `{expr}` or `{expr:spec}` starting at `{`. A `:` at nesting depth 0 starts the format
    /// spec unless it closes a pending `?` (the conditional operator `c?a:b`).
    fn interpolation(&mut self) -> Result<StrPart> {
        let open = self.pos;
        self.pos += 1;
        let lo = self.pos;
        let mut depth = 0usize;
        let mut pending_q = 0usize;
        let mut hi = None;
        loop {
            let c = self.peek(0);
            match c {
                0 | b'\n' => {
                    return Err(self
                        .err(open, self.pos, "unterminated `{` in string")
                        .help("write `{{` for a literal brace"))
                }
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' => depth = depth.saturating_sub(1),
                b'}' if depth > 0 => depth -= 1,
                b'}' => break,
                b'?' if depth == 0 && self.peek(1) == b'?' => self.pos += 1,
                b'?' if depth == 0 => {
                    // The parser treats '?' as ternary only before an expression.
                    // A postfix '?' must not consume ':' from the format or an outer ternary.
                    if begins_expr(&self.src[self.pos + 1..]) {
                        pending_q += 1;
                    }
                }
                b':' if depth == 0 && pending_q > 0 => pending_q -= 1,
                b':' if depth == 0 => {
                    hi = Some(self.pos);
                    let spec_lo = self.pos + 1;
                    while self.peek(0) != b'}' {
                        if matches!(self.peek(0), 0 | b'\n') {
                            return Err(self.err(open, self.pos, "unterminated format spec"));
                        }
                        self.pos += 1;
                    }
                    let spec = self.src[spec_lo..self.pos].to_string();
                    self.pos += 1;
                    if hi == Some(lo) {
                        return Err(self.err(open, self.pos, "empty interpolation"));
                    }
                    return Ok(StrPart::Expr {
                        lo: lo + self.base,
                        hi: hi.unwrap() + self.base,
                        spec: Some(spec),
                    });
                }
                b'"' => {
                    // nested string literal inside the expression
                    self.pos += 1;
                    while !matches!(self.peek(0), b'"' | 0 | b'\n') {
                        if self.peek(0) == b'\\' {
                            self.pos += 1;
                        }
                        self.pos += 1;
                    }
                }
                _ => {}
            }
            self.pos += 1;
        }
        let hi = hi.unwrap_or(self.pos);
        self.pos += 1;
        if self.src[lo..hi].trim().is_empty() {
            return Err(self
                .err(open, self.pos, "empty interpolation")
                .help("write `{{` for a literal brace"));
        }
        Ok(StrPart::Expr {
            lo: lo + self.base,
            hi: hi + self.base,
            spec: None,
        })
    }

    fn punct(&mut self) -> Result<()> {
        use Tok::*;
        let lo = self.pos;
        let (c0, c1, c2) = (self.peek(0), self.peek(1), self.peek(2));
        let (tok, len) = match (c0, c1, c2) {
            (b'/', b'/', b'=') => (SlashSlashEq, 3),
            (b'<', b'<', b'%') => (ShlPct, 3),
            (b'!', b'i', b'n') if !is_ident_char(self.peek(3)) => (NotIn, 3),
            (b'/', b'/', _) => (SlashSlash, 2),
            (b'*', b'*', _) => (StarStar, 2),
            (b'-', b'>', _) => (Arrow, 2),
            (b'+', b'=', _) => (PlusEq, 2),
            (b'-', b'=', _) => (MinusEq, 2),
            (b'*', b'=', _) => (StarEq, 2),
            (b'/', b'=', _) => (SlashEq, 2),
            (b'%', b'=', _) => (PercentEq, 2),
            (b'=', b'=', _) => (EqEq, 2),
            (b'!', b'=', _) => (Ne, 2),
            (b'<', b'=', _) => (Le, 2),
            (b'>', b'=', _) => (Ge, 2),
            (b'<', b'<', _) => (Shl, 2),
            (b'>', b'>', _) => (Shr, 2),
            (b'&', b'&', _) => (AndAnd, 2),
            (b'|', b'|', _) => (OrOr, 2),
            (b'?', b'?', _) => (QuestionQuestion, 2),
            (b'+', b'%', _) => (PlusPct, 2),
            (b'-', b'%', _) => (MinusPct, 2),
            (b'*', b'%', _) => (StarPct, 2),
            (b'(', ..) => (LParen, 1),
            (b')', ..) => (RParen, 1),
            (b'[', ..) => (LBrack, 1),
            (b']', ..) => (RBrack, 1),
            (b'{', ..) => (LBrace, 1),
            (b'}', ..) => (RBrace, 1),
            (b',', ..) => (Comma, 1),
            (b':', ..) => (Colon, 1),
            (b';', ..) => (Semi, 1),
            (b'.', ..) => (Dot, 1),
            (b'?', ..) => (Question, 1),
            (b'+', ..) => (Plus, 1),
            (b'-', ..) => (Minus, 1),
            (b'*', ..) => (Star, 1),
            (b'/', ..) => (Slash, 1),
            (b'%', ..) => (Percent, 1),
            (b'=', ..) => (Assign, 1),
            (b'<', ..) => (Lt, 1),
            (b'>', ..) => (Gt, 1),
            (b'!', ..) => (Bang, 1),
            (b'&', ..) => (Amp, 1),
            (b'|', ..) => (Pipe, 1),
            (b'^', ..) => (Caret, 1),
            _ => {
                let ch = self.src[lo..].chars().next().unwrap();
                let hint = if ch == '\'' {
                    "strings use double quotes"
                } else {
                    "only ASCII is allowed outside strings and comments"
                };
                return Err(self
                    .err(
                        lo,
                        lo + ch.len_utf8(),
                        format!("unexpected character `{ch}`"),
                    )
                    .help(hint));
            }
        };
        self.pos += len;
        match tok {
            LParen | LBrack | LBrace => self.depth += 1,
            RParen | RBrack | RBrace => self.depth = self.depth.saturating_sub(1),
            _ => {}
        }
        self.push(tok, lo);
        Ok(())
    }
}

/// Classify only the next token after a top-level question mark; do not lex the
/// rest of the interpolation (which may include a format spec, not Thorn code).
fn begins_expr(rest: &str) -> bool {
    let rest = rest.trim_start_matches([' ', '\t', '\r']);
    let Some(&first) = rest.as_bytes().first() else {
        return false;
    };
    if first == b'"' || first.is_ascii_digit() {
        return true;
    }
    let mut next = Lexer::new(rest, 0, false);
    if is_ident_start(first) {
        next.ident();
    } else if next.punct().is_err() {
        return false;
    }
    starts_expr(&next.out[0].tok)
}

/// Whether `{` followed by `c` opens an interpolation: an expression or whitespace must follow.
fn starts_interpolation(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'(' | b'[' | b'-' | b'!' | b' ' | b'\t')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(src: &str) -> Vec<Tok> {
        lex(src).unwrap().into_iter().map(|t| t.tok).collect()
    }

    #[test]
    fn layout_tokens() {
        use Tok::*;
        let t = toks("f(x)=\n if x:\n  y\n z\nw\n");
        assert_eq!(
            t,
            vec![
                Ident("f".into()),
                LParen,
                Ident("x".into()),
                RParen,
                Assign,
                Newline,
                Indent,
                If,
                Ident("x".into()),
                Colon,
                Newline,
                Indent,
                Ident("y".into()),
                Newline,
                Dedent,
                Ident("z".into()),
                Newline,
                Dedent,
                Ident("w".into()),
                Newline,
                Eof
            ]
        );
    }

    #[test]
    fn brackets_join_lines_and_comments_vanish() {
        use Tok::*;
        let t = toks("x=[1,\n  2] # c\n# only comment\n\ny");
        assert_eq!(
            t,
            vec![
                Ident("x".into()),
                Assign,
                LBrack,
                Int(1),
                Comma,
                Int(2),
                RBrack,
                Newline,
                Ident("y".into()),
                Newline,
                Eof
            ]
        );
    }

    #[test]
    fn numbers_and_operators() {
        use Tok::*;
        assert_eq!(
            toks("1_000 0xff 2.5 1e3 a//=b !in c"),
            vec![
                Int(1000),
                Int(255),
                Float(2.5),
                Float(1000.0),
                Ident("a".into()),
                SlashSlashEq,
                Ident("b".into()),
                NotIn,
                Ident("c".into()),
                Newline,
                Eof
            ]
        );
    }

    #[test]
    fn interpolation_and_spec() {
        let src = r#""a{x}b{y:.2f}{{}}{c?1:2}""#;
        let t = toks(src);
        let Tok::Str(parts) = &t[0] else { panic!() };
        assert_eq!(parts[0], StrPart::Lit("a".into()));
        assert!(matches!(&parts[1], StrPart::Expr { spec: None, .. }));
        assert_eq!(parts[2], StrPart::Lit("b".into()));
        assert!(matches!(&parts[3], StrPart::Expr { spec: Some(s), .. } if s == ".2f"));
        assert_eq!(parts[4], StrPart::Lit("{}".into()));
        let StrPart::Expr { lo, hi, spec: None } = &parts[5] else {
            panic!()
        };
        assert_eq!(&src[*lo..*hi], "c?1:2");
    }

    #[test]
    fn bad_indentation_is_an_error() {
        assert!(lex("a\n  b\n c\n").is_err());
    }
}
