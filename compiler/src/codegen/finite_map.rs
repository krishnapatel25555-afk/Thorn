//! A private pure ASCII character map can be evaluated once on its complete byte domain.
//!
//! The ordinary closure remains responsible for Unicode, unknown input, or any rejected domain.
//! Speculation never calls it: this small typed interpreter emits nontrapping checked arithmetic
//! and refuses anything with an effect, pointer, or representation it does not understand.

use crate::ast::{BinOp, UnOp};
use crate::tir::{Builtin, ForVars, GlobalId, LocalId, TBlock, TExpr, TExprKind, TFn, TFor, TStmt};
use crate::types::{Ty, TypeTable};
use std::collections::BTreeSet;
use std::fmt::Write;

pub(super) struct Plan<'a> {
    pub(super) row: LocalId,
    pub(super) print_args: &'a [TExpr],
    pub(super) globals: BTreeSet<GlobalId>,
    value: Expr,
}

enum Expr {
    Arg(usize),
    Int(i64),
    Global(GlobalId),
    // Only a proven one-byte string reaches the emitter, including through a named function.
    Chr(Box<Expr>),
    Pred(&'static str, Box<Expr>),
    Neg(Box<Expr>),
    Abs(Box<Expr>),
    Not(Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Select(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(Vec<Expr>, Box<Expr>),
}

pub(super) fn prove<'a>(
    t: &TypeTable,
    fns: &[TFn],
    head: &TFor,
    block: &'a TBlock,
) -> Option<Plan<'a>> {
    let TFor::List {
        vars: ForVars::One(row),
        ..
    } = head
    else {
        return None;
    };
    let [TStmt::Expr(TExpr {
        kind: TExprKind::Builtin(Builtin::Print, print_args),
        ..
    })] = block.stmts.as_slice()
    else {
        return None;
    };
    if block.value.is_some() {
        return None;
    }
    let [TExpr {
        kind: TExprKind::Builtin(Builtin::Join, j),
        ..
    }] = print_args.as_slice()
    else {
        return None;
    };
    let m = match j.as_slice() {
        [m] => m,
        [m, TExpr {
            kind: TExprKind::Str(sep),
            ..
        }] if sep.is_empty() => m,
        _ => return None,
    };
    let TExprKind::Builtin(Builtin::MapF(fid), map) = &m.kind else {
        return None;
    };
    let [TExpr {
        kind: TExprKind::Builtin(Builtin::Chars, chars),
        ..
    }, clo] = map.as_slice()
    else {
        return None;
    };
    let [TExpr {
        kind: TExprKind::Local(src),
        ..
    }] = chars.as_slice()
    else {
        return None;
    };
    if src != row || !matches!(&clo.kind, TExprKind::MakeClosure(c) if c.is_empty()) {
        return None;
    }
    let root = &fns[*fid as usize];
    if root.env.is_none()
        || root.params.len() != 1
        || t.shallow(root.locals[root.params[0] as usize].1) != Ty::STR
        || t.shallow(root.ret) != Ty::STR
        || root.inout.iter().any(|&r| r)
        || !root.body.stmts.is_empty()
    {
        return None;
    }
    let mut proof = Prover {
        t,
        fns,
        remaining: 72,
        stack: vec![*fid],
        globals: BTreeSet::new(),
    };
    let value = proof.expr(root.body.value.as_deref()?, &root.params)?;
    // Only the recognized print runs in this loop, and even the ordinary callback has no writes
    // or aliases in its transitively admitted function bodies. A read on the first eligible row
    // therefore observes the same scalar that every subsequent callback in this loop would read.
    Some(Plan {
        row: *row,
        print_args,
        globals: proof.globals,
        value,
    })
}

struct Prover<'a> {
    t: &'a TypeTable,
    fns: &'a [TFn],
    remaining: usize,
    stack: Vec<u32>,
    globals: BTreeSet<GlobalId>,
}

