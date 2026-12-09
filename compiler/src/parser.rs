//! Recursive-descent parser with precedence climbing for expressions.

use crate::ast::*;
use crate::diag::{Diag, Result, Span};
use crate::lexer::{describe, lex, lex_fragment, StrPart, Tok, Token};

pub fn parse(src: &str) -> Result<Program> {
    let tokens = lex(src)?;
    let mut next_id = 0;
    let mut p = Parser {
        src,
        toks: tokens,
        pos: 0,
        next_id: &mut next_id,
    };
    p.program()
}

struct Parser<'a, 'b> {
    src: &'a str,
    toks: Vec<Token>,
    pos: usize,
    next_id: &'b mut NodeId,
}

/// Binding power of binary operators (higher binds tighter).
fn binary_op(t: &Tok) -> Option<(BinOp, u8)> {
    use BinOp::*;
    Some(match t {
        Tok::OrOr => (Or, 1),
        Tok::AndAnd => (And, 2),
        Tok::EqEq => (Eq, 3),
        Tok::Ne => (Ne, 3),
        Tok::Lt => (Lt, 3),
        Tok::Gt => (Gt, 3),
        Tok::Le => (Le, 3),
        Tok::Ge => (Ge, 3),
        Tok::In => (In, 3),
        Tok::NotIn => (NotIn, 3),
        Tok::Pipe => (BitOr, 4),
        Tok::Caret => (BitXor, 5),
        Tok::Amp => (BitAnd, 6),
        Tok::Shl => (Shl, 7),
        Tok::Shr => (Shr, 7),
        Tok::Plus => (Add, 8),
        Tok::Minus => (Sub, 8),
        Tok::Star => (Mul, 9),
        Tok::Slash => (Div, 9),
        Tok::SlashSlash => (FloorDiv, 9),
        Tok::Percent => (Mod, 9),
        _ => return None,
    })
}

fn assign_op(t: &Tok) -> Option<Option<BinOp>> {
    Some(match t {
        Tok::Assign => None,
        Tok::PlusEq => Some(BinOp::Add),
        Tok::MinusEq => Some(BinOp::Sub),
        Tok::StarEq => Some(BinOp::Mul),
        Tok::SlashEq => Some(BinOp::Div),
        Tok::SlashSlashEq => Some(BinOp::FloorDiv),
        Tok::PercentEq => Some(BinOp::Mod),
        _ => return None,
    })
}

