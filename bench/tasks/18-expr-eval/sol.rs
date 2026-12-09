use std::fmt;
use std::io::{BufWriter, Write};
use std::iter::Peekable;
use std::str::Chars;

enum Expr {
    Num(i64),
    Neg(Box<Expr>),
    Binary(char, Box<Expr>, Box<Expr>),
}

impl Expr {
    fn eval(&self) -> Option<i64> {
        match self {
            Expr::Num(n) => Some(*n),
            Expr::Neg(inner) => Some(-inner.eval()?),
            Expr::Binary(op, left, right) => {
                let (l, r) = (left.eval()?, right.eval()?);
                match op {
                    '+' => Some(l + r),
                    '-' => Some(l - r),
                    '*' => Some(l * r),
                    _ => l.checked_div(r),
                }
            }
        }
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Expr::Num(n) => write!(f, "{n}"),
            Expr::Neg(inner) => write!(f, "(neg {inner})"),
            Expr::Binary(op, left, right) => write!(f, "({op} {left} {right})"),
        }
    }
}

struct Parser<'a> {
    chars: Peekable<Chars<'a>>,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<char> {
        while self.chars.next_if(|c| c.is_whitespace()).is_some() {}
        self.chars.peek().copied()
    }

    fn binary_level(&mut self, ops: &[char], next: fn(&mut Self) -> Expr) -> Expr {
        let mut left = next(self);
        while let Some(op) = self.peek().filter(|c| ops.contains(c)) {
            self.chars.next();
            let right = next(self);
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        left
    }

    fn expr(&mut self) -> Expr {
        self.binary_level(&['+', '-'], Self::term)
    }

    fn term(&mut self) -> Expr {
        self.binary_level(&['*', '/'], Self::unary)
    }

    fn unary(&mut self) -> Expr {
        match self.peek() {
            Some('-') => {
                self.chars.next();
                Expr::Neg(Box::new(self.unary()))
            }
            Some('(') => {
                self.chars.next();
                let inner = self.expr();
                self.peek();
                self.chars.next();
                inner
            }
            _ => {
                let mut value = 0;
                while let Some(digit) = self.chars.next_if(char::is_ascii_digit) {
                    value = value * 10 + digit.to_digit(10).unwrap() as i64;
                }
                Expr::Num(value)
            }
        }
    }
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut out = BufWriter::new(std::io::stdout().lock());
    for line in input.lines().filter(|line| !line.trim().is_empty()) {
        let expr = Parser {
            chars: line.chars().peekable(),
        }
        .expr();
        match expr.eval() {
            Some(value) => writeln!(out, "{expr} = {value}").unwrap(),
            None => writeln!(out, "{expr} = error").unwrap(),
        }
    }
}