impl Prover<'_> {
    fn expr(&mut self, e: &TExpr, params: &[LocalId]) -> Option<Expr> {
        self.remaining = self.remaining.checked_sub(1)?;
        let t = self.t;
        let ty = t.shallow(e.ty);
        if !matches!(ty, Ty::INT | Ty::BOOL | Ty::STR) {
            return None;
        }
        let mut child = |x: &TExpr| self.expr(x, params).map(Box::new);
        Some(match &e.kind {
            TExprKind::Local(l) => Expr::Arg(params.iter().position(|p| p == l)?),
            TExprKind::Global(g) if matches!(ty, Ty::INT | Ty::BOOL) => {
                self.globals.insert(*g);
                Expr::Global(*g)
            }
            TExprKind::Int(f) => Expr::Int(i64::try_from(*f).ok()?),
            TExprKind::Bool(v) => Expr::Int(i64::from(*v)),
            TExprKind::Str(s) if s.len() == 1 && s.is_ascii() => {
                Expr::Int(i64::from(s.as_bytes()[0]))
            }
            TExprKind::Unary(UnOp::Neg, x) if ty == Ty::INT => Expr::Neg(child(x)?),
            TExprKind::Unary(UnOp::Not, x) if t.shallow(x.ty) == Ty::BOOL => Expr::Not(child(x)?),
            TExprKind::Binary(
                op @ (BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Mod | BinOp::FloorDiv),
                a,
                b,
            ) if ty == Ty::INT => Expr::Bin(*op, child(a)?, child(b)?),
            TExprKind::Binary(
                op @ (BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge),
                a,
                b,
            ) if t.shallow(a.ty) == Ty::INT && t.shallow(b.ty) == Ty::INT => {
                Expr::Bin(*op, child(a)?, child(b)?)
            }
            TExprKind::Cond(c, yes, no) if t.shallow(c.ty) == Ty::BOOL => {
                Expr::Select(child(c)?, child(yes)?, child(no)?)
            }
            TExprKind::Builtin(b, a) => {
                let [x] = a.as_slice() else { return None };
                match b {
                    Builtin::Ord => return self.expr(x, params),
                    Builtin::Chr => Expr::Chr(child(x)?),
                    Builtin::IsLower => Expr::Pred("rt_is_lower", child(x)?),
                    Builtin::IsUpper => Expr::Pred("rt_is_upper", child(x)?),
                    Builtin::IsDigit => Expr::Pred("rt_is_digit", child(x)?),
                    Builtin::Abs if ty == Ty::INT => Expr::Abs(child(x)?),
                    _ => return None,
                }
            }
            TExprKind::Call(fid, args) => {
                let f = &self.fns[*fid as usize];
                if self.stack.contains(fid)
                    || self.stack.len() >= 5
                    || f.env.is_some()
                    || !f.body.stmts.is_empty()
                    || f.inout.iter().any(|&r| r)
                    || f.params.len() != args.len()
                {
                    return None;
                }
                let args = args
                    .iter()
                    .map(|x| self.expr(x, params))
                    .collect::<Option<Vec<_>>>()?;
                self.stack.push(*fid);
                let body = self.expr(f.body.value.as_deref()?, &f.params);
                self.stack.pop();
                Expr::Call(args, Box::new(body?))
            }
            _ => return None,
        })
    }
}

struct Emit {
    next: usize,
    out: String,
    indent: usize,
}

impl Emit {
    fn line(&mut self, line: &str) {
        writeln!(self.out, "{:width$}{line}", "", width = self.indent * 4).unwrap();
    }

    fn tmp(&mut self, expr: Option<&str>) -> String {
        let name = format!("v{}", self.next);
        self.next += 1;
        self.line(&format!(
            "int64_t {name}{};",
            expr.map_or_else(String::new, |e| format!(" = {e}"))
        ));
        name
    }

