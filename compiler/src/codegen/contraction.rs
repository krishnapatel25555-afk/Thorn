//! Version checked integer list contractions from an exact, closed typed statement pattern.

use super::narrow::repeat_of;
use crate::ast::BinOp;
use crate::tir::*;
use crate::types::{Ty, TyKind, TypeTable};

pub(super) struct Proof<'t> {
    pub left: &'t TExpr,
    pub right: &'t TExpr,
    pub rows: &'t TExpr,
    pub terms: &'t TExpr,
    pub cols: &'t TExpr,
    pub loop_: &'t TFor,
    pub column: LocalId,
    pub dest: LocalId,
    pub scalar: LocalId,
    pub source: LocalId,
}

fn root(e: &TExpr) -> Option<Root> {
    match e.kind {
        TExprKind::Local(l) => Some(Root::Local(l)),
        TExprKind::Global(g) => Some(Root::Global(g)),
        _ => None,
    }
}

fn local(p: &TPlace) -> Option<LocalId> {
    match p.kind {
        TPlaceKind::Local(l) => Some(l),
        _ => None,
    }
}

fn at(e: &TExpr, name: LocalId) -> Option<&TExpr> {
    match &e.kind {
        TExprKind::Index(base, idx) if root(idx) == Some(Root::Local(name)) => Some(base),
        _ => None,
    }
}

fn same_size(a: &TExpr, b: &TExpr) -> bool {
    match (&a.kind, &b.kind) {
        (TExprKind::Int(x), TExprKind::Int(y)) => x == y,
        _ => root(a).is_some_and(|r| root(b) == Some(r)),
    }
}

fn range(h: &TFor) -> Option<(LocalId, &TExpr)> {
    let TFor::Range {
        var,
        start,
        end,
        step,
    } = h
    else {
        return None;
    };
    if !matches!(start.kind, TExprKind::Int(0))
        || step
            .as_ref()
            .is_some_and(|e| !matches!(e.kind, TExprKind::Int(1)))
        || !matches!(end.kind, TExprKind::Int(_)) && root(end).is_none()
    {
        return None;
    }
    Some((*var, end))
}

