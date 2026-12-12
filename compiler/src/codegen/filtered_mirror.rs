//! A closed list of ASCII-filtered string characters consumed only by mirrored equality.
use super::pat_binds;
use crate::ast::BinOp;
use crate::tir::{
    visit_block, visit_stmt, Builtin, ForVars, LocalId, Node, TExpr, TExprKind, TFn, TFor,
    TPlaceKind, TStmt,
};
use crate::types::{Ty, TyKind, TypeTable};
use std::collections::HashSet;

pub(super) struct Plan<'a> {
    pub(super) source: LocalId,
    pub(super) list: LocalId,
    pub(super) list_ty: Ty,
    pub(super) equality: &'a TExpr,
    pub(super) predicate: &'static str,
    pub(super) fold_case: bool,
}

fn is_local(e: &TExpr, local: LocalId) -> bool {
    matches!(&e.kind, TExprKind::Local(l) if *l == local)
}

fn for_binds(h: &TFor, local: LocalId) -> bool {
    let binds = |v: &ForVars| match v {
        ForVars::One(l) => *l == local,
        ForVars::Tuple(ls) => ls.contains(&local),
    };
    match h {
        TFor::Range { var, .. }
        | TFor::Str { var, .. }
        | TFor::Keys { var, .. }
        | TFor::Set { var, .. } => *var == local,
        TFor::Enumerate { index, vars, .. } => *index == local || binds(vars),
        TFor::List { vars, .. } => binds(vars),
        TFor::Items { key, value, .. } => *key == local || *value == local,
    }
}

fn mirrored(e: &TExpr, local: LocalId) -> Option<[&TExpr; 2]> {
    let TExprKind::Binary(BinOp::Eq, a, b) = &e.kind else {
        return None;
    };
    let (a, b) = if is_local(a, local) { (a, b) } else { (b, a) };
    let TExprKind::Builtin(Builtin::Rev, args) = &b.kind else {
        return None;
    };
    let [rev] = args.as_slice() else {
        return None;
    };
    (is_local(a, local) && is_local(rev, local)).then_some([a.as_ref(), rev])
}

pub(super) fn scan<'a>(
    tys: &TypeTable,
    f: &'a TFn,
    fns: &[TFn],
    ss: &'a [TStmt],
) -> Option<Plan<'a>> {
    let [TStmt::Assign(place, value), next, ..] = ss else {
        return None;
    };
    let TPlaceKind::Local(list) = place.kind else {
        return None;
    };
    if f.params.contains(&list)
        || !matches!(tys.kind(tys.shallow(place.ty)), TyKind::List(t) if tys.shallow(*t) == Ty::STR)
    {
        return None;
    }
    let TExprKind::Builtin(Builtin::Filter(fid), args) = &value.kind else {
        return None;
    };
    let [chars, closure] = args.as_slice() else {
        return None;
    };
    if !matches!(&closure.kind, TExprKind::MakeClosure(values) if values.is_empty()) {
        return None;
    }
    let TExprKind::Builtin(Builtin::Chars, args) = &chars.kind else {
        return None;
    };
    let [s] = args.as_slice() else {
        return None;
    };
    let (s, fold_case) = if let TExprKind::Builtin(Builtin::Lower | Builtin::Upper, args) = &s.kind
    {
        let [s] = args.as_slice() else {
            return None;
        };
        (s, true)
    } else {
        (s, false)
    };
    let TExprKind::Local(source) = s.kind else {
        return None;
    };
    if f.params
        .iter()
        .zip(&f.inout)
        .any(|(&l, &inout)| l == source && inout)
    {
        return None;
    }

    let cb = &fns[*fid as usize];
    let [arg] = cb.params.as_slice() else {
        return None;
    };
    if cb.inout.as_slice() != [false] || !cb.body.stmts.is_empty() {
        return None;
    }
    let TExprKind::Builtin(b, args) = &cb.body.value.as_deref()?.kind else {
        return None;
    };
    let [x] = args.as_slice() else {
        return None;
    };
    if !is_local(x, *arg) {
        return None;
    }
    let predicate = match b {
        Builtin::IsAlnum => "rt_is_alnum",
        Builtin::IsAlpha => "rt_is_alpha",
        Builtin::IsDigit => "rt_is_digit",
        _ => return None,
    };

    let mut found = None;
    let mut invalid = false;
    visit_stmt(next, &mut |n| {
        if let Node::Expr(e) = n {
            if let Some(reads) = mirrored(e, list) {
                invalid |= found.replace((e, reads)).is_some();
            }
        }
    });
    let (equality, reads) = found?;
    let mut saw_def = false;
    let mut saw_reads = [false; 2];
    visit_block(&f.body, &mut |n| match n {
        Node::Expr(e) if is_local(e, list) => {
            if let Some(i) = reads.iter().position(|r| std::ptr::eq(*r, e)) {
                saw_reads[i] = true;
            } else {
                invalid = true;
            }
        }
        Node::Place(p) if matches!(p.kind, TPlaceKind::Local(l) if l == list) => {
            saw_def |= std::ptr::eq(place, p);
            invalid |= !std::ptr::eq(place, p);
        }
        Node::Stmt(TStmt::For(h, _)) => invalid |= for_binds(h, list),
        Node::Stmt(TStmt::Match(_, arms))
        | Node::Expr(TExpr {
            kind: TExprKind::Match(_, arms),
            ..
        }) => {
            let mut binds = HashSet::new();
            for a in arms {
                pat_binds(&a.pat, &mut binds);
            }
            invalid |= binds.contains(&list);
        }
        _ => {}
    });
    (saw_def && saw_reads.into_iter().all(|x| x) && !invalid).then_some(Plan {
        source,
        list,
        list_ty: place.ty,
        equality,
        predicate,
        fold_case,
    })
}

pub(super) const SCALAR: &str = r#"
static inline bool $NAME(Str source) {
    const unsigned char *p = (const unsigned char *)str_ptr(source);
    int64_t i = 0, j = str_bytes(source);
    while (i < j) {
        unsigned char a = 0, b = 0;
        while (i < j && !$PRED(a = p[i])) ++i;
        while (i < j && !$PRED(b = p[j - 1])) --j;
        if (j - i <= 1) return true;
        if (($LEFT) != ($RIGHT)) return false;
        ++i;
        --j;
    }
    return true;
}
"#;