    fn expr(&mut self, expr: &Expr, args: &[String]) -> String {
        match expr {
            Expr::Arg(i) => args[*i].clone(),
            Expr::Int(v) if *v == i64::MIN => "INT64_MIN".into(),
            Expr::Int(v) if *v < 0 => format!("(-INT64_C({}))", -v),
            Expr::Int(v) => format!("INT64_C({v})"),
            Expr::Global(g) => format!("arg{g}"),
            Expr::Chr(x) => {
                let x = self.expr(x, args);
                self.line(&format!("if ((uint64_t)({x}) >= 128) return false;"));
                x
            }
            Expr::Pred(name, x) => {
                let x = self.expr(x, args);
                self.tmp(Some(&format!("{name}((unsigned char)({x}))")))
            }
            Expr::Neg(x) | Expr::Abs(x) => {
                let x = self.expr(x, args);
                let v = self.tmp(None);
                if matches!(expr, Expr::Abs(_)) {
                    self.line(&format!("if (({x}) >= 0) {v} = {x};"));
                    self.line(&format!("else if (__builtin_sub_overflow(INT64_C(0), (int64_t)({x}), &{v})) return false;"));
                } else {
                    self.line(&format!("if (__builtin_sub_overflow(INT64_C(0), (int64_t)({x}), &{v})) return false;"));
                }
                v
            }
            Expr::Not(x) => {
                let x = self.expr(x, args);
                self.tmp(Some(&format!("!({x})")))
            }
            Expr::Bin(op, a, b) => {
                let a = self.expr(a, args);
                let b = self.expr(b, args);
                match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul => {
                        let op = match op {
                            BinOp::Add => "add",
                            BinOp::Sub => "sub",
                            _ => "mul",
                        };
                        let res = self.tmp(None);
                        self.line(&format!("if (__builtin_{op}_overflow((int64_t)({a}), (int64_t)({b}), &{res})) return false;"));
                        res
                    }
                    BinOp::Mod | BinOp::FloorDiv => {
                        // Non-positive divisors select the ordinary checked path. Named temps
                        // also avoid a spurious C divide-by-zero warning in a rejected lane.
                        let a = self.tmp(Some(&a));
                        let b = self.tmp(Some(&b));
                        self.line(&format!("if (({b}) <= 0) return false;"));
                        let rem = self.tmp(Some(&format!("({a}) % ({b})")));
                        if *op == BinOp::Mod {
                            self.tmp(Some(&format!("{rem} < 0 ? {rem} + ({b}) : {rem}")))
                        } else {
                            self.tmp(Some(&format!("({a}) / ({b}) - ({rem} < 0)")))
                        }
                    }
                    _ => self.tmp(Some(&format!("({a}) {} ({b})", op.symbol()))),
                }
            }
            Expr::Select(c, yes, no) => {
                let c = self.expr(c, args);
                let r = self.tmp(None);
                self.line(&format!("if ({c}) {{"));
                self.indent += 1;
                let y = self.expr(yes, args);
                self.line(&format!("{r} = {y};"));
                self.indent -= 1;
                self.line("} else {");
                self.indent += 1;
                let n = self.expr(no, args);
                self.line(&format!("{r} = {n};"));
                self.indent -= 1;
                self.line("}");
                r
            }
            Expr::Call(xs, body) => {
                // Even an unused argument is evaluated before the callee: it can reject this lane.
                let vals = xs.iter().map(|x| self.expr(x, args)).collect::<Vec<_>>();
                self.expr(body, &vals)
            }
        }
    }
}

impl Plan<'_> {
    pub(super) fn emit_builder(&self, name: &str) -> String {
        let global_params = self
            .globals
            .iter()
            .map(|g| format!(", int64_t arg{g}"))
            .collect::<String>();
        let mut p = Emit {
            next: 0,
            out: format!("static bool {name}(unsigned char table[128]{global_params}) {{\n"),
            indent: 1,
        };
        p.line("for (int64_t byte = 0; byte < 128; ++byte) {");
        p.indent += 1;
        let v = p.expr(&self.value, &["byte".into()]);
        p.line(&format!("table[byte] = (unsigned char)({v});"));
        p.indent -= 1;
        p.line("}");
        p.line("return true;");
        p.indent -= 1;
        p.line("}");
        p.out
    }
}

pub(super) const WRITE: &str = r#"
static void finite_ascii_map_write(const char *data, int64_t left, const unsigned char table[128]) {
    const unsigned char *p = (const unsigned char *)data;
    while (left > 0) {
        /* print(map(...).join) writes one proved ASCII byte per element.
           Match its visible prefix: flush only when another byte needs space.
           A subsequent read of redirected stdout can observe even a partial flush. */
        if (rt_out_len == sizeof rt_out) rt_flush();
        size_t at = rt_out_len;
        size_t room = sizeof rt_out - at;
        size_t n = left < (int64_t)room ? (size_t)left : room;
        for (size_t i = 0; i < n; ++i) rt_out[at + i] = (char)table[p[i] & 127];
        rt_out_len = at + n;
        left -= (int64_t)n;
        p += n;
    }
}
"#;

