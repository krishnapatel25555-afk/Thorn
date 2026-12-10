//! Format specs inside string interpolation, e.g. `{x:.2f}`, `{n:>5}`, `{n:08,}`.
//!
//! The syntax follows Python's format mini-language:
//! `[[fill]align][sign][0][width][,][.precision][type]`.

use crate::types::{Num, TyKind};

#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub fill: char,
    /// `<`, `>` or `^`; 0 means the type's default (numbers right, text left).
    pub align: char,
    /// `+`, `-` or ` `.
    pub sign: char,
    pub zero: bool,
    pub width: usize,
    pub comma: bool,
    pub precision: Option<usize>,
    /// Presentation type, or 0 for the default.
    pub ty: char,
}

pub fn parse(spec: &str) -> Result<Spec, String> {
    let chars: Vec<char> = spec.chars().collect();
    let mut i = 0;
    let mut s = Spec {
        fill: ' ',
        align: '\0',
        sign: '-',
        zero: false,
        width: 0,
        comma: false,
        precision: None,
        ty: '\0',
    };
    let is_align = |c: char| matches!(c, '<' | '>' | '^');
    if chars.len() >= 2 && is_align(chars[1]) {
        s.fill = chars[0];
        s.align = chars[1];
        i = 2;
    } else if !chars.is_empty() && is_align(chars[0]) {
        s.align = chars[0];
        i = 1;
    }
    if i < chars.len() && matches!(chars[i], '+' | '-' | ' ') {
        s.sign = chars[i];
        i += 1;
    }
    if i < chars.len() && chars[i] == '0' {
        s.zero = true;
        i += 1;
    }
    let start = i;
    while i < chars.len() && chars[i].is_ascii_digit() {
        i += 1;
    }
    if i > start {
        s.width = chars[start..i]
            .iter()
            .collect::<String>()
            .parse()
            .map_err(|_| "format width is too large".to_string())?;
    }
    if i < chars.len() && chars[i] == ',' {
        s.comma = true;
        i += 1;
    }
    if i < chars.len() && chars[i] == '.' {
        i += 1;
        let start = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return Err("format precision needs digits after `.`".into());
        }
        let p: usize = chars[start..i]
            .iter()
            .collect::<String>()
            .parse()
            .map_err(|_| "format precision is too large".to_string())?;
        if p > 100 {
            return Err("format precision is too large (at most 100)".into());
        }
        s.precision = Some(p);
    }
    if i < chars.len() {
        s.ty = chars[i];
        i += 1;
    }
    if i != chars.len() {
        return Err(format!("invalid format spec `{spec}`"));
    }
    if s.width > 1000 {
        return Err("format width is too large (at most 1000)".into());
    }
    Ok(s)
}

/// Check that `spec` makes sense for a value of the given type.
pub fn validate(spec: &str, kind: &TyKind) -> Result<(), String> {
    let s = parse(spec)?;
    if !s.fill.is_ascii() {
        return Err(format!("the fill character in `{spec}` must be ASCII"));
    }
    let ok = match kind {
        TyKind::Int | TyKind::Num(_) if *kind != TyKind::Num(Num::F32) => matches!(
            s.ty,
            '\0' | 'd' | 'x' | 'X' | 'o' | 'b' | 'f' | 'F' | 'e' | 'E' | 'g' | 'G' | '%'
        ),
        TyKind::Float | TyKind::Num(_) => {
            matches!(s.ty, '\0' | 'f' | 'F' | 'e' | 'E' | 'g' | 'G' | '%')
        }
        TyKind::Str | TyKind::Bool => {
            // a precision truncates text, as in Python: `{s:.3}`
            matches!(s.ty, '\0' | 's') && !s.comma && s.sign == '-' && !s.zero
        }
        TyKind::List(_)
        | TyKind::Map(..)
        | TyKind::Set(_)
        | TyKind::Tuple(_)
        | TyKind::Record(_)
        | TyKind::Enum(_) => {
            s.ty == '\0' && s.precision.is_none() && !s.comma && s.sign == '-' && !s.zero
        }
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("format spec `{spec}` does not apply to this value"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_python_specs() {
        let s = parse(".2f").unwrap();
        assert_eq!((s.precision, s.ty), (Some(2), 'f'));
        let s = parse("*>10,").unwrap();
        assert_eq!((s.fill, s.align, s.width, s.comma), ('*', '>', 10, true));
        let s = parse("08x").unwrap();
        assert_eq!((s.zero, s.width, s.ty), (true, 8, 'x'));
        assert!(parse(".f").is_err());
        assert!(parse("10q2").is_err());
    }

    #[test]
    fn validates_against_types() {
        assert!(validate(".2f", &TyKind::Float).is_ok());
        assert!(validate("x", &TyKind::Float).is_err());
        assert!(validate("<5", &TyKind::Str).is_ok());
        assert!(validate(".2f", &TyKind::Str).is_err());
    }
}
