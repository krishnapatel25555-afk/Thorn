//! Private integer-pair heaps use ordered packed keys until a key needs the wide representation.
use super::narrow::bound_by;
use crate::tir::*;
use crate::types::{Ty, TyKind, TypeTable};
use std::collections::{HashMap, HashSet};

pub(super) fn pair_element(t: &TypeTable, list: Ty) -> Option<Ty> {
    let TyKind::List(elem) = t.kind(t.shallow(list)) else {
        return None;
    };
    match t.kind(t.shallow(*elem)) {
        TyKind::Tuple(fields)
            if fields.len() == 2
                && fields
                    .iter()
                    .all(|&x| matches!(t.kind(t.shallow(x)), TyKind::Int)) =>
        {
            Some(*elem)
        }
        _ => None,
    }
}

pub(super) fn init(e: &TExpr) -> Option<&[TExpr]> {
    let TExprKind::List(items) = &e.kind else {
        return None;
    };
    match items.as_slice() {
        [] => Some(items),
        [item]
            if matches!(&item.kind, TExprKind::Tuple(fields) if fields.iter().all(|x|
            matches!(x.kind, TExprKind::Int(_) | TExprKind::Local(_)))) =>
        {
            Some(items)
        }
        _ => None,
    }
}

#[derive(Default)]
struct Uses {
    all: usize,
    allowed: usize,
    initialized: bool,
    heap_op: bool,
}

pub(super) fn locals(f: &TFn, t: &TypeTable) -> HashSet<LocalId> {
    let mut uses: HashMap<_, Uses> = f
        .locals
        .iter()
        .enumerate()
        .filter_map(|(i, (_, ty))| {
            let id = i as LocalId;
            (!f.params.contains(&id) && pair_element(t, *ty).is_some())
                .then_some((id, Uses::default()))
        })
        .collect();
    if uses.is_empty() {
        return HashSet::new();
    }
    let mut binds = HashSet::new();
    let mut recovery = false;
    visit_block(&f.body, &mut |n| match n {
        Node::Place(p) => {
            if let TPlaceKind::Local(id) = p.kind {
                if let Some(u) = uses.get_mut(&id) {
                    u.all += 1;
                }
            }
        }
        Node::Stmt(s) => match s {
            TStmt::Assign(
                TPlace {
                    kind: TPlaceKind::Local(id),
                    ..
                },
                val,
            ) if init(val).is_some() => {
                if let Some(u) = uses.get_mut(id) {
                    u.allowed += 1;
                    u.initialized = true;
                }
            }
            TStmt::For(header, _) => match header {
                TFor::Range { var, .. }
                | TFor::Str { var, .. }
                | TFor::Keys { var, .. }
                | TFor::Set { var, .. } => {
                    binds.insert(*var);
                }
                TFor::List { vars, .. } => bind_vars(vars, &mut binds),
                TFor::Enumerate { index, vars, .. } => {
                    binds.insert(*index);
                    bind_vars(vars, &mut binds);
                }
                TFor::Items { key, value, .. } => {
                    binds.extend([*key, *value]);
                }
            },
            TStmt::Match(_, arms) => {
                for a in arms {
                    bound_by(&a.pat, &mut binds);
                }
            }
            _ => {}
        },
        Node::Expr(e) => {
            let allow = |x: &TExpr, uses: &mut HashMap<LocalId, Uses>| {
                if let TExprKind::Local(id) = x.kind {
                    if let Some(u) = uses.get_mut(&id) {
                        u.allowed += 1;
                    }
                }
            };
            match &e.kind {
                TExprKind::Local(id) => {
                    if let Some(u) = uses.get_mut(id) {
                        u.all += 1;
                    }
                }
                TExprKind::Truthy(x) => allow(x, &mut uses),
                TExprKind::Builtin(Builtin::Len, args) if args.len() == 1 => {
                    allow(&args[0], &mut uses)
                }
                TExprKind::BuiltinMut(
                    b,
                    TPlace {
                        kind: TPlaceKind::Local(id),
                        ..
                    },
                    args,
                ) if matches!(
                    (b, args.len()),
                    (Builtin::HeapPush, 1) | (Builtin::HeapPop, 0)
                ) =>
                {
                    if let Some(u) = uses.get_mut(id) {
                        u.allowed += 1;
                        u.heap_op = true;
                    }
                }
                TExprKind::Match(_, arms) => {
                    for a in arms {
                        bound_by(&a.pat, &mut binds);
                    }
                }
                TExprKind::Recover(_) | TExprKind::Try(_) | TExprKind::OrElse(..) => {
                    recovery = true
                }
                _ => {}
            }
        }
    });
    uses.into_iter()
        .filter_map(|(id, u)| {
            (!recovery && u.initialized && u.heap_op && u.all == u.allowed && !binds.contains(&id))
                .then_some(id)
        })
        .collect()
}

fn bind_vars(vars: &ForVars, out: &mut HashSet<LocalId>) {
    match vars {
        ForVars::One(id) => {
            out.insert(*id);
        }
        ForVars::Tuple(ids) => out.extend(ids.iter().copied()),
    }
}
