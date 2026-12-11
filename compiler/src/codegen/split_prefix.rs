//! Closed uses of a one-byte split can read a prefix and same-delimiter suffix directly.
use super::pat_binds;
use crate::tir::{
    visit_block, visit_stmt, Builtin, ForVars, LocalId, Node, TExpr, TExprKind, TFn, TFor,
    TPlaceKind, TStmt,
};
use crate::types::{Ty, TyKind, TypeTable};
use std::collections::HashSet;

pub(super) struct Plan<'a> {
    pub(super) local: LocalId,
    pub(super) src: &'a TExpr,
    pub(super) sep: u8,
    pub(super) count: usize,
}

fn local_is(e: &TExpr, local: LocalId) -> bool {
    matches!(&e.kind, TExprKind::Local(l) if *l == local)
}

fn byte_is(e: &TExpr, sep: u8) -> bool {
    matches!(&e.kind, TExprKind::Str(s) if s.len() == 1 && s.as_bytes()[0] == sep)
}

pub(super) fn join_base(e: &TExpr, local: LocalId, sep: u8) -> Option<&TExpr> {
    let TExprKind::Builtin(Builtin::Join, args) = &e.kind else {
        return None;
    };
    let [slice, delimiter] = args.as_slice() else {
        return None;
    };
    let TExprKind::Slice(base, Some(lo), None) = &slice.kind else {
        return None;
    };
    (byte_is(delimiter, sep) && matches!(&lo.kind, TExprKind::Int(2)) && local_is(base, local))
        .then_some(base.as_ref())
}

fn for_assigns(h: &TFor, local: LocalId) -> bool {
    let binds = |vs: &ForVars| match vs {
        ForVars::One(v) => *v == local,
        ForVars::Tuple(vs) => vs.contains(&local),
    };
    match h {
        TFor::Range { var, .. }
        | TFor::Str { var, .. }
        | TFor::Keys { var, .. }
        | TFor::Set { var, .. } => *var == local,
        TFor::List { vars, .. } => binds(vars),
        TFor::Enumerate { index, vars, .. } => *index == local || binds(vars),
        TFor::Items { key, value, .. } => *key == local || *value == local,
    }
}

pub(super) fn scan<'a>(tys: &TypeTable, f: &'a TFn, ss: &'a [TStmt]) -> Option<Plan<'a>> {
    let TStmt::Assign(place, value) = ss.first()? else {
        return None;
    };
    let TPlaceKind::Local(local) = &place.kind else {
        return None;
    };
    let local = *local;
    if f.params.contains(&local)
        || !matches!(tys.kind(tys.shallow(place.ty)), TyKind::List(t) if tys.shallow(*t) == Ty::STR)
    {
        return None;
    }
    let TExprKind::Builtin(Builtin::SplitSep, args) = &value.kind else {
        return None;
    };
    let [src, delim] = args.as_slice() else {
        return None;
    };
    let TExprKind::Str(s) = &delim.kind else {
        return None;
    };
    let [sep] = s.as_bytes() else {
        return None;
    };
    let sep = *sep;
    let mut admitted = HashSet::<*const TExpr>::new();
    let mut last = None;
    let mut blocked = None;
    let mut has_join = false;
    for (i, st) in ss.iter().enumerate().skip(1) {
        visit_stmt(st, &mut |n| match n {
            Node::Expr(e) => {
                let base = match &e.kind {
                    TExprKind::Index(base, idx)
                        if local_is(base, local) && matches!(&idx.kind, TExprKind::Int(0 | 1)) =>
                    {
                        Some(base.as_ref())
                    }
                    _ => {
                        let base = join_base(e, local, sep);
                        has_join |= base.is_some();
                        base
                    }
                };
                if let Some(base) = base {
                    admitted.insert(std::ptr::from_ref(base));
                    last = Some(i);
                }
                let bypasses_hook = match &e.kind {
                    TExprKind::Recover(_)
                    | TExprKind::Try(_)
                    | TExprKind::OrElse(..)
                    | TExprKind::Match(..) => true,
                    TExprKind::Builtin(Builtin::Print, v) => {
                        matches!(v.as_slice(), [only] if join_base(only, local, sep).is_some())
                    }
                    _ => false,
                };
                if bypasses_hook {
                    blocked.get_or_insert(i);
                }
            }
            Node::Stmt(TStmt::For(..) | TStmt::While(..) | TStmt::Match(..)) => {
                blocked.get_or_insert(i);
            }
            _ => {}
        });
    }
    let last = last?;
    if !has_join || blocked.is_some_and(|i| i <= last) {
        return None;
    }
    let mut invalid = false;
    let mut saw_def = false;
    visit_block(&f.body, &mut |n| match n {
        Node::Expr(e) if local_is(e, local) => {
            invalid |= !admitted.contains(&std::ptr::from_ref(e))
        }
        Node::Place(p) if matches!(&p.kind, TPlaceKind::Local(l) if *l == local) => {
            saw_def |= std::ptr::eq(place, p);
            invalid |= !std::ptr::eq(place, p);
        }
        Node::Stmt(TStmt::For(h, _)) => invalid |= for_assigns(h, local),
        Node::Stmt(TStmt::Match(_, arms))
        | Node::Expr(TExpr {
            kind: TExprKind::Match(_, arms),
            ..
        }) => {
            let mut binds = HashSet::new();
            for arm in arms {
                pat_binds(&arm.pat, &mut binds);
            }
            invalid |= binds.contains(&local);
        }
        _ => {}
    });
    (saw_def && !invalid).then_some(Plan {
        local,
        src,
        sep,
        count: last + 1,
    })
}