/// A private stdin.lines prefix, followed by a sole walk of the remaining rows.
/// Prefix reads still use the checked list getter, with the exact list length
/// on failure. The input itself must be retained until the last write.
pub(super) struct Lines<'a> {
    pub(super) input: &'a TExpr,
    pub(super) local: LocalId,
    pub(super) skip: i64,
    pub(super) head_stmts: &'a [TStmt],
    pub(super) for_head: &'a TFor,
    pub(super) body: &'a TBlock,
    pub(super) map: Plan<'a>,
}

pub(super) fn lines<'a>(
    t: &TypeTable,
    fns: &[TFn],
    f: &'a TFn,
    ss: &'a [TStmt],
) -> Option<Lines<'a>> {
    use crate::tir::{visit_block, visit_stmt, Node, TPlaceKind};
    let TStmt::Assign(dst, val) = ss.first()? else {
        return None;
    };
    let TPlaceKind::Local(local) = dst.kind else {
        return None;
    };
    let TExprKind::Builtin(Builtin::Lines, args) = &val.kind else {
        return None;
    };
    let [input] = args.as_slice() else {
        return None;
    };
    if !super::is_stdin(input) || !f.body.stmts.iter().any(|s| std::ptr::eq(s, &ss[0])) {
        return None;
    }
    let end = ss.iter().position(|s| matches!(s, TStmt::For(..)))?;
    let TStmt::For(head @ TFor::List { list, .. }, body) = &ss[end] else {
        return None;
    };
    let TExprKind::Slice(base, Some(lo), None) = &list.kind else {
        return None;
    };
    let is_list = |x: &TExpr| matches!(x.kind,TExprKind::Local(l) if l == local);
    let TExprKind::Int(n) = lo.kind else {
        return None;
    };
    if n <= 0 || !is_list(base) {
        return None;
    }
    let skip = i64::try_from(n).ok()?;
    let map = prove(t, fns, head, body)?;
    let head_stmts = &ss[1..end];
    let mut invalid = false;
    let mut prefix_reads = 0;
    for st in head_stmts {
        visit_stmt(st, &mut |node| match node {
            Node::Expr(TExpr {
                kind: TExprKind::Index(base, idx),
                ..
            }) if is_list(base) && matches!(idx.kind, TExprKind::Int(i) if i>=0 && i<n) => {
                prefix_reads += 1
            }
            // Do not allow implicit rebindings or a control-flow exit in the header.
            Node::Stmt(s) if !matches!(s, TStmt::Assign(..) | TStmt::Expr(_)) => invalid = true,
            Node::Expr(e)
                if matches!(
                    e.kind,
                    TExprKind::If(..)
                        | TExprKind::Match(..)
                        | TExprKind::OrElse(..)
                        | TExprKind::Try(_)
                ) =>
            {
                invalid = true
            }
            _ => {}
        });
    }
    if invalid || prefix_reads == 0 {
        return None;
    }
    let mut list_reads = 0;
    let mut row_reads = 0;
    visit_block(&f.body, &mut |node| match node {
        Node::Expr(e) if is_list(e) => list_reads += 1,
        Node::Expr(e) if matches!(e.kind,TExprKind::Local(l) if l==map.row) => row_reads += 1,
        Node::Place(p) if matches!(p.kind,TPlaceKind::Local(l) if l==local || l==map.row) => {
            invalid |= !std::ptr::eq(dst, p)
        }
        _ => {}
    });
    // One base read in the slice and one in the sole print. No use of the final
    // binder, no captured list, no reassignment and no inout path to either.
    if invalid || list_reads != prefix_reads + 1 || row_reads != 1 {
        return None;
    }
    Some(Lines {
        input,
        local,
        skip,
        head_stmts,
        for_head: head,
        body,
        map,
    })
}

pub(super) const WRITE_LINES: &str = r#"
static void finite_ascii_lines(Str s, int64_t pos, const unsigned char table[128]) {
    const char *p = s->data + pos, *end = s->data + s->len;
    while (p < end) {
        const char *nl = memchr(p, '\n', (size_t)(end - p));
        const char *stop = nl ? nl : end;
        int64_t len = stop - p;
        if (len && stop[-1] == '\r') --len;
        finite_ascii_map_write(p, len, table);
        rt_putc('\n');
        if (!nl) break;
        p = nl + 1;
    }
}
"#;
