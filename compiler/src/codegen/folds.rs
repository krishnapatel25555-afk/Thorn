//! Folded lists: a local list of numbers assigned once from `xs.filter{..}` or `xs.map{..}`, and
//! afterwards only measured with `len(l)` and `l.sum`, is never built. The loop that would fill
//! it counts and adds up its elements instead, and each later `len(l)` or `l.sum` reads the
//! result: `p=range(n+1).filter{s[_]};print(p.len,p.sum)` allocates nothing for `p`.
//!
//! The results are the same at every use, because nothing can change the list between the
//! assignment and the uses: the proof accepts one assignment to the local, whose value is the
//! `filter` or `map`, and every other mention is `len(l)` or `l.sum` in the statements after it
//! in the same block. Anything else (a loop over the list, an index, a copy, a capture, `&l`, a
//! second assignment, a use before the assignment or in another block) keeps the list.
//!
//! An integer sum is checked as `sum` checks it, element by element in order. When an addition
//! would overflow, the loop keeps the partial sum and that element, and every `l.sum` adds them
//! again with the same checked addition: the program stops with the same message, at the line of
//! the `sum`, as it would have when the list was summed there.

use crate::tir::*;
use crate::types::{Ty, TyKind, TypeTable};
use std::collections::{HashMap, HashSet};

/// The measures a folded list needs: its length, and its sum with the type of `l.sum` (which adds
/// narrower integers in `int`).
#[derive(Clone, Copy, Default)]
pub(super) struct Uses {
    pub len: bool,
    pub sum: Option<Ty>,
}

/// The locals of `f` whose lists can be folded, and the measures each needs.
pub(super) fn fold_locals(f: &TFn, t: &TypeTable) -> HashMap<LocalId, Uses> {
    let numbers = |l: usize| {
        let ty = f.locals[l].1;
        match t.kind(t.shallow(ty)) {
            TyKind::List(e) => matches!(
                t.kind(t.shallow(*e)),
                TyKind::Int | TyKind::Float | TyKind::Num(_)
            ),
            _ => false,
        }
    };
    let candidates: HashSet<LocalId> = (0..f.locals.len())
        .filter(|&l| numbers(l) && !f.params.contains(&(l as LocalId)))
        .map(|l| l as LocalId)
        .collect();
    let mut out = HashMap::new();
    if candidates.is_empty() || f.inout.iter().any(|v| *v) {
        return out;
    }
    // Every mention of each candidate, the accepted measures among them, and the assignments.
    let mut mentions: HashMap<LocalId, usize> = HashMap::new();
    let mut measured: HashMap<LocalId, (usize, Uses)> = HashMap::new();
    let mut assigned: HashMap<LocalId, usize> = HashMap::new();
    let mut bound = HashSet::new();
    visit_block(&f.body, &mut |n| match n {
        Node::Stmt(TStmt::Assign(p, _)) => {
            if let TPlaceKind::Local(l) = p.kind {
                *assigned.entry(l).or_default() += 1;
            }
        }
        Node::Stmt(TStmt::For(h, _)) => bound.extend(for_bound(h)),
        Node::Stmt(TStmt::Match(_, arms)) => arms
            .iter()
            .for_each(|a| super::narrow::bound_by(&a.pat, &mut bound)),
        Node::Expr(e) => match &e.kind {
            TExprKind::Local(l) if candidates.contains(l) => *mentions.entry(*l).or_default() += 1,
            TExprKind::Builtin(b @ (Builtin::Len | Builtin::Sum), a) if a.len() == 1 => {
                if let TExprKind::Local(l) = a[0].kind {
                    let m = measured.entry(l).or_default();
                    m.0 += 1;
                    if matches!(b, Builtin::Len) {
                        m.1.len = true;
                    } else {
                        m.1.sum = Some(e.ty);
                    }
                }
            }
            TExprKind::Match(_, arms) => arms
                .iter()
                .for_each(|a| super::narrow::bound_by(&a.pat, &mut bound)),
            _ => {}
        },
        Node::Place(p) => {
            if let TPlaceKind::Local(l) = p.kind {
                if candidates.contains(&l) {
                    *mentions.entry(l).or_default() += 1;
                }
            }
        }
        _ => {}
    });
    for &l in &candidates {
        let Some(&(uses, how)) = measured.get(&l) else {
            continue;
        };
        if assigned.get(&l) != Some(&1) || bound.contains(&l) {
            continue;
        }
        let Some((block, at)) = definition(&f.body, l) else {
            continue;
        };
        // After the assignment in its block: every mention there, all of them measures.
        let mut after = 0;
        let mut count = |n: Node| match n {
            Node::Expr(e) if matches!(e.kind, TExprKind::Local(x) if x == l) => after += 1,
            Node::Place(p) if matches!(p.kind, TPlaceKind::Local(x) if x == l) => after += 1,
            _ => {}
        };
        for s in &block.stmts[at + 1..] {
            visit_stmt(s, &mut count);
        }
        if let Some(v) = &block.value {
            visit_expr(v, &mut count);
        }
        // The assignment's own place is the one mention before them.
        if mentions.get(&l) == Some(&(after + 1)) && after == uses {
            out.insert(l, how);
        }
    }
    out
}

/// The value of a folded list's assignment: `filter` or `map` of a sequence.
pub(super) fn foldable(value: &TExpr) -> bool {
    matches!(
        value.kind,
        TExprKind::Builtin(Builtin::Filter(_) | Builtin::MapF(_), _)
    )
}

/// The block holding the statement `l = filter/map`, and its position, searched through the
/// blocks of statements (not those inside expressions).
fn definition(b: &TBlock, l: LocalId) -> Option<(&TBlock, usize)> {
    for (i, s) in b.stmts.iter().enumerate() {
        match s {
            TStmt::Assign(p, v) if matches!(p.kind, TPlaceKind::Local(x) if x == l) => {
                return foldable(v).then_some((b, i));
            }
            TStmt::If(arms, els) => {
                for (_, body) in arms {
                    if let Some(d) = definition(body, l) {
                        return Some(d);
                    }
                }
                if let Some(d) = els.as_ref().and_then(|e| definition(e, l)) {
                    return Some(d);
                }
            }
            TStmt::While(_, body) | TStmt::For(_, body) => {
                if let Some(d) = definition(body, l) {
                    return Some(d);
                }
            }
            TStmt::Match(_, arms) => {
                for a in arms {
                    if let Some(d) = definition(&a.body, l) {
                        return Some(d);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// The locals a loop header binds.
fn for_bound(h: &TFor) -> Vec<LocalId> {
    let vars = |v: &ForVars| match v {
        ForVars::One(l) => vec![*l],
        ForVars::Tuple(ls) => ls.clone(),
    };
    match h {
        TFor::Range { var, .. } | TFor::Str { var, .. } => vec![*var],
        TFor::List { vars: v, .. } => vars(v),
        TFor::Enumerate { index, vars: v, .. } => {
            let mut out = vars(v);
            out.push(*index);
            out
        }
        TFor::Keys { var, .. } | TFor::Set { var, .. } => vec![*var],
        TFor::Items { key, value, .. } => vec![*key, *value],
    }
}