impl<'a, 'b> Parser<'a, 'b> {
    // ------------------------------------------------------------------ token helpers

    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }

    fn peek_at(&self, k: usize) -> &Tok {
        &self.toks[(self.pos + k).min(self.toks.len() - 1)].tok
    }

    fn span(&self) -> Span {
        self.toks[self.pos].span
    }

    fn prev_span(&self) -> Span {
        self.toks[self.pos.saturating_sub(1)].span
    }

    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == t {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, t: &Tok, what: &str) -> Result<Span> {
        if self.peek() == t {
            Ok(self.bump().span)
        } else {
            Err(self.unexpected(what))
        }
    }

    fn unexpected(&self, what: &str) -> Diag {
        Diag::new(
            self.span(),
            format!("expected {what}, found {}", describe(self.peek())),
        )
    }

    fn ident(&mut self, what: &str) -> Result<(String, Span)> {
        match self.peek().clone() {
            Tok::Ident(name) => Ok((name, self.bump().span)),
            _ => Err(self.unexpected(what)),
        }
    }

    fn id(&mut self) -> NodeId {
        *self.next_id += 1;
        *self.next_id
    }

    fn mk(&mut self, span: Span, kind: ExprKind) -> Expr {
        Expr {
            id: self.id(),
            span,
            kind,
        }
    }

    // ------------------------------------------------------------------ program structure

    fn program(&mut self) -> Result<Program> {
        let mut prog = Program::default();
        while self.peek() != &Tok::Eof {
            match self.peek() {
                Tok::Type => prog.types.push(self.type_def()?),
                Tok::Ident(_) if self.is_fn_def() => prog.fns.push(self.fn_def()?),
                Tok::Indent => return Err(Diag::new(self.span(), "unexpected indentation")),
                _ => prog.main.stmts.extend(self.stmt_line()?),
            }
        }
        Ok(prog)
    }

    /// `name(...)=` or `name(...):T=` starts a function definition.
    fn is_fn_def(&self) -> bool {
        if self.peek_at(1) != &Tok::LParen {
            return false;
        }
        let mut depth = 0usize;
        let mut i = self.pos + 1;
        while i < self.toks.len() {
            match self.toks[i].tok {
                Tok::LParen | Tok::LBrack | Tok::LBrace => depth += 1,
                Tok::RParen | Tok::RBrack | Tok::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        return matches!(
                            self.toks.get(i + 1).map(|t| &t.tok),
                            Some(Tok::Assign | Tok::Colon)
                        );
                    }
                }
                Tok::Newline | Tok::Eof => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    fn fn_def(&mut self) -> Result<FnDef> {
        let (name, name_span) = self.ident("function name")?;
        self.expect(&Tok::LParen, "`(`")?;
        let mut params = Vec::new();
        while self.peek() != &Tok::RParen {
            let (pname, pspan) = self.ident("parameter name")?;
            let ty = if self.eat(&Tok::Colon) {
                Some(self.type_expr()?)
            } else {
                None
            };
            params.push(Param {
                name: pname,
                ty,
                span: pspan,
            });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RParen, "`)` or `,`")?;
        let ret = if self.eat(&Tok::Colon) {
            Some(self.type_expr()?)
        } else {
            None
        };
        self.expect(&Tok::Assign, "`=` before the function body")?;
        let body = if self.peek() == &Tok::Newline {
            self.block()?
        } else if matches!(self.peek(), Tok::If | Tok::Match) {
            let e = self.compound_expr()?;
            Block {
                stmts: vec![Stmt {
                    span: e.span,
                    kind: StmtKind::Expr(e),
                }],
            }
        } else {
            let e = self.expr_or_tuple()?;
            self.end_of_line()?;
            Block {
                stmts: vec![Stmt {
                    span: e.span,
                    kind: StmtKind::Expr(e),
                }],
            }
        };
        Ok(FnDef {
            name,
            span: name_span,
            params,
            ret,
            body,
        })
    }

    fn type_def(&mut self) -> Result<TypeDef> {
        self.expect(&Tok::Type, "`type`")?;
        let (name, span) = self.ident("type name")?;
        if !name.starts_with(|c: char| c.is_ascii_uppercase()) {
            return Err(Diag::new(
                span,
                "type names must start with an uppercase letter",
            ));
        }
        let kind = if self.eat(&Tok::Assign) {
            let mut variants = Vec::new();
            loop {
                let (vname, vspan) = self.ident("variant name")?;
                if !vname.starts_with(|c: char| c.is_ascii_uppercase()) {
                    return Err(Diag::new(
                        vspan,
                        "variant names must start with an uppercase letter",
                    ));
                }
                let fields = if self.peek() == &Tok::LParen {
                    self.field_list()?
                } else {
                    Vec::new()
                };
                variants.push(VariantDef {
                    name: vname,
                    fields,
                    span: vspan,
                });
                if !self.eat(&Tok::Pipe) {
                    break;
                }
            }
            TypeDefKind::Enum(variants)
        } else if self.peek() == &Tok::LParen {
            TypeDefKind::Record(self.field_list()?)
        } else {
            return Err(self.unexpected("`(fields)` for a record or `=` for an enum"));
        };
        self.end_of_line()?;
        Ok(TypeDef { name, span, kind })
    }

    fn field_list(&mut self) -> Result<Vec<FieldDef>> {
        self.expect(&Tok::LParen, "`(`")?;
        let mut fields = Vec::new();
        while self.peek() != &Tok::RParen {
            let (name, span) = self.ident("field name")?;
            let ty = if self.eat(&Tok::Colon) {
                Some(self.type_expr()?)
            } else {
                None
            };
            fields.push(FieldDef { name, ty, span });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RParen, "`)` or `,`")?;
        Ok(fields)
    }

    fn type_expr(&mut self) -> Result<TypeExpr> {
        match self.peek().clone() {
            Tok::Ident(name) => {
                let span = self.bump().span;
                Ok(TypeExpr::Named(name, span))
            }
            Tok::LBrack => {
                self.bump();
                let elem = self.type_expr()?;
                self.expect(&Tok::RBrack, "`]`")?;
                Ok(TypeExpr::List(Box::new(elem)))
            }
            Tok::LBrace => {
                self.bump();
                let k = self.type_expr()?;
                if self.eat(&Tok::Colon) {
                    let v = self.type_expr()?;
                    self.expect(&Tok::RBrace, "`}`")?;
                    Ok(TypeExpr::Map(Box::new(k), Box::new(v)))
                } else {
                    self.expect(&Tok::RBrace, "`}`")?;
                    Ok(TypeExpr::Set(Box::new(k)))
                }
            }
            Tok::LParen => {
                self.bump();
                let mut items = Vec::new();
                while self.peek() != &Tok::RParen {
                    items.push(self.type_expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RParen, "`)`")?;
                Ok(TypeExpr::Tuple(items))
            }
            _ => Err(self.unexpected("a type")),
        }
    }

    // ------------------------------------------------------------------ statements

    /// An indented block: `Newline Indent stmt* Dedent`.
    fn block(&mut self) -> Result<Block> {
        self.expect(&Tok::Newline, "end of line")?;
        if self.peek() != &Tok::Indent {
            return Err(self.unexpected("an indented block"));
        }
        self.bump();
        let mut stmts = Vec::new();
        while !matches!(self.peek(), Tok::Dedent | Tok::Eof) {
            if matches!(self.peek(), Tok::Type)
                || (matches!(self.peek(), Tok::Ident(_)) && self.is_fn_def())
            {
                return Err(Diag::new(
                    self.span(),
                    "functions and types must be defined at the top level",
                ));
            }
            stmts.extend(self.stmt_line()?);
        }
        self.eat(&Tok::Dedent);
        Ok(Block { stmts })
    }

    /// The body after `:` — either an indented block or simple statements on the same line.
    fn suite(&mut self) -> Result<Block> {
        if self.peek() == &Tok::Newline {
            return self.block();
        }
        let mut stmts = vec![self.simple_stmt()?];
        while self.eat(&Tok::Semi) {
            if self.peek() == &Tok::Newline {
                break;
            }
            stmts.push(self.simple_stmt()?);
        }
        self.end_of_line()?;
        Ok(Block { stmts })
    }

    fn end_of_line(&mut self) -> Result<()> {
        match self.peek() {
            Tok::Newline => {
                self.bump();
                Ok(())
            }
            Tok::Eof | Tok::Dedent => Ok(()),
            _ => Err(self.unexpected("end of line")),
        }
    }

    /// One logical line: a compound statement, or simple statements separated by `;`.
    fn stmt_line(&mut self) -> Result<Vec<Stmt>> {
        match self.peek() {
            Tok::If | Tok::Match => {
                let e = self.compound_expr()?;
                Ok(vec![Stmt {
                    span: e.span,
                    kind: StmtKind::Expr(e),
                }])
            }
            Tok::While => {
                let lo = self.bump().span;
                let cond = self.expr()?;
                self.expect(&Tok::Colon, "`:` after the loop condition")?;
                let body = self.suite()?;
                Ok(vec![Stmt {
                    span: lo.to(cond.span),
                    kind: StmtKind::While { cond, body },
                }])
            }
            Tok::For => {
                let lo = self.bump().span;
                let mut vars = vec![self.ident("loop variable")?];
                while self.eat(&Tok::Comma) {
                    vars.push(self.ident("loop variable")?);
                }
                self.expect(&Tok::In, "`in`")?;
                let iter = self.expr()?;
                self.expect(&Tok::Colon, "`:` after the loop header")?;
                let body = self.suite()?;
                Ok(vec![Stmt {
                    span: lo.to(iter.span),
                    kind: StmtKind::For { vars, iter, body },
                }])
            }
            _ => {
                let first = self.simple_stmt_or_compound()?;
                let (mut stmts, compound) = (vec![first.0], first.1);
                if compound {
                    return Ok(stmts);
                }
                while self.eat(&Tok::Semi) {
                    if self.peek() == &Tok::Newline {
                        break;
                    }
                    stmts.push(self.simple_stmt()?);
                }
                self.end_of_line()?;
                Ok(stmts)
            }
        }
    }

    fn simple_stmt(&mut self) -> Result<Stmt> {
        let (stmt, compound) = self.simple_stmt_or_compound()?;
        if compound {
            return Err(Diag::new(
                stmt.span,
                "a block-valued `if`/`match` must start its own line",
            ));
        }
        Ok(stmt)
    }

    /// A simple statement; the bool is true when it ended with a block-valued right-hand side
    /// (which consumed its own line ending).
    fn simple_stmt_or_compound(&mut self) -> Result<(Stmt, bool)> {
        let lo = self.span();
        match self.peek() {
            Tok::Break => {
                self.bump();
                return Ok((
                    Stmt {
                        span: lo,
                        kind: StmtKind::Break,
                    },
                    false,
                ));
            }
            Tok::Continue => {
                self.bump();
                return Ok((
                    Stmt {
                        span: lo,
                        kind: StmtKind::Continue,
                    },
                    false,
                ));
            }
            Tok::Return => {
                self.bump();
                if matches!(
                    self.peek(),
                    Tok::Newline | Tok::Semi | Tok::Eof | Tok::Dedent
                ) {
                    return Ok((
                        Stmt {
                            span: lo,
                            kind: StmtKind::Return(None),
                        },
                        false,
                    ));
                }
                let (value, compound) = self.rhs()?;
                return Ok((
                    Stmt {
                        span: lo.to(value.span),
                        kind: StmtKind::Return(Some(value)),
                    },
                    compound,
                ));
            }
            Tok::If | Tok::While | Tok::For | Tok::Match => {
                return Err(Diag::new(lo, "this statement must start its own line"));
            }
            _ => {}
        }
        let target = self.expr()?;
        if matches!(target.kind, ExprKind::Name(_)) && self.peek() == &Tok::Colon {
            // `xs:[int]=[]`: a variable with a written type
            self.bump();
            let ty = self.type_expr()?;
            self.expect(&Tok::Assign, "`=` after the variable's type")?;
            let (value, compound) = self.rhs()?;
            let span = lo.to(value.span);
            let value = self.mk(value.span, ExprKind::Annotate(Box::new(value), ty));
            return Ok((
                Stmt {
                    span,
                    kind: StmtKind::Assign {
                        target,
                        op: None,
                        value,
                    },
                },
                compound,
            ));
        }
        if self.peek() == &Tok::Comma {
            // `a,b=...`
            let mut targets = vec![self.name_of(&target)?];
            while self.eat(&Tok::Comma) {
                let e = self.expr()?;
                targets.push(self.name_of(&e)?);
            }
            self.expect(&Tok::Assign, "`=` after the assignment targets")?;
            let (value, compound) = self.rhs()?;
            let span = lo.to(value.span);
            return Ok((
                Stmt {
                    span,
                    kind: StmtKind::Destructure { targets, value },
                },
                compound,
            ));
        }
        if let Some(op) = assign_op(self.peek()) {
            let op_span = self.bump().span;
            check_place(&target)?;
            if self.peek() == &Tok::Newline {
                return Err(Diag::new(op_span, "missing value after `=`"));
            }
            let (value, compound) = self.rhs()?;
            let span = lo.to(value.span);
            return Ok((
                Stmt {
                    span,
                    kind: StmtKind::Assign { target, op, value },
                },
                compound,
            ));
        }
        Ok((
            Stmt {
                span: target.span,
                kind: StmtKind::Expr(target),
            },
            false,
        ))
    }

    fn name_of(&self, e: &Expr) -> Result<(String, Span)> {
        match &e.kind {
            ExprKind::Name(n) => Ok((n.clone(), e.span)),
            _ => Err(Diag::new(
                e.span,
                "only plain names can be assigned together (`a,b=...`)",
            )),
        }
    }

    /// Right-hand side of `=` or `return`: an expression, a bare tuple, or a block-valued if/match.
    fn rhs(&mut self) -> Result<(Expr, bool)> {
        if matches!(self.peek(), Tok::If | Tok::Match) {
            return Ok((self.compound_expr()?, true));
        }
        Ok((self.expr_or_tuple()?, false))
    }

    fn expr_or_tuple(&mut self) -> Result<Expr> {
        let first = self.expr()?;
        if self.peek() != &Tok::Comma {
            return Ok(first);
        }
        let mut items = vec![first];
        while self.eat(&Tok::Comma) {
            items.push(self.expr()?);
        }
        let span = items[0].span.to(items.last().unwrap().span);
        Ok(self.mk(span, ExprKind::Tuple(items)))
    }

    /// `if ...: ... elif ...: ... else: ...` or `match e:` with arms (both consume their lines).
    fn compound_expr(&mut self) -> Result<Expr> {
        let lo = self.span();
        if self.eat(&Tok::Match) {
            let scrut = self.expr()?;
            self.expect(&Tok::Colon, "`:` after the match subject")?;
            self.expect(
                &Tok::Newline,
                "end of line (match arms go on the following indented lines)",
            )?;
            if self.peek() != &Tok::Indent {
                return Err(self.unexpected("indented match arms"));
            }
            self.bump();
            let mut arms = Vec::new();
            while !matches!(self.peek(), Tok::Dedent | Tok::Eof) {
                let pat = self.pattern()?;
                self.expect(&Tok::Colon, "`:` after the pattern")?;
                let body = self.suite()?;
                arms.push(MatchArm {
                    span: pat.span(),
                    pat,
                    body,
                });
            }
            self.eat(&Tok::Dedent);
            let span = lo.to(scrut.span);
            return Ok(self.mk(
                span,
                ExprKind::Match {
                    scrut: Box::new(scrut),
                    arms,
                },
            ));
        }
        self.expect(&Tok::If, "`if`")?;
        let mut arms = Vec::new();
        let cond = self.expr()?;
        self.expect(&Tok::Colon, "`:` after the condition")?;
        arms.push((cond, self.suite()?));
        let mut els = None;
        loop {
            if self.eat(&Tok::Elif) {
                let cond = self.expr()?;
                self.expect(&Tok::Colon, "`:` after the condition")?;
                arms.push((cond, self.suite()?));
            } else if self.eat(&Tok::Else) {
                self.expect(&Tok::Colon, "`:` after `else`")?;
                els = Some(self.suite()?);
                break;
            } else {
                break;
            }
        }
        let span = lo.to(arms[0].0.span);
        Ok(self.mk(span, ExprKind::If { arms, els }))
    }

    fn pattern(&mut self) -> Result<Pattern> {
        let first = self.pattern_atom()?;
        if self.peek() != &Tok::Pipe {
            return Ok(first);
        }
        let mut alts = vec![first];
        while self.eat(&Tok::Pipe) {
            alts.push(self.pattern_atom()?);
        }
        let span = alts[0].span().to(alts.last().unwrap().span());
        Ok(Pattern::Or(alts, span))
    }

    fn pattern_atom(&mut self) -> Result<Pattern> {
        let span = self.span();
        match self.peek().clone() {
            Tok::Int(n) => {
                self.bump();
                Ok(Pattern::Int(n, span))
            }
            Tok::Minus => {
                self.bump();
                match self.peek().clone() {
                    Tok::Int(n) => {
                        let s = span.to(self.bump().span);
                        Ok(Pattern::Int(-n, s))
                    }
                    _ => Err(self.unexpected("a number after `-`")),
                }
            }
            Tok::True | Tok::False => {
                let b = self.peek() == &Tok::True;
                self.bump();
                Ok(Pattern::Bool(b, span))
            }
            Tok::Str(parts) => {
                self.bump();
                match parts.as_slice() {
                    [StrPart::Lit(s)] => Ok(Pattern::Str(s.clone(), span)),
                    _ => Err(Diag::new(span, "patterns cannot contain interpolation")),
                }
            }
            Tok::Ident(name) => {
                self.bump();
                if name == "_" {
                    return Ok(Pattern::Wild(span));
                }
                if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                    let mut subs = Vec::new();
                    if self.eat(&Tok::LParen) {
                        while self.peek() != &Tok::RParen {
                            subs.push(self.pattern()?);
                            if !self.eat(&Tok::Comma) {
                                break;
                            }
                        }
                        self.expect(&Tok::RParen, "`)`")?;
                    }
                    return Ok(Pattern::Variant(name, subs, span.to(self.prev_span())));
                }
                Ok(Pattern::Bind(name, span))
            }
            Tok::LParen => {
                self.bump();
                let mut items = Vec::new();
                while self.peek() != &Tok::RParen {
                    items.push(self.pattern()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RParen, "`)`")?;
                Ok(Pattern::Tuple(items, span.to(self.prev_span())))
            }
            Tok::LBrack => {
                self.bump();
                let mut items = Vec::new();
                while self.peek() != &Tok::RBrack {
                    items.push(self.pattern()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RBrack, "`]`")?;
                Ok(Pattern::List(items, span.to(self.prev_span())))
            }
            _ => Err(self.unexpected("a pattern")),
        }
    }

    // ------------------------------------------------------------------ expressions

    pub fn expr(&mut self) -> Result<Expr> {
        let cond = self.binary(1)?;
        if self.eat(&Tok::Question) {
            let a = self.expr()?;
            self.expect(&Tok::Colon, "`:` in `c?a:b`")?;
            let b = self.expr()?;
            let span = cond.span.to(b.span);
            return Ok(self.mk(
                span,
                ExprKind::Cond(Box::new(cond), Box::new(a), Box::new(b)),
            ));
        }
        Ok(cond)
    }

    fn binary(&mut self, min_bp: u8) -> Result<Expr> {
        let mut lhs = self.unary()?;
        while let Some((op, bp)) = binary_op(self.peek()) {
            if bp < min_bp {
                break;
            }
            self.bump();
            // comparisons do not chain; everything else is left-associative
            let rhs = self.binary(bp + 1)?;
            if bp == 3 && binary_op(self.peek()).is_some_and(|(_, b)| b == 3) {
                return Err(Diag::new(self.span(), "comparisons cannot be chained")
                    .help("write `a<b && b<c`"));
            }
            let span = lhs.span.to(rhs.span);
            lhs = self.mk(span, ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)));
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Result<Expr> {
        let lo = self.span();
        let op = match self.peek() {
            Tok::Minus => UnOp::Neg,
            Tok::Bang => UnOp::Not,
            _ => return self.power(),
        };
        self.bump();
        let operand = self.unary()?;
        let span = lo.to(operand.span);
        // fold negative numeric literals
        Ok(match (op, &operand.kind) {
            (UnOp::Neg, ExprKind::Int(n)) => self.mk(span, ExprKind::Int(n.wrapping_neg())),
            (UnOp::Neg, ExprKind::Float(f)) => self.mk(span, ExprKind::Float(-f)),
            _ => self.mk(span, ExprKind::Unary(op, Box::new(operand))),
        })
    }

    fn power(&mut self) -> Result<Expr> {
        let base = self.postfix()?;
        if self.eat(&Tok::StarStar) {
            let exp = self.unary()?;
            let span = base.span.to(exp.span);
            return Ok(self.mk(
                span,
                ExprKind::Binary(BinOp::Pow, Box::new(base), Box::new(exp)),
            ));
        }
        Ok(base)
    }

    fn args(&mut self) -> Result<Vec<Expr>> {
        self.expect(&Tok::LParen, "`(`")?;
        let mut args = Vec::new();
        while self.peek() != &Tok::RParen {
            args.push(self.expr()?);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RParen, "`)` or `,`")?;
        Ok(args)
    }

    fn postfix(&mut self) -> Result<Expr> {
        let mut e = self.primary()?;
        loop {
            match self.peek() {
                Tok::LParen => {
                    let mut args = self.args()?;
                    if self.peek() == &Tok::LBrace {
                        args.push(self.primary()?);
                    }
                    let span = e.span.to(self.prev_span());
                    let kind = match &e.kind {
                        ExprKind::Name(name) => ExprKind::Call {
                            name: name.clone(),
                            name_span: e.span,
                            args,
                        },
                        _ => ExprKind::Apply {
                            callee: Box::new(e),
                            args,
                        },
                    };
                    e = self.mk(span, kind);
                }
                Tok::LBrack => {
                    self.bump();
                    let lo_idx = if self.peek() == &Tok::Colon {
                        None
                    } else {
                        Some(Box::new(self.expr()?))
                    };
                    if self.eat(&Tok::Colon) {
                        let hi = if self.peek() == &Tok::RBrack {
                            None
                        } else {
                            Some(Box::new(self.expr()?))
                        };
                        if self.peek() == &Tok::Colon {
                            return Err(Diag::new(self.span(), "slices have no step")
                                .help("reverse with `.rev`; take every k-th item with `range(lo,hi,k).map{xs[_]}`"));
                        }
                        self.expect(&Tok::RBrack, "`]`")?;
                        let span = e.span.to(self.prev_span());
                        e = self.mk(span, ExprKind::Slice(Box::new(e), lo_idx, hi));
                    } else {
                        self.expect(&Tok::RBrack, "`]`")?;
                        let span = e.span.to(self.prev_span());
                        let idx = lo_idx.ok_or_else(|| Diag::new(span, "empty index"))?;
                        e = self.mk(span, ExprKind::Index(Box::new(e), idx));
                    }
                }
                Tok::Dot => {
                    self.bump();
                    let (name, name_span) = match self.peek().clone() {
                        Tok::Ident(n) => (n, self.bump().span),
                        Tok::Int(_) => {
                            return Err(Diag::new(
                                self.span(),
                                "tuple elements are read with an index",
                            )
                            .help("write `t[0]` instead of `t.0`"))
                        }
                        _ => return Err(self.unexpected("a field or method name after `.`")),
                    };
                    let mut args = if self.peek() == &Tok::LParen {
                        Some(self.args()?)
                    } else {
                        None
                    };
                    if self.peek() == &Tok::LBrace {
                        let lambda = self.primary()?;
                        args.get_or_insert_with(Vec::new).push(lambda);
                    }
                    let span = e.span.to(self.prev_span());
                    e = self.mk(
                        span,
                        ExprKind::Method {
                            recv: Box::new(e),
                            name,
                            name_span,
                            args,
                        },
                    );
                }
                _ => return Ok(e),
            }
        }
    }

    fn primary(&mut self) -> Result<Expr> {
        let span = self.span();
        match self.peek().clone() {
            Tok::Int(n) => {
                self.bump();
                Ok(self.mk(span, ExprKind::Int(n)))
            }
            Tok::Float(f) => {
                self.bump();
                Ok(self.mk(span, ExprKind::Float(f)))
            }
            Tok::True | Tok::False => {
                let b = self.peek() == &Tok::True;
                self.bump();
                Ok(self.mk(span, ExprKind::Bool(b)))
            }
            Tok::Str(parts) => {
                self.bump();
                let mut pieces = Vec::new();
                for part in parts {
                    match part {
                        StrPart::Lit(s) => pieces.push(StrPiece::Lit(s)),
                        StrPart::Expr { lo, hi, spec } => {
                            let toks = lex_fragment(&self.src[lo..hi], lo)?;
                            let mut sub = Parser {
                                src: self.src,
                                toks,
                                pos: 0,
                                next_id: self.next_id,
                            };
                            let e = sub.expr()?;
                            if sub.peek() != &Tok::Eof {
                                return Err(sub.unexpected("`}` to end the interpolation"));
                            }
                            pieces.push(StrPiece::Expr(e, spec));
                        }
                    }
                }
                Ok(self.mk(span, ExprKind::Str(pieces)))
            }
            Tok::Ident(name) => {
                self.bump();
                if name == "_" {
                    return Ok(self.mk(span, ExprKind::Placeholder));
                }
                Ok(self.mk(span, ExprKind::Name(name)))
            }
            Tok::LParen => {
                self.bump();
                if self.peek() == &Tok::RParen {
                    return Err(Diag::new(span, "empty parentheses are not a value"));
                }
                let first = self.expr()?;
                if self.eat(&Tok::RParen) {
                    return Ok(first);
                }
                let mut items = vec![first];
                while self.eat(&Tok::Comma) {
                    if self.peek() == &Tok::RParen {
                        break;
                    }
                    items.push(self.expr()?);
                }
                self.expect(&Tok::RParen, "`)` or `,`")?;
                let span = span.to(self.prev_span());
                Ok(self.mk(span, ExprKind::Tuple(items)))
            }
            Tok::LBrack => {
                self.bump();
                let mut items = Vec::new();
                while self.peek() != &Tok::RBrack {
                    items.push(self.expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RBrack, "`]` or `,`")?;
                let span = span.to(self.prev_span());
                Ok(self.mk(span, ExprKind::List(items)))
            }
            Tok::LBrace => self.brace(),
            Tok::If | Tok::Match => Err(Diag::new(
                span,
                "a block `if`/`match` cannot appear inside an expression",
            )
            .help("use `c?a:b`, or assign the block to a variable on its own line")),
            _ => Err(self.unexpected("an expression")),
        }
    }

    /// `{}` empty map, `{k:v,...}` map, `{a,b->body}` lambda, or `{body}` lambda.
    fn brace(&mut self) -> Result<Expr> {
        let lo = self.bump().span;
        if self.eat(&Tok::RBrace) {
            return Ok(self.mk(lo.to(self.prev_span()), ExprKind::Map(Vec::new())));
        }
        // explicit parameters: `{a,b->` or `{->`
        let mut k = 0;
        let mut explicit = self.peek() == &Tok::Arrow;
        while !explicit && matches!(self.peek_at(k), Tok::Ident(_)) {
            match self.peek_at(k + 1) {
                Tok::Comma => k += 2,
                Tok::Arrow => explicit = true,
                _ => break,
            }
        }
        if explicit {
            let mut params = Vec::new();
            while self.peek() != &Tok::Arrow {
                params.push(self.ident("parameter name")?);
                self.eat(&Tok::Comma);
            }
            self.bump();
            let body = self.expr()?;
            self.expect(&Tok::RBrace, "`}` to close the lambda")?;
            let span = lo.to(self.prev_span());
            return Ok(self.mk(
                span,
                ExprKind::Lambda {
                    params: Some(params),
                    body: Box::new(body),
                },
            ));
        }
        let first = self.expr()?;
        if self.eat(&Tok::Colon) {
            let mut entries = vec![(first, self.expr()?)];
            while self.eat(&Tok::Comma) {
                if self.peek() == &Tok::RBrace {
                    break;
                }
                let key = self.expr()?;
                self.expect(&Tok::Colon, "`:` between key and value")?;
                entries.push((key, self.expr()?));
            }
            self.expect(&Tok::RBrace, "`}` or `,`")?;
            let span = lo.to(self.prev_span());
            return Ok(self.mk(span, ExprKind::Map(entries)));
        }
        self.expect(&Tok::RBrace, "`}` to close the lambda")?;
        let span = lo.to(self.prev_span());
        Ok(self.mk(
            span,
            ExprKind::Lambda {
                params: None,
                body: Box::new(first),
            },
        ))
    }
}

/// Assignment targets: names, fields and indexes (`x`, `p.x`, `xs[i]`, `m[k].f` ...).
fn check_place(e: &Expr) -> Result<()> {
    match &e.kind {
        ExprKind::Name(_) => Ok(()),
        ExprKind::Index(base, _) => check_place(base),
        ExprKind::Method {
            recv, args: None, ..
        } => check_place(recv),
        _ => Err(Diag::new(e.span, "cannot assign to this expression")
            .help("assign to a variable, a field (`p.x=`) or an element (`xs[i]=`)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn main_expr(src: &str) -> ExprKind {
        let prog = parse(src).unwrap();
        match &prog.main.stmts[0].kind {
            StmtKind::Expr(e) => e.kind.clone(),
            StmtKind::Assign { value, .. } => value.kind.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn precedence() {
        let ExprKind::Binary(BinOp::Add, _, rhs) = main_expr("1+2*3") else {
            panic!()
        };
        assert!(matches!(rhs.kind, ExprKind::Binary(BinOp::Mul, ..)));
        let ExprKind::Unary(UnOp::Neg, inner) = main_expr("-x**2") else {
            panic!()
        };
        assert!(matches!(inner.kind, ExprKind::Binary(BinOp::Pow, ..)));
        assert!(matches!(
            main_expr("a&&b||c"),
            ExprKind::Binary(BinOp::Or, ..)
        ));
        assert!(matches!(main_expr("c?1:2"), ExprKind::Cond(..)));
    }

    #[test]
    fn methods_and_trailing_lambdas() {
        let ExprKind::Method {
            name, args, recv, ..
        } = main_expr("xs.map{_*2}.sum")
        else {
            panic!()
        };
        assert_eq!(name, "sum");
        assert!(args.is_none());
        let ExprKind::Method {
            name,
            args: Some(args),
            ..
        } = recv.kind
        else {
            panic!()
        };
        assert_eq!(name, "map");
        assert!(matches!(
            args[0].kind,
            ExprKind::Lambda { params: None, .. }
        ));
        let ExprKind::Method {
            args: Some(args), ..
        } = main_expr("xs.fold(0){a,x->a+x}")
        else {
            panic!()
        };
        assert_eq!(args.len(), 2);
        assert!(matches!(&args[1].kind, ExprKind::Lambda { params: Some(p), .. } if p.len() == 2));
    }

    #[test]
    fn maps_and_lambdas() {
        assert!(matches!(main_expr("{}"), ExprKind::Map(v) if v.is_empty()));
        assert!(matches!(main_expr(r#"{"a":1,"b":2}"#), ExprKind::Map(v) if v.len() == 2));
        assert!(matches!(main_expr("{c?1:2}"), ExprKind::Lambda { .. }));
    }

    #[test]
    fn functions_types_and_blocks() {
        let prog = parse("type P(x,y:float)\ntype S=A(n)|B\nf(a,b)=a+b\ng(n):int=\n if n>0:\n  1\n else:0\nprint(f(1,2))\n").unwrap();
        assert_eq!(prog.types.len(), 2);
        assert_eq!(prog.fns.len(), 2);
        assert_eq!(prog.fns[1].body.stmts.len(), 1);
        assert_eq!(prog.main.stmts.len(), 1);
    }

    #[test]
    fn one_line_suites_and_destructuring() {
        let prog = parse("while b:a,b=b,a%b\nif x:y=1;z=2\n").unwrap();
        let StmtKind::While { body, .. } = &prog.main.stmts[0].kind else {
            panic!()
        };
        assert!(matches!(body.stmts[0].kind, StmtKind::Destructure { .. }));
        let StmtKind::Expr(Expr {
            kind: ExprKind::If { arms, .. },
            ..
        }) = &prog.main.stmts[1].kind
        else {
            panic!()
        };
        assert_eq!(arms[0].1.stmts.len(), 2);
    }

    #[test]
    fn match_arms() {
        let src = "r=match s:\n Circle(r):r*r\n Rect(w,_)|Sq(w):\n  w\n _:0\n";
        let prog = parse(src).unwrap();
        let StmtKind::Assign { value, .. } = &prog.main.stmts[0].kind else {
            panic!()
        };
        let ExprKind::Match { arms, .. } = &value.kind else {
            panic!()
        };
        assert_eq!(arms.len(), 3);
        assert!(matches!(arms[1].pat, Pattern::Or(..)));
    }

    #[test]
    fn errors_are_reported() {
        assert!(parse("x=(1+\n").is_err());
        assert!(parse("1<2<3\n").is_err());
        assert!(parse("f(x)+1=2\n").is_err());
    }
}
