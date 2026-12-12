//! Closed-use summaries for a fresh string-keyed map of append-only int lists.
//! The original values never escape; the only terminal observer uses length and checked sum.
use crate::ast::{BinOp, UnOp};
use crate::tir::*;
use crate::types::{ClosureOrigin, Ty, TyKind, TypeTable};

#[derive(Clone, Copy)]
pub(super) struct Plan<'a> {
    pub local: LocalId,
    pub source: &'a TExpr,
    pub callback: FnId,
    pub param: LocalId,
}

const MAX_MAIN: usize = 1024;
const MAX_PROJECTION: usize = 96;

pub(super) fn append<'a>(
    t: &TypeTable,
    p: &'a TPlace,
    args: &'a [TExpr],
    l: LocalId,
) -> Option<(&'a TPlace, &'a TExpr, &'a TExpr)> {
    let (TPlaceKind::Index(map, key), [value]) = (&p.kind, args) else {
        return None;
    };
    let leaf = |e: &TExpr, ty| {
        t.shallow(e.ty) == ty
            && matches!(
                e.kind,
                TExprKind::Local(_) | TExprKind::Str(_) | TExprKind::Int(_)
            )
    };
    (matches!(map.kind, TPlaceKind::Local(id) if id == l)
        && leaf(key, Ty::STR)
        && leaf(value, Ty::INT))
    .then_some((map, key, value))
}

pub(super) fn item_field(e: &TExpr, param: LocalId, field: u32) -> bool {
    matches!(&e.kind, TExprKind::TupleGet(x,k)
        if *k == field && matches!(x.kind,TExprKind::Local(l) if l == param))
}

fn projection(t: &TypeTable, f: &TFn, callback: &TExpr) -> Option<LocalId> {
    let [param] = f.params.as_slice() else {
        return None;
    };
    let TyKind::Closure(cid) = t.kind(t.shallow(callback.ty)) else {
        return None;
    };
    let item = t.shallow(f.locals[*param as usize].1);
    let TyKind::Tuple(fields) = t.kind(item) else {
        return None;
    };
    let [key, values] = fields.as_slice() else {
        return None;
    };
    if !matches!(&callback.kind, TExprKind::MakeClosure(c) if c.is_empty())
        || !t.closures[*cid as usize].captures.is_empty()
        || !matches!(t.closures[*cid as usize].origin, ClosureOrigin::Lambda(_))
        || f.env.map(|e| t.shallow(e)) != Some(t.shallow(callback.ty))
        || f.inout.as_slice() != [false]
        || !f.body.stmts.is_empty()
        || t.shallow(*key) != Ty::STR
        || !matches!(t.kind(t.shallow(*values)),TyKind::List(el) if t.shallow(*el)==Ty::INT)
    {
        return None;
    }
    let v = f.body.value.as_deref()?;
    let TExprKind::Tuple(parts) = &v.kind else {
        return None;
    };
    let [key_expr, metric] = parts.as_slice() else {
        return None;
    };
    if !item_field(key_expr, *param, 0) {
        return None;
    }
    fn check(t: &TypeTable, e: &TExpr, p: LocalId, used: &mut u8, fuel: &mut usize) -> Option<()> {
        *fuel = fuel.checked_sub(1)?;
        if !matches!(t.shallow(e.ty), Ty::INT | Ty::FLOAT) {
            return None;
        }
        match &e.kind {
            TExprKind::Int(_) | TExprKind::Float(_) => Some(()),
            TExprKind::Unary(UnOp::Neg, x) | TExprKind::ToFloat(x) => check(t, x, p, used, fuel),
            TExprKind::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div, a, b) => {
                check(t, a, p, used, fuel)?;
                check(t, b, p, used, fuel)
            }
            TExprKind::Builtin(b @ (Builtin::Len | Builtin::Sum), a)
                if matches!(a.as_slice(),[x] if item_field(x,p,1))
                    && t.shallow(e.ty) == Ty::INT =>
            {
                *used |= if *b == Builtin::Sum { 1 } else { 2 };
                Some(())
            }
            _ => None,
        }
    }
    let mut used = 0;
    let mut fuel = MAX_PROJECTION;
    check(t, metric, *param, &mut used, &mut fuel)?;
    (used == 3).then_some(*param)
}