/// Prove a rectangular, row-building integer contraction. The only mutation of the fresh
/// zero row before publishing it is a checked scalar times a disjoint input row, added to its
/// cells in order. Input variables and bounds cannot change here. Nothing can inspect a
/// partly updated row or the innermost binder during an iteration. The surrounding loops,
/// reads, row allocation, and append are emitted unchanged.
pub(super) fn prove<'t>(t: &TypeTable, h: &'t TFor, body: &'t TBlock) -> Option<Proof<'t>> {
    let (i, rows) = range(h)?;
    let [TStmt::Assign(dest, zeros), TStmt::For(middle, b), TStmt::Expr(append)] =
        body.stmts.as_slice()
    else {
        return None;
    };
    let row = local(dest)?;
    let (zero, count, _) = repeat_of(zeros)?;
    let (k, terms) = range(middle)?;
    let [TStmt::Assign(scalar, x), TStmt::Assign(source, y), TStmt::For(inner, c)] =
        b.stmts.as_slice()
    else {
        return None;
    };
    let sx = local(scalar)?;
    let sy = local(source)?;
    let (j, cols) = range(inner)?;
    let [TStmt::Compound(cell, BinOp::Add, product)] = c.stmts.as_slice() else {
        return None;
    };
    let TPlaceKind::Index(outrow, col) = &cell.kind else {
        return None;
    };
    let TExprKind::Binary(BinOp::Mul, a, v) = &product.kind else {
        return None;
    };
    let TExprKind::BuiltinMut(Builtin::Push, out, args) = &append.kind else {
        return None;
    };
    if !matches!(out.kind, TPlaceKind::Local(_) | TPlaceKind::Global(_)) {
        return None;
    }
    let [finished] = args.as_slice() else {
        return None;
    };
    let left = at(at(x, k)?, i)?;
    let right = at(y, k)?;
    let changed = [
        Root::Local(i),
        Root::Local(k),
        Root::Local(j),
        Root::Local(row),
        Root::Local(sx),
        Root::Local(sy),
        out.root(),
    ];
    let is_int = |ty: Ty| matches!(t.kind(t.shallow(ty)), TyKind::Int);
    let element = |ty: Ty| match t.kind(t.shallow(ty)) {
        TyKind::List(e) => Some(*e),
        _ => None,
    };
    let is_row = |ty: Ty| element(ty).is_some_and(is_int);
    let is_matrix = |ty: Ty| element(ty).is_some_and(is_row);

    if body.value.is_some()
        || b.value.is_some()
        || c.value.is_some()
        || !matches!(zero.kind, TExprKind::Int(0))
        || !is_int(zero.ty)
        || !same_size(count, cols)
        || local(outrow) != Some(row)
        || root(col) != Some(Root::Local(j))
        || root(a) != Some(Root::Local(sx))
        || root(at(v, j)?) != Some(Root::Local(sy))
        || root(finished) != Some(Root::Local(row))
        || !is_row(dest.ty)
        || !is_row(source.ty)
        || !is_int(scalar.ty)
        || !is_int(cell.ty)
        || !is_int(product.ty)
        || !is_int(x.ty)
        || !is_matrix(left.ty)
        || !is_matrix(right.ty)
        || [rows, terms, cols].iter().any(|e| !is_int(e.ty))
        || changed
            .iter()
            .enumerate()
            .any(|(n, r)| changed[..n].contains(r))
        || [
            Some(root(left)?),
            Some(root(right)?),
            root(rows),
            root(terms),
            root(cols),
        ]
        .into_iter()
        .flatten()
        .any(|r| changed.contains(&r))
    {
        return None;
    }
    Some(Proof {
        left,
        right,
        rows,
        terms,
        cols,
        loop_: inner,
        column: j,
        dest: row,
        scalar: sx,
        source: sy,
    })
}

#[cfg(test)]
mod tests {
    use crate::{compile_to_c, diag::Source, Options};

    const RECTANGLE: &str = "\
product(left,right,rows,common,cols)=
 out=[]
 for u in range(rows):
  acc=[0]*cols
  for v in range(common):
   coeff=left[u][v]
   items=right[v]
   for w in range(cols):acc[w]+=coeff*items[w]
  out.push(acc)
 out
print(product([[2,3]],[[5,7,1],[11,13,0]],1,2,3))
";

    fn versioned(s: &str, v1: bool) -> bool {
        compile_to_c(&mut Source::new("contraction.th", s), Options { v1 })
            .unwrap()
            .contains("/* bounded integer contraction */")
    }

    #[test]
    fn matches_renamed_rectangular_loop_only_when_closed() {
        for v1 in [false, true] {
            assert!(versioned(RECTANGLE, v1));
            assert!(versioned(&RECTANGLE.replace("[0]*cols", "cols*[0]"), v1));
            assert!(versioned(
                &RECTANGLE.replace("range(cols)", "range(0,cols,1)"),
                v1
            ));
            for (before, after) in [
                ("[0]*cols", "[1]*cols"),
                ("coeff=left[u][v]", "coeff=left[v][u]"),
                ("items=right[v]", "items=right[u]"),
                ("items[w]", "items[w-1]"),
                ("acc[w]+=", "acc[w-1]+="),
                ("[0]*cols", "[0]*rows"),
                ("out.push(acc)", "left.push(acc)"),
                ("   items=right[v]", "   items=right[v]\n   cols+=1"),
                ("   items=right[v]", "   items=right[v]\n   print(acc)"),
            ] {
                assert!(!versioned(&RECTANGLE.replace(before, after), v1), "{after}");
            }
        }
    }
}
