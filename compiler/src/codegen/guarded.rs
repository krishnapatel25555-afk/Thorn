//! Loop versioning for the portable C backend: a proven numeric loop over lists runs without
//! per-element checks when one test at entry shows every index it can use is within its list
//! and every list it writes is unshared. Otherwise the same loop runs with its checks.
//!
//! Prove a deliberately small language rather than trying to blacklist effects. Inside the loop,
//! statements assign numbers to locals or to list elements, branch, break, continue, or run
//! nested loops with static bounds. Expressions are numeric: they can trap (overflow, division by
//! zero), which happens in the same place in both versions, but they cannot call functions, change
//! the length of a list, retain or release one, or assign a counter. So a list's length, sharing and
//! identity stay as the entry test saw them for the whole loop.
//!
//! Every index has one of a few affine forms: a counter, a counter plus or minus a constant or a
//! local the loop never assigns, or such a constant or local alone. An index is increasing in its
//! counter, so it lies within its list for every value of the counter when it does at the
//! counter's two extremes, which the entry test computes with checked arithmetic. In the
//! unchecked version the index is then computed with the same operations in the same order, and
//! cannot overflow, because its value lies between two values the test computed without overflow.
//! An index that the test finds below zero takes the checked version, which counts it from the end.
//!
//! Written lists must be unshared at entry (`rc == 1`), as a checked write would otherwise copy
//! the list first. A list the loop only reads may be shared. Both versions read and write the same
//! memory in the same order, so two locals that hold the same list behave the same in both.
//!
//! A recurrence (`c[j+1]=f(c[j])`) is carried in a variable: when every write of a numeric list
//! is at `j+k` and the loop steps by one, the element the next step reads at `j+k-step` is the one
//! this step wrote. The variable is loaded before the loop and reloaded from that element at the
//! end of each step (the C compiler forwards the stored value), so it always equals memory. A
//! `continue` would skip the reload, so loops with one are not carried.
//!
//! A string may be read by character where only `==` or `!=` uses the character (`a[i]==b[j]`),
//! as the backend then reads it as a byte (`RtCh`). The test at entry also requires an ASCII
//! string, for which the checked read gives that byte too.

use crate::ast::BinOp;
use crate::tir::*;
use crate::types::{Ty, TyKind, TypeTable};

pub(super) struct Proof {
    pub targets: Vec<Target>,
    pub carried: Vec<Carry>,
}

/// A list element carried from one step to the next: read at `var + read`, written at
/// `var + write`, where `write - read` is the loop's step.
pub(super) struct Carry {
    pub local: LocalId,
    pub var: LocalId,
    pub read: i64,
    pub write: i64,
}

/// A list or string the loop indexes, with each form of index it uses.
pub(super) struct Target {
    pub local: LocalId,
    pub written: bool,
    /// A string read by character, which the test at entry requires to be ASCII.
    pub string: bool,
    pub uses: Vec<Use>,
    /// The forms of index it is written at.
    pub writes: Vec<Use>,
}

/// An index: `base + k`, `base + w` or `base - w`, where `w` is a local the loop never assigns.
/// Only one of `k` and `w` is set when there is a base.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Use {
    pub base: Base,
    pub k: i64,
    /// The local and whether it is subtracted.
    pub inv: Option<(LocalId, bool)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Base {
    /// No counter: a constant or invariant index.
    None,
    /// The versioned loop's counter, whose bounds and step the entry test reads at run time.
    Outer,
    /// A counter with static bounds: at least `lo` and below `hi`.
    Static { lo: i64, hi: i64 },
}

pub(super) fn prove(f: &TFn, t: &TypeTable, h: &TFor, b: &TBlock) -> Option<Proof> {
    // External references may alias otherwise distinct arguments. Do not reason about them.
    if f.inout.iter().any(|v| *v) {
        return None;
    }
    let TFor::Range {
        var,
        start,
        end,
        step,
    } = h
    else {
        return None;
    };
    let mut p = Scan {
        t,
        locals: &f.locals,
        ranges: vec![],
        targets: vec![],
        assigned: vec![],
        indexes: 0,
        writes: 0,
        dynamic: false,
        continues: false,
        budget: 512,
    };
    // Outer bound expressions have already run before dispatch. Static bounds are proven here;
    // others are checked at entry, so the counter is bounded either way.
    let base = match p.range(start, end, step.as_ref()) {
        Some((lo, hi)) => Base::Static { lo, hi },
        None => Base::Outer,
    };
    p.ranges.push((*var, base));
    p.block(b)?;
    // An index must not change while the loop runs.
    let invariant = |u: &Use| u.inv.is_none_or(|(w, _)| !p.assigned.contains(&w));
    if !p.targets.iter().all(|t| t.uses.iter().all(invariant)) {
        return None;
    }
    // A loop with run-time bounds is worth versioning for one write (`s[j]=false` in a sieve);
    // with static bounds, only for several accesses.
    if p.writes == 0 || (p.indexes < 3 && !p.dynamic) {
        return None;
    }
    let unit = match step.as_ref().map(|s| &s.kind) {
        None | Some(TExprKind::Int(1)) => Some(1),
        Some(TExprKind::Int(-1)) => Some(-1),
        _ => None,
    };
    let mut carried = vec![];
    for tg in &p.targets {
        let numeric = matches!(p.t.kind(p.t.shallow(f.locals[tg.local as usize].1)),
            TyKind::List(el) if p.scalar(*el));
        let (Some(step), [w], false, true) = (unit, tg.writes.as_slice(), p.continues, numeric)
        else {
            continue;
        };
        let Some(k) = w.k.checked_sub(step) else {
            continue;
        };
        let read = Use { k, ..*w };
        if w.base == Base::Outer && w.inv.is_none() && tg.uses.contains(&read) {
            carried.push(Carry {
                local: tg.local,
                var: *var,
                read: read.k,
                write: w.k,
            });
        }
    }
    Some(Proof {
        targets: p.targets,
        carried,
    })
}