pub(super) fn prove<'a>(t: &TypeTable, f: &'a TFn, all: &'a [TFn]) -> Option<Plan<'a>> {
    if f.body.stmts.len() > MAX_MAIN
        || f.body.value.is_some()
        || !f.params.is_empty()
        || f.env.is_some()
    {
        return None;
    }
    let mut picked = None;
    for (i, st) in f.body.stmts.iter().enumerate() {
        let TStmt::For(TFor::List { list, .. }, _) = st else {
            continue;
        };
        let mut e = list;
        if let TExprKind::Builtin(Builtin::Sort | Builtin::SortBy(_), a) = &e.kind {
            e = a.first()?;
        }
        let TExprKind::Builtin(Builtin::MapF(fid), a) = &e.kind else {
            continue;
        };
        let [items, fun] = a.as_slice() else { continue };
        let TExprKind::Builtin(Builtin::Items, args) = &items.kind else {
            continue;
        };
        let [source] = args.as_slice() else { continue };
        let TExprKind::Local(local) = source.kind else {
            continue;
        };
        let TyKind::Map(k, v) = t.kind(t.shallow(source.ty)) else {
            continue;
        };
        if t.shallow(*k) != Ty::STR
            || !matches!(t.kind(t.shallow(*v)),TyKind::List(el) if t.shallow(*el)==Ty::INT)
        {
            continue;
        }
        let Some(param) = projection(t, &all[*fid as usize], fun) else {
            continue;
        };
        if picked.is_some() {
            return None;
        }
        picked = Some((
            i,
            Plan {
                local,
                source,
                callback: *fid,
                param,
            },
        ));
    }
    let (stop, plan) = picked?;
    let mut init = None;
    for (i, s) in f.body.stmts[..stop].iter().enumerate() {
        if let TStmt::Assign(p, v) = s {
            if matches!(p.kind,TPlaceKind::Local(l) if l==plan.local)
                && matches!(&v.kind,TExprKind::Map(x) if x.is_empty())
            {
                if init.is_some() {
                    return None;
                }
                init = Some(i);
            }
        }
    }
    let first = init?;
    let mut scan = Scan {
        t,
        plan,
        fuel: MAX_MAIN,
        pushes: 0,
    };
    for (i, st) in f.body.stmts.iter().enumerate() {
        if i != first {
            scan.stmt(st, first < i && i < stop)?;
        }
    }
    (scan.pushes > 0).then_some(plan)
}

