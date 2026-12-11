//! Loop versioning for the portable C backend: a proven numeric list loop runs without
//! per-element checks when one test at entry shows the list is long enough and unshared.
//!
//! Prove a deliberately small language rather than trying to blacklist effects. All accesses
//! to the single list must use bounded induction variables. Numeric scalar operations can trap,
//! but cannot rebind the list, change its length, retain it, or change an induction variable.
//! A single runtime unique + length test then guards direct indexing for the whole loop.

use crate::ast::BinOp;
use crate::tir::*;
use crate::types::{Ty, TyKind, TypeTable};

pub(super) struct Proof {
    pub local: LocalId,
    pub length: i64,
}

pub(super) fn prove(f: &TFn, t: &TypeTable, h: &TFor, b: &TBlock) -> Option<Proof> {
    // External references may alias otherwise distinct arguments. Do not reason about them.
    if f.inout.iter().any(|v| *v) {
        return None;
    }
    let mut p = Scan {
        t,
        locals: &f.locals,
        ranges: vec![],
        target: None,
        length: 0,
        indexes: 0,
        writes: 0,
        budget: 256,
    };
    let TFor::Range {
        var,
        start,
        end,
        step,
    } = h
    else {
        return None;
    };
    // Outer bound expressions have already run before dispatch. If no proof for this counter,
    // it can still serve as a repetition count; nested static ranges may bound every access.
    if let Some(hi) = p.range(start, end, step.as_ref()) {
        p.ranges.push((*var, hi));
    }
    p.block(b)?;
    (p.indexes >= 3 && p.writes > 0).then_some(Proof {
        local: p.target?,
        length: p.length,
    })
}

struct Scan<'a> {
    t: &'a TypeTable,
    locals: &'a [(String, Ty)],
    ranges: Vec<(LocalId, i64)>,
    target: Option<LocalId>,
    length: i64,
    indexes: usize,
    writes: usize,
    budget: u16,
}

impl Scan<'_> {
    fn tick(&mut self) -> Option<()> {
        self.budget = self.budget.checked_sub(1)?;
        Some(())
    }
    fn scalar(&self, ty: Ty) -> bool {
        matches!(
            self.t.kind(self.t.shallow(ty)),
            TyKind::Int | TyKind::Float | TyKind::Bool | TyKind::Num(_)
        )
    }
    // A nonnegative lower bound plus a positive unit step and a positive constant exclusive end.
    // Addition remains checked in the emitted loop header, even if it would overflow.
    fn nonnegative(&self, x: &TExpr) -> bool {
        match &x.kind {
            TExprKind::Int(k) => *k >= 0,
            TExprKind::Local(id) => self.ranges.iter().any(|(i, _)| i == id),
            TExprKind::Binary(BinOp::Add, a, b) => {
                matches!(a.kind,TExprKind::Local(i) if self.ranges.iter().any(|(v,_)|*v==i))
                    && matches!(b.kind,TExprKind::Int(k) if k>=0)
            }
            _ => false,
        }
    }
    fn range(&self, start: &TExpr, end: &TExpr, step: Option<&TExpr>) -> Option<i64> {
        let TExprKind::Int(h) = end.kind else {
            return None;
        };
        if h <= 0
            || !self.nonnegative(start)
            || !step.is_none_or(|s| matches!(s.kind, TExprKind::Int(1)))
        {
            return None;
        }
        i64::try_from(h).ok()
    }
    fn indexed(&mut self, id: LocalId, idx: &TExpr, write: bool) -> Option<()> {
        let TExprKind::Local(iv) = idx.kind else {
            return None;
        };
        let (_, hi) = *self.ranges.iter().find(|(i, _)| *i == iv)?;
        let TyKind::List(el) = self.t.kind(self.t.shallow(self.locals[id as usize].1)) else {
            return None;
        };
        if self.t.is_managed(*el) || *self.target.get_or_insert(id) != id {
            return None;
        }
        self.length = self.length.max(hi);
        self.indexes += 1;
        self.writes += usize::from(write);
        Some(())
    }
    fn expr(&mut self, e: &TExpr) -> Option<()> {
        self.tick()?;
        match &e.kind {
            TExprKind::Int(_) | TExprKind::Float(_) | TExprKind::Bool(_) => Some(()),
            TExprKind::Local(_) if self.scalar(e.ty) => Some(()),
            TExprKind::Field(b, _) | TExprKind::Unary(_, b) | TExprKind::ToFloat(b) => self.expr(b),
            TExprKind::Binary(_, a, b) if self.scalar(a.ty) && self.scalar(b.ty) => {
                self.expr(a)?;
                self.expr(b)
            }
            TExprKind::Builtin(Builtin::Sqrt, args) if args.len() == 1 => self.expr(&args[0]),
            TExprKind::Index(b, i) => {
                let TExprKind::Local(id) = b.kind else {
                    return None;
                };
                self.indexed(id, i, false)
            }
            _ => None,
        }
    }
    fn place(&mut self, p: &TPlace) -> Option<()> {
        self.tick()?;
        match &p.kind {
            TPlaceKind::Local(id)
                if self.scalar(p.ty) && !self.ranges.iter().any(|(v, _)| v == id) =>
            {
                Some(())
            }
            TPlaceKind::Field(b, _) => self.place(b),
            TPlaceKind::Index(b, i) => {
                let TPlaceKind::Local(id) = b.kind else {
                    return None;
                };
                self.indexed(id, i, true)
            }
            _ => None,
        }
    }
    fn block(&mut self, b: &TBlock) -> Option<()> {
        if b.value.is_some() {
            return None;
        }
        for s in &b.stmts {
            self.tick()?;
            match s {
                TStmt::Assign(p, v) | TStmt::Compound(p, _, v) if self.scalar(p.ty) => {
                    self.place(p)?;
                    self.expr(v)?;
                }
                TStmt::For(
                    TFor::Range {
                        var,
                        start,
                        end,
                        step,
                    },
                    body,
                ) => {
                    let hi = self.range(start, end, step.as_ref())?;
                    if self.ranges.iter().any(|(v, _)| v == var) {
                        return None;
                    }
                    self.ranges.push((*var, hi));
                    self.block(body)?;
                    self.ranges.pop();
                }
                _ => return None,
            }
        }
        Some(())
    }
}
