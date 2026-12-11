//! Narrow tables: a local `[int]` list made by `[c]*n` and then only indexed is stored as 32-bit
//! values until a value does not fit, when it widens to 64-bit (`RtNarrow` in the runtime). A
//! table of a million counts then takes 4 MB instead of 8.
//!
//! The representation is invisible only if nothing but the owning function's indexing can reach
//! the list, so the proof accepts a small language: every assignment to the local is `[c]*n`, and
//! every other mention is `l[i]` (read, assigned or updated with `+=`
//! and the like) or `len(l)`. Anything else (a call, a loop over it, a copy, a capture, `&l`, a
//! method, a recovered index such as `l[i]??0`) keeps the ordinary list.

use super::contains_mutation;
use crate::ast::BinOp;
use crate::tir::*;
use crate::types::{TyKind, TypeTable};
use std::collections::{HashMap, HashSet};

/// `[c]*n` or `n*[c]`: the element, the count, and whether the element comes first in the
/// source (operands are evaluated in source order).
pub(super) fn repeat_of(e: &TExpr) -> Option<(&TExpr, &TExpr, bool)> {
    let TExprKind::Binary(BinOp::Mul, a, b) = &e.kind else {
        return None;
    };
    let single = |x: &'_ TExpr| match &x.kind {
        TExprKind::List(items) if items.len() == 1 => Some(()),
        _ => None,
    };
    match (&a.kind, &b.kind) {
        (TExprKind::List(items), _) if single(a).is_some() => Some((&items[0], b, true)),
        (_, TExprKind::List(items)) if single(b).is_some() => Some((&items[0], a, false)),
        _ => None,
    }
}

/// Tables made with a constant count up to this stay ordinary lists.
const SMALL: i128 = 4096;

/// The locals of `f` that can be narrow tables.
pub(super) fn narrow_locals(f: &TFn, t: &TypeTable) -> HashSet<LocalId> {
    let is_int_list = |l: usize| {
        let ty = f.locals[l].1;
        match t.kind(t.shallow(ty)) {
            TyKind::List(e) => matches!(t.kind(t.shallow(*e)), TyKind::Int),
            _ => false,
        }
    };
    let candidates: HashSet<LocalId> = (0..f.locals.len())
        .filter(|&l| is_int_list(l) && !f.params.contains(&(l as LocalId)))
        .map(|l| l as LocalId)
        .collect();
    if candidates.is_empty() {
        return candidates;
    }
    let local_of = |p: &TPlace| match p.kind {
        TPlaceKind::Local(l) if candidates.contains(&l) => Some(l),
        _ => None,
    };
    let local_expr = |e: &TExpr| match e.kind {
        TExprKind::Local(l) if candidates.contains(&l) => Some(l),
        _ => None,
    };
    let mut made = HashSet::new();
    let mut large = HashSet::new();
    let mut bad = HashSet::new();
    // Mentions of each candidate, and how many of them are in an accepted form.
    let mut mentions: HashMap<LocalId, (usize, usize)> = HashMap::new();
    let accept = |l: LocalId, n: usize, m: &mut HashMap<LocalId, (usize, usize)>| {
        m.entry(l).or_default().1 += n;
    };
    visit_block(&f.body, &mut |n| match n {
        Node::Stmt(s) => match s {
            TStmt::Assign(p, v) => {
                if let Some(l) = local_of(p) {
                    if let Some((_, count, _)) = repeat_of(v) {
                        // A table made only at small constant sizes saves no memory worth a
                        // check per access.
                        if !matches!(count.kind, TExprKind::Int(k) if k <= SMALL) {
                            large.insert(l);
                        }
                        made.insert(l);
                        accept(l, 1, &mut mentions);
                    }
                } else if let TPlaceKind::Index(base, i) = &p.kind {
                    if let Some(l) = local_of(base) {
                        if contains_mutation(i) || contains_mutation(v) {
                            bad.insert(l);
                        }
                        accept(l, 1, &mut mentions);
                    }
                }
            }
            TStmt::Compound(p, op, v) => {
                if let TPlaceKind::Index(base, i) = &p.kind {
                    if let Some(l) = local_of(base) {
                        let checked = matches!(
                            op,
                            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::FloorDiv | BinOp::Mod
                        );
                        if !checked || contains_mutation(i) || contains_mutation(v) {
                            bad.insert(l);
                        }
                        accept(l, 1, &mut mentions);
                    }
                }
            }
            // Locals bound other than by assignment.
            TStmt::For(h, _) => {
                let mut bind = |l: &LocalId| {
                    bad.insert(*l);
                };
                let vars = |v: &ForVars| match v {
                    ForVars::One(l) => vec![*l],
                    ForVars::Tuple(ls) => ls.clone(),
                };
                match h {
                    TFor::Range { var, .. } | TFor::Str { var, .. } => bind(var),
                    TFor::List { vars: v, .. } => vars(v).iter().for_each(bind),
                    TFor::Enumerate { index, vars: v, .. } => {
                        bind(index);
                        vars(v).iter().for_each(bind)
                    }
                    TFor::Keys { var, .. } | TFor::Set { var, .. } => bind(var),
                    TFor::Items { key, value, .. } => {
                        bind(key);
                        bind(value)
                    }
                }
            }
            TStmt::Match(_, arms) => arms.iter().for_each(|a| bound_by(&a.pat, &mut bad)),
            _ => {}
        },
        Node::Place(p) => {
            if let Some(l) = local_of(p) {
                mentions.entry(l).or_default().0 += 1;
            }
        }
        Node::Expr(e) => match &e.kind {
            TExprKind::Local(l) if candidates.contains(l) => {
                mentions.entry(*l).or_default().0 += 1;
            }
            TExprKind::Index(base, i) => {
                if let Some(l) = local_expr(base) {
                    if contains_mutation(i) {
                        bad.insert(l);
                    }
                    accept(l, 1, &mut mentions);
                }
            }
            TExprKind::Builtin(Builtin::Len, a) if a.len() == 1 => {
                if let Some(l) = local_expr(&a[0]) {
                    accept(l, 1, &mut mentions);
                }
            }
            TExprKind::Match(_, arms) => arms.iter().for_each(|a| bound_by(&a.pat, &mut bad)),
            // `l[i]??d` and `l[i]?` turn a bad index into an error value: keep the list.
            TExprKind::Recover(x) => {
                if let TExprKind::Index(base, _) = &x.kind {
                    if let Some(l) = local_expr(base) {
                        bad.insert(l);
                    }
                }
            }
            _ => {}
        },
    });
    candidates
        .into_iter()
        .filter(|l| {
            made.contains(l)
                && large.contains(l)
                && !bad.contains(l)
                && mentions.get(l).is_some_and(|&(all, ok)| all == ok)
        })
        .collect()
}

pub(super) fn bound_by(p: &TPat, out: &mut HashSet<LocalId>) {
    match p {
        TPat::Bind(l) => {
            out.insert(*l);
        }
        TPat::Variant(_, ps) | TPat::Tuple(ps) | TPat::List(ps) | TPat::Or(ps) => {
            ps.iter().for_each(|p| bound_by(p, out))
        }
        TPat::Ok(p) | TPat::Err(p) => bound_by(p, out),
        TPat::Wild | TPat::Int(_) | TPat::Str(_) | TPat::Bool(_) => {}
    }
}