struct Scan<'t, 'a> {
    t: &'t TypeTable,
    plan: Plan<'a>,
    fuel: usize,
    pushes: usize,
}
impl<'a> Scan<'_, 'a> {
    fn tick(&mut self) -> Option<()> {
        self.fuel = self.fuel.checked_sub(1)?;
        Some(())
    }
    fn block(&mut self, b: &'a TBlock, before: bool) -> Option<()> {
        for s in &b.stmts {
            self.stmt(s, before)?;
        }
        if let Some(e) = b.value.as_deref() {
            self.expr(e, before)?;
        }
        Some(())
    }
    fn variable(&self, l: LocalId) -> Option<()> {
        (l != self.plan.local).then_some(())
    }
    fn bindings(&mut self, v: &ForVars) -> Option<()> {
        match v {
            ForVars::One(l) => self.variable(*l),
            ForVars::Tuple(v) => {
                if v.len() > self.fuel {
                    return None;
                }
                for l in v {
                    self.tick()?;
                    self.variable(*l)?;
                }
                Some(())
            }
        }
    }
    fn stmt(&mut self, s: &'a TStmt, before: bool) -> Option<()> {
        self.tick()?;
        match s {
            TStmt::Expr(e) | TStmt::Return(Some(e)) => self.expr(e, before)?,
            TStmt::Assign(p, e) | TStmt::Compound(p, _, e) => {
                self.place(p, before)?;
                self.expr(e, before)?;
            }
            TStmt::If(arms, other) => {
                for (cond, b) in arms {
                    self.expr(cond, before)?;
                    self.block(b, before)?;
                }
                if let Some(b) = other {
                    self.block(b, before)?;
                }
            }
            TStmt::While(e, b) => {
                self.expr(e, before)?;
                self.block(b, before)?;
            }
            TStmt::For(h, b) => {
                match h {
                    TFor::Range {
                        var,
                        start,
                        end,
                        step,
                    } => {
                        self.variable(*var)?;
                        self.expr(start, before)?;
                        self.expr(end, before)?;
                        if let Some(s) = step {
                            self.expr(s, before)?;
                        }
                    }
                    TFor::List { vars, list } => {
                        self.bindings(vars)?;
                        self.expr(list, before)?;
                    }
                    TFor::Enumerate { index, vars, list } => {
                        self.variable(*index)?;
                        self.bindings(vars)?;
                        self.expr(list, before)?;
                    }
                    TFor::Str { var, s } => {
                        self.variable(*var)?;
                        self.expr(s, before)?;
                    }
                    TFor::Keys { var, map } => {
                        self.variable(*var)?;
                        self.expr(map, before)?;
                    }
                    TFor::Items { key, value, map } => {
                        self.variable(*key)?;
                        self.variable(*value)?;
                        self.expr(map, before)?;
                    }
                    TFor::Set { var, set } => {
                        self.variable(*var)?;
                        self.expr(set, before)?;
                    }
                }
                self.block(b, before)?;
            }
            TStmt::Return(None) | TStmt::Break | TStmt::Continue => {}
            TStmt::Match(..) => return None, // Pattern bindings may reassign the candidate local.
        }
        Some(())
    }
    fn place(&mut self, p: &'a TPlace, before: bool) -> Option<()> {
        self.tick()?;
        match &p.kind {
            TPlaceKind::Local(l) => self.variable(*l),
            TPlaceKind::Global(_) => Some(()),
            TPlaceKind::Field(b, _) => self.place(b, before),
            TPlaceKind::Index(b, i) => {
                self.place(b, before)?;
                self.expr(i, before)
            }
        }
    }
    fn expr(&mut self, e: &'a TExpr, before: bool) -> Option<()> {
        use TExprKind as E;
        self.tick()?;
        match &e.kind {
            E::Local(l) if *l == self.plan.local => {
                if !std::ptr::eq(e, self.plan.source) {
                    return None;
                }
            }
            E::BuiltinMut(Builtin::Push, p, args)
                if before && append(self.t, p, args, self.plan.local).is_some() =>
            {
                let (_, key, value) = append(self.t, p, args, self.plan.local)?;
                self.tick()?;
                self.tick()?; // receiver Index and Local
                self.expr(key, before)?;
                self.expr(value, before)?;
                self.pushes += 1;
            }
            E::BuiltinMut(_, p, args) => {
                self.place(p, before)?;
                for x in args {
                    self.expr(x, before)?;
                }
            }
            E::Interp(parts) => {
                if parts.len() > 2 * self.fuel + 1 {
                    return None;
                }
                for p in parts {
                    if let TInterp::Val(x, _) = p {
                        self.expr(x, before)?;
                    }
                }
            }
            E::List(parts)
            | E::Tuple(parts)
            | E::Record(parts)
            | E::Variant(_, parts)
            | E::Call(_, parts)
            | E::MakeClosure(parts)
            | E::Builtin(_, parts) => {
                for x in parts {
                    self.expr(x, before)?;
                }
            }
            E::Map(entries) => {
                for (k, v) in entries {
                    self.expr(k, before)?;
                    self.expr(v, before)?;
                }
            }
            E::Field(x, _)
            | E::TupleGet(x, _)
            | E::Unary(_, x)
            | E::ToFloat(x)
            | E::Convert(x, None)
            | E::Truthy(x)
            | E::MakeOk(x)
            | E::MakeErr(x)
            | E::MakeFn(_, x) => self.expr(x, before)?,
            E::Binary(_, a, b)
            | E::And(a, b)
            | E::Or(a, b)
            | E::Index(a, b)
            | E::Convert(a, Some(b)) => {
                self.expr(a, before)?;
                self.expr(b, before)?;
            }
            E::Cond(c, a, b) => {
                self.expr(c, before)?;
                self.expr(a, before)?;
                self.expr(b, before)?;
            }
            E::CallClosure(_, c, args) | E::CallFn(c, args) => {
                self.expr(c, before)?;
                for x in args {
                    self.expr(x, before)?;
                }
            }
            E::Slice(x, l, h) => {
                self.expr(x, before)?;
                for x in l.as_deref().into_iter().chain(h.as_deref()) {
                    self.expr(x, before)?;
                }
            }
            E::If(arms, other) => {
                for (c, b) in arms {
                    self.expr(c, before)?;
                    self.block(b, before)?;
                }
                self.block(other, before)?;
            }
            E::Ref(_) | E::Try(_) | E::Recover(_) | E::OrElse(..) | E::Match(..) => return None,
            E::Int(_)
            | E::Float(_)
            | E::Bool(_)
            | E::Str(_)
            | E::Unit
            | E::Local(_)
            | E::Global(_)
            | E::Capture(_)
            | E::EnvSelf => {}
        }
        Some(())
    }
}

// No values of these internal C types are observable as Thorn lists or tuples.
pub(super) const ITEMS: &str = r#"
typedef struct { Str f0; const $ROW *f1; } ScoreItem;
typedef struct {
    int64_t rc, len, cap;
    ScoreItem data[];
} ScoreItems;
"#;

pub(super) const HELPERS: &str = r#"
static inline void score_append($ROW *s, int64_t value) {
    s->f0 = rt_len_add(s->f0, 1);
    if (!s->f3) {
        int64_t sum;
        if (__builtin_add_overflow(s->f1, value, &sum)) {
            s->f2 = value;
            s->f3 = true;
        } else {
            s->f1 = sum;
        }
    }
}
static inline int64_t score_sum(const $ROW *s, int line) {
    return s->f3 ? rt_add(s->f1, s->f2, line) : s->f1;
}
static inline ScoreItems *score_items_alloc(int64_t cap) {
    ScoreItems *l = (ScoreItems *)rt_alloc(rt_array_bytes(sizeof(ScoreItems), (uint64_t)cap, sizeof(ScoreItem)));
    l->rc = 1;
    l->len = 0;
    l->cap = cap;
    return l;
}
static inline int64_t score_items_len(const ScoreItems *l) {
    return l ? l->len : 0;
}
static inline void release_$IK(ScoreItems *l) {
    if (!l) return;
    RT_CHECK_LIVE(l->rc);
    if (--l->rc == 0) {
        for (int64_t i = 0; i < l->len; ++i) release_str(l->data[i].f0);
        rt_free(l);
    }
}
"#;