struct Scan<'a> {
    t: &'a TypeTable,
    locals: &'a [(String, Ty)],
    /// Counters and their bounds.
    ranges: Vec<(LocalId, Base)>,
    targets: Vec<Target>,
    /// Locals the loop assigns, which no index may use as its invariant part.
    assigned: Vec<LocalId>,
    indexes: usize,
    writes: usize,
    dynamic: bool,
    /// The loop has a `continue`, which would skip the reload of a carried element.
    continues: bool,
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
    fn int(&self, ty: Ty) -> bool {
        matches!(self.t.kind(self.t.shallow(ty)), TyKind::Int)
    }
    fn counter(&self, id: LocalId) -> Option<Base> {
        self.ranges.iter().find(|(v, _)| *v == id).map(|(_, b)| *b)
    }
    // A nonnegative lower bound plus a positive unit step and a positive constant exclusive end.
    // Addition remains checked in the emitted loop header, even if it would overflow.
    // A counter counts only with static bounds: the outer loop's counter with bounds known at
    // run time is checked at entry only where it indexes a list.
    fn nonnegative(&self, x: &TExpr) -> bool {
        let bounded = |id: LocalId| matches!(self.counter(id), Some(Base::Static { .. }));
        match &x.kind {
            TExprKind::Int(k) => *k >= 0,
            TExprKind::Local(id) => bounded(*id),
            TExprKind::Binary(BinOp::Add, a, b) => {
                matches!(a.kind, TExprKind::Local(i) if bounded(i))
                    && matches!(b.kind, TExprKind::Int(k) if k >= 0)
            }
            _ => false,
        }
    }
    /// Static bounds: the least value of the counter (zero when the start is only known to be
    /// nonnegative) and its exclusive end.
    fn range(&self, start: &TExpr, end: &TExpr, step: Option<&TExpr>) -> Option<(i64, i64)> {
        let TExprKind::Int(h) = end.kind else {
            return None;
        };
        if h <= 0
            || !self.nonnegative(start)
            || !step.is_none_or(|s| matches!(s.kind, TExprKind::Int(1)))
        {
            return None;
        }
        let lo = match start.kind {
            TExprKind::Int(k) => i64::try_from(k).ok()?,
            _ => 0,
        };
        Some((lo, i64::try_from(h).ok()?))
    }
    /// An integer local that is not a counter: invariant if the loop never assigns it.
    fn invariant(&self, e: &TExpr) -> Option<LocalId> {
        match e.kind {
            TExprKind::Local(id) if self.int(e.ty) && self.counter(id).is_none() => Some(id),
            _ => None,
        }
    }
    fn constant(e: &TExpr) -> Option<i64> {
        match e.kind {
            TExprKind::Int(k) => i64::try_from(k).ok().filter(|k| *k != i64::MIN),
            _ => None,
        }
    }
    /// The affine form of an index, if it has one.
    fn affine(&self, idx: &TExpr) -> Option<Use> {
        let plain = |base| Use {
            base,
            k: 0,
            inv: None,
        };
        let base = |e: &TExpr| match e.kind {
            TExprKind::Local(id) => self.counter(id),
            _ => None,
        };
        match &idx.kind {
            TExprKind::Int(_) => Some(Use {
                k: Self::constant(idx)?,
                ..plain(Base::None)
            }),
            TExprKind::Local(id) => match self.counter(*id) {
                Some(b) => Some(plain(b)),
                None => Some(Use {
                    inv: Some((self.invariant(idx)?, false)),
                    ..plain(Base::None)
                }),
            },
            TExprKind::Binary(op @ (BinOp::Add | BinOp::Sub), a, b) if self.int(idx.ty) => {
                let sub = *op == BinOp::Sub;
                // counter ± constant, counter ± invariant
                if let Some(bs) = base(a) {
                    if let Some(k) = Self::constant(b) {
                        return Some(Use {
                            k: if sub { -k } else { k },
                            ..plain(bs)
                        });
                    }
                    return Some(Use {
                        inv: Some((self.invariant(b)?, sub)),
                        ..plain(bs)
                    });
                }
                // constant + counter
                if let (Some(k), Some(bs), false) = (Self::constant(a), base(b), sub) {
                    return Some(Use { k, ..plain(bs) });
                }
                // invariant ± constant
                let w = self.invariant(a)?;
                let k = Self::constant(b)?;
                Some(Use {
                    k: if sub { -k } else { k },
                    inv: Some((w, false)),
                    base: Base::None,
                })
            }
            _ => None,
        }
    }
    fn indexed(&mut self, id: LocalId, idx: &TExpr, write: bool) -> Option<()> {
        let u = self.affine(idx)?;
        let TyKind::List(el) = self.t.kind(self.t.shallow(self.locals[id as usize].1)) else {
            return None;
        };
        if self.t.is_managed(*el) {
            return None;
        }
        self.target(id, u, write, false)
    }
    /// A character of a string local, read only to be compared.
    fn char_read(&mut self, e: &TExpr) -> Option<()> {
        self.tick()?;
        match &e.kind {
            TExprKind::Str(lit) if lit.len() == 1 && lit.is_ascii() => Some(()),
            TExprKind::Index(b, i) => {
                let TExprKind::Local(id) = b.kind else {
                    return None;
                };
                if !matches!(self.t.kind(self.t.shallow(b.ty)), TyKind::Str) {
                    return None;
                }
                let u = self.affine(i)?;
                self.target(id, u, false, true)
            }
            _ => None,
        }
    }
    fn is_char(&self, e: &TExpr) -> bool {
        match &e.kind {
            TExprKind::Str(lit) => lit.len() == 1,
            TExprKind::Index(b, _) => matches!(self.t.kind(self.t.shallow(b.ty)), TyKind::Str),
            _ => false,
        }
    }
    fn target(&mut self, id: LocalId, u: Use, write: bool, string: bool) -> Option<()> {
        self.dynamic |= u.base == Base::Outer;
        self.indexes += 1;
        self.writes += usize::from(write);
        let target = match self.targets.iter().position(|t| t.local == id) {
            Some(i) => &mut self.targets[i],
            None => {
                self.targets.push(Target {
                    local: id,
                    written: false,
                    string,
                    uses: vec![],
                    writes: vec![],
                });
                self.targets.last_mut()?
            }
        };
        target.written |= write;
        if !target.uses.contains(&u) {
            target.uses.push(u);
        }
        if write && !target.writes.contains(&u) {
            target.writes.push(u);
        }
        Some(())
    }
    fn expr(&mut self, e: &TExpr) -> Option<()> {
        self.tick()?;
        match &e.kind {
            TExprKind::Int(_) | TExprKind::Float(_) | TExprKind::Bool(_) => Some(()),
            // Nothing in the loop can assign a top-level variable or call code that does.
            TExprKind::Local(_) | TExprKind::Global(_) if self.scalar(e.ty) => Some(()),
            TExprKind::Field(b, _) | TExprKind::Unary(_, b) | TExprKind::ToFloat(b) => self.expr(b),
            // `a[i]==b[j]`, `s[i]!="x"`: characters compared as bytes
            TExprKind::Binary(BinOp::Eq | BinOp::Ne, a, b)
                if self.is_char(a) && self.is_char(b) =>
            {
                self.char_read(a)?;
                self.char_read(b)
            }
            TExprKind::Binary(_, a, b) | TExprKind::And(a, b) | TExprKind::Or(a, b)
                if self.scalar(a.ty) && self.scalar(b.ty) =>
            {
                self.expr(a)?;
                self.expr(b)
            }
            TExprKind::Cond(c, a, b) if self.scalar(e.ty) => {
                self.expr(c)?;
                self.expr(a)?;
                self.expr(b)
            }
            TExprKind::Builtin(Builtin::Sqrt | Builtin::Abs, args) if args.len() == 1 => {
                self.expr(&args[0])
            }
            TExprKind::Builtin(Builtin::Min2 | Builtin::Max2, args)
                if args.len() == 2 && self.scalar(e.ty) =>
            {
                self.expr(&args[0])?;
                self.expr(&args[1])
            }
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
            TPlaceKind::Local(id) if self.scalar(p.ty) && self.counter(*id).is_none() => {
                self.assigned.push(*id);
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
                TStmt::If(arms, other) => {
                    for (c, body) in arms {
                        self.expr(c)?;
                        self.block(body)?;
                    }
                    if let Some(body) = other {
                        self.block(body)?;
                    }
                }
                TStmt::Break => {}
                TStmt::Continue => self.continues = true,
                TStmt::For(
                    TFor::Range {
                        var,
                        start,
                        end,
                        step,
                    },
                    body,
                ) => {
                    let (lo, hi) = self.range(start, end, step.as_ref())?;
                    if self.counter(*var).is_some() {
                        return None;
                    }
                    // The inner loop assigns its variable, which may be a local that an index
                    // outside it uses as an offset (`a[i+w]`, then `for w in range(3)`).
                    self.assigned.push(*var);
                    self.ranges.push((*var, Base::Static { lo, hi }));
                    self.block(body)?;
                    self.ranges.pop();
                }
                _ => return None,
            }
        }
        Some(())
    }
}
