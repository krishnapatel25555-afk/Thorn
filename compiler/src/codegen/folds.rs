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
use crate::types::{ClosureOrigin, Ty, TyKind, TypeTable};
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

/// A folded filter over contiguous int indices whose predicate is exactly a checked read of
/// the same Boolean list captured by value. The call's already-evaluated closure owns the list;
/// no other call, effect, or conversion runs in the predicate.
pub(super) fn bool_mask_range(t: &TypeTable, f: &TFn, args: &[TExpr], use_: Uses) -> bool {
    let [range, callback] = args else {
        return false;
    };
    let TExprKind::Builtin(Builtin::Range, bounds) = &range.kind else {
        return false;
    };
    let literal =
        |e: &TExpr, n| t.shallow(e.ty) == Ty::INT && matches!(e.kind, TExprKind::Int(k) if k == n);
    let unit = match bounds.as_slice() {
        [_] => true,
        [lo, _] => literal(lo, 0),
        [lo, _, step] => literal(lo, 0) && literal(step, 1),
        _ => false,
    };
    let ([param], Some(env), Some(value)) = (f.params.as_slice(), f.env, f.body.value.as_deref())
    else {
        return false;
    };
    let TyKind::Closure(cid) = t.kind(t.shallow(callback.ty)) else {
        return false;
    };
    let closure = &t.closures[*cid as usize];
    let TExprKind::MakeClosure(captures) = &callback.kind else {
        return false;
    };
    let ([actual], [(_, declared)]) = (captures.as_slice(), closure.captures.as_slice()) else {
        return false;
    };
    let (TExprKind::Index(base, i), TyKind::List(elem)) =
        (&value.kind, t.kind(t.shallow(actual.ty)))
    else {
        return false;
    };
    use_.len
        && use_.sum.is_some_and(|s| t.shallow(s) == Ty::INT)
        && unit
        && matches!(closure.origin, ClosureOrigin::Lambda(_))
        && t.shallow(env) == t.shallow(callback.ty)
        && f.inout.as_slice() == [false]
        && f.body.stmts.is_empty()
        && t.shallow(f.ret) == Ty::BOOL
        && t.shallow(value.ty) == Ty::BOOL
        && t.shallow(*elem) == Ty::BOOL
        && t.shallow(base.ty) == t.shallow(actual.ty)
        && t.shallow(*declared) == t.shallow(actual.ty)
        && t.shallow(f.locals[*param as usize].1) == Ty::INT
        && t.shallow(i.ty) == Ty::INT
        && matches!(base.kind, TExprKind::Capture(0))
        && matches!(i.kind, TExprKind::Local(l) if l == *param)
}

/// Only emitted for the proved pair. The fast path is restricted to large contiguous walks
/// so very short folds and unsupported targets continue to pay for just their ordinary work.
/// $MASK is the held closure's stable list field and $HI the already evaluated end of [0,$HI).
pub(super) const WORD_MASK: &str = r#"bool mask_fold_done = false;
#if defined(__BYTE_ORDER__) && defined(__ORDER_LITTLE_ENDIAN__) && defined(__ORDER_BIG_ENDIAN__) && (__BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__ || __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__)
if ($HI >= INT64_C(16384) && (uint64_t)$HI <= UINT64_C(4294967296) && (uint64_t)$HI <= PTRDIFF_MAX
     && $MASK && $HI <= $MASK->len && sizeof(bool) == 1 && sizeof(uint64_t) == 8) {
    const bool mask_false = false, mask_true = true;
    const bool *mask_data = $MASK->data;
    unsigned char false_byte, true_byte;
    memcpy(&false_byte, &mask_false, 1);
    memcpy(&true_byte, &mask_true, 1);
    if (false_byte == 0 && true_byte == 1) {
        const uint64_t ones = UINT64_C(0x0101010101010101), weights = UINT64_C(0x0001020304050607);
        const uint64_t stop = (uint64_t)$HI;
        uint64_t at = 0, count = 0, sum = 0;
        bool canonical = true;
        for (; stop - at >= 8; at += 8) {
            uint64_t word;
            memcpy(&word, mask_data + at, sizeof word);
#if __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
            word = __builtin_bswap64(word);
#endif
            if (word & ~ones) { canonical = false; break; }
            uint64_t hits = (word * ones) >> 56;
            uint64_t relative = (word * weights) >> 56;
            count += hits;
            sum += at * hits + relative;
        }
        if (canonical) {
            for (; at < stop; ++at) {
                unsigned char bit;
                memcpy(&bit, mask_data + at, 1);
                if (bit > 1) { canonical = false; break; }
                count += bit;
                sum += at * bit;
            }
        }
        if (canonical) {
            $COUNT = (int64_t)count;
            $SUM = (int64_t)sum;
            mask_fold_done = true;
        }
    }
}
#endif
"#;
