//! Separability proof for pure integer rectangular stencil maps.
use crate::ast::{BinOp, UnOp};
use crate::tir::*;
use crate::types::{Ty, TyKind, TypeTable};

#[derive(Clone)]
pub(super) struct Plan {
    pub matrix: Matrix,
    pub row_radius: i64,
    pub col_radius: i64,
    pub excludes_center: bool,
    pub scalar: String,
}

#[derive(Clone, Copy)]
pub(super) enum Matrix {
    Local(LocalId),
    Global(GlobalId),
}

#[derive(Clone, Copy)]
enum GridUse {
    Global(GlobalId),
    Capture(u32),
}
impl GridUse {
    fn matches(self, e: &TExpr) -> bool {
        match (self, &e.kind) {
            (Self::Global(a), TExprKind::Global(b)) => a == *b,
            (Self::Capture(a), TExprKind::Capture(b)) => a == *b,
            _ => false,
        }
    }
}

pub(super) fn prove(
    t: &TypeTable,
    fns: &[TFn],
    outer: FnId,
    args: &[TExpr],
    out_ty: Ty,
) -> Option<Plan> {
    prove_impl(t, fns, outer, args, out_ty, false)
}

/// A repeated byte grid must stay binary even after later generations. This
/// stricter proof does not change the ordinary single-generation stencil.
pub(super) fn prove_binary(
    t: &TypeTable,
    fns: &[TFn],
    outer: FnId,
    args: &[TExpr],
    out_ty: Ty,
) -> Option<Plan> {
    prove_impl(t, fns, outer, args, out_ty, true)
}

fn prove_impl(
    t: &TypeTable,
    fns: &[TFn],
    outer: FnId,
    args: &[TExpr],
    out_ty: Ty,
    binary: bool,
) -> Option<Plan> {
    let [rs, row_closure] = args else { return None };
    let grid = length(one_range(rs)?)?;
    if t.shallow(grid.ty) != t.shallow(out_ty) || !int_grid(t, grid.ty) {
        return None;
    }
    let TExprKind::MakeClosure(row_caps) = &row_closure.kind else {
        return None;
    };
    let (matrix, row_grid) = match grid.kind {
        TExprKind::Global(g) if row_caps.is_empty() => (Matrix::Global(g), GridUse::Global(g)),
        TExprKind::Local(g) if matches!(row_caps.as_slice(), [v] if local(v,g)) => {
            (Matrix::Local(g), GridUse::Capture(0))
        }
        _ => return None,
    };
    let rows = fns.get(outer as usize)?;
    let [r] = rows.params.as_slice() else {
        return None;
    };
    let row_value = just_value(rows)?;
    let TExprKind::Builtin(Builtin::MapF(inner), col_args) = &row_value.kind else {
        return None;
    };
    let [cs, col_closure] = col_args.as_slice() else {
        return None;
    };
    if !matches!(length(one_range(cs)?)?.kind,
        TExprKind::Index(ref base, ref index)
        if row_grid.matches(base) && number(index) == Some(0))
    {
        return None;
    }
    let TExprKind::MakeClosure(caps) = &col_closure.kind else {
        return None;
    };
    let r_cap = caps.iter().position(|v| local(v, *r))? as u32;
    let inner_grid = match row_grid {
        GridUse::Global(g) if caps.len() == 1 => GridUse::Global(g),
        GridUse::Capture(_) if caps.len() == 2 => {
            let ix = caps.iter().position(|v| row_grid.matches(v))? as u32;
            if ix == r_cap {
                return None;
            }
            GridUse::Capture(ix)
        }
        _ => return None,
    };
    let cols = fns.get(*inner as usize)?;
    let [c] = cols.params.as_slice() else {
        return None;
    };
    let TExprKind::Call(kernel, call_args) = &just_value(cols)?.kind else {
        return None;
    };
    let [g_arg, r_arg, c_arg] = call_args.as_slice() else {
        return None;
    };
    if !inner_grid.matches(g_arg)
        || !matches!(r_arg.kind, TExprKind::Capture(c) if c == r_cap)
        || !local(c_arg, *c)
    {
        return None;
    }
    let kernel = fns.get(*kernel as usize)?;
    if kernel.inout.iter().any(|&io| io)
        || kernel.env.is_some()
        || !matches!(t.kind(t.shallow(kernel.ret)), TyKind::Int)
    {
        return None;
    }
    let [g, r, c] = kernel.params.as_slice() else {
        return None;
    };
    let [TStmt::Assign(place, zero), TStmt::For(
        TFor::Range {
            var: i,
            start: rs,
            end: re,
            step: None,
        },
        row_loop,
    )] = kernel.body.stmts.as_slice()
    else {
        return None;
    };
    let TPlaceKind::Local(acc) = place.kind else {
        return None;
    };
    if number(zero) != Some(0)
        || row_loop.value.is_some()
        || !matches!(t.kind(t.shallow(place.ty)), TyKind::Int)
    {
        return None;
    }
    let row_radius = radius(rs, re, *r)?;
    let [TStmt::For(
        TFor::Range {
            var: j,
            start: cs,
            end: ce,
            step: None,
        },
        col_loop,
    )] = row_loop.stmts.as_slice()
    else {
        return None;
    };
    if col_loop.value.is_some() {
        return None;
    }
    let col_radius = radius(cs, ce, *c)?;
    if binary && (row_radius != 1 || col_radius != 1) {
        return None;
    }
    let [TStmt::If(arms, None)] = col_loop.stmts.as_slice() else {
        return None;
    };
    let [(guard, add)] = arms.as_slice() else {
        return None;
    };
    let mut terms = Vec::new();
    if binary {
        short_conjunction(guard, &mut terms, 6)?;
    } else {
        conjunction(guard, &mut terms);
    }
    let (excludes_center, bounds) = match terms.as_slice() {
        [center, rest @ ..] if center_excluded(center, *i, *j, *r, *c) => (true, rest),
        rest => (false, rest),
    };
    let [ip, jp, ir, jc] = bounds else {
        return None;
    };
    let positive = |e: &TExpr, id| {
        matches!(&e.kind, TExprKind::Binary(BinOp::Ge, x, z)
            if local(x, id) && number(z) == Some(0))
    };
    if !positive(ip, *i)
        || !positive(jp, *j)
        || !matches!(&ir.kind,TExprKind::Binary(BinOp::Lt, x, y)
            if local(x,*i) && length(y).is_some_and(|q| local(q,*g)))
        || !matches!(&jc.kind,TExprKind::Binary(BinOp::Lt, x, y)
            if local(x,*j) && length(y).is_some_and(|q| row_zero(q,*g)))
    {
        return None;
    }
    if add.value.is_some() {
        return None;
    }
    let [TStmt::Compound(acc_place, BinOp::Add, term)] = add.stmts.as_slice() else {
        return None;
    };
    if !matches!(acc_place.kind,TPlaceKind::Local(a) if a==acc) || !cell(term, *g, *i, *j) {
        return None;
    }
    let distinct = [*g, *r, *c, *i, *j, acc];
    if distinct
        .iter()
        .enumerate()
        .any(|(k, x)| distinct[..k].contains(x))
    {
        return None;
    }
    let body = Post {
        g: *g,
        r: *r,
        c: *c,
        acc,
    };
    let post = kernel.body.value.as_deref()?;
    // Each admitted result is zero, one, or the current binary center. The
    // existing pure predicate language may inspect the full integer sum.
    if binary && !body.bounded_int(post, true, &mut 96, 24) {
        return None;
    }
    let scalar = body.int(post)?;
    Some(Plan {
        matrix,
        row_radius,
        col_radius,
        excludes_center,
        scalar,
    })
}
fn int_grid(t: &TypeTable, ty: Ty) -> bool {
    match t.kind(t.shallow(ty)) {
        TyKind::List(row) => matches!(t.kind(t.shallow(*row)), TyKind::List(el)
            if matches!(t.kind(t.shallow(*el)), TyKind::Int)),
        _ => false,
    }
}
fn just_value(f: &TFn) -> Option<&TExpr> {
    if !f.body.stmts.is_empty() || f.inout.iter().any(|&b| b) {
        return None;
    }
    f.body.value.as_deref()
}
fn number(e: &TExpr) -> Option<i64> {
    match e.kind {
        TExprKind::Int(n) => i64::try_from(n).ok(),
        _ => None,
    }
}
fn local(e: &TExpr, id: LocalId) -> bool {
    matches!(e.kind, TExprKind::Local(l) if l == id)
}
fn one_range(e: &TExpr) -> Option<&TExpr> {
    let TExprKind::Builtin(Builtin::Range, args) = &e.kind else {
        return None;
    };
    match args.as_slice() {
        [hi] => Some(hi),
        [lo, hi] if number(lo) == Some(0) => Some(hi),
        _ => None,
    }
}
fn length(e: &TExpr) -> Option<&TExpr> {
    let TExprKind::Builtin(Builtin::Len, args) = &e.kind else {
        return None;
    };
    let [x] = args.as_slice() else { return None };
    Some(x)
}
fn radius(start: &TExpr, end: &TExpr, base: LocalId) -> Option<i64> {
    let r = match &start.kind {
        TExprKind::Binary(BinOp::Sub, x, k) if local(x, base) => number(k)?,
        _ if local(start, base) => 0,
        _ => return None,
    };
    if !(0..=3).contains(&r)
        || !matches!(&end.kind,
        TExprKind::Binary(BinOp::Add,x,k) if local(x,base) && number(k)==Some(r+1))
    {
        return None;
    }
    Some(r)
}
fn conjunction<'a>(e: &'a TExpr, out: &mut Vec<&'a TExpr>) {
    if let TExprKind::And(a, b) = &e.kind {
        conjunction(a, out);
        conjunction(b, out);
    } else {
        out.push(e);
    }
}
fn short_conjunction<'a>(e: &'a TExpr, out: &mut Vec<&'a TExpr>, depth: u8) -> Option<()> {
    if depth == 0 || out.len() == 5 {
        return None;
    }
    if let TExprKind::And(a, b) = &e.kind {
        short_conjunction(a, out, depth - 1)?;
        short_conjunction(b, out, depth - 1)?;
    } else {
        out.push(e);
    }
    Some(())
}

fn center_excluded(e: &TExpr, i: LocalId, j: LocalId, r: LocalId, c: LocalId) -> bool {
    let TExprKind::Or(a, b) = &e.kind else {
        return false;
    };
    let ne = |x: &TExpr, a, b| matches!(&x.kind,TExprKind::Binary(BinOp::Ne,l,r) if local(l,a) && local(r,b));
    ne(a, i, r) && ne(b, j, c)
}
fn row_zero(e: &TExpr, g: LocalId) -> bool {
    matches!(&e.kind,TExprKind::Index(x,i) if local(x,g) && number(i)==Some(0))
}
fn cell(e: &TExpr, g: LocalId, r: LocalId, c: LocalId) -> bool {
    matches!(&e.kind,TExprKind::Index(x,i) if local(i,c) &&
        matches!(&x.kind,TExprKind::Index(base,j) if local(base,g) && local(j,r)))
}

struct Post {
    g: LocalId,
    r: LocalId,
    c: LocalId,
    acc: LocalId,
}
impl Post {
    fn spend(fuel: &mut u8, depth: u8) -> bool {
        if depth == 0 || *fuel == 0 {
            return false;
        }
        *fuel -= 1;
        true
    }

    fn bounded_int(&self, e: &TExpr, binary_result: bool, fuel: &mut u8, depth: u8) -> bool {
        if !Self::spend(fuel, depth) {
            return false;
        }
        if local(e, self.acc) {
            return !binary_result;
        }
        if cell(e, self.g, self.r, self.c) {
            return true;
        }
        if let Some(n) = number(e) {
            return !binary_result || (0..=1).contains(&n);
        }
        let TExprKind::Cond(b, x, y) = &e.kind else {
            return false;
        };
        self.bounded_bool(b, fuel, depth - 1)
            && self.bounded_int(x, binary_result, fuel, depth - 1)
            && self.bounded_int(y, binary_result, fuel, depth - 1)
    }

    fn bounded_bool(&self, e: &TExpr, fuel: &mut u8, depth: u8) -> bool {
        if !Self::spend(fuel, depth) {
            return false;
        }
        match &e.kind {
            TExprKind::Bool(_) => true,
            TExprKind::Unary(UnOp::Not, x) => self.bounded_bool(x, fuel, depth - 1),
            TExprKind::Or(a, b) | TExprKind::And(a, b) => {
                self.bounded_bool(a, fuel, depth - 1) && self.bounded_bool(b, fuel, depth - 1)
            }
            TExprKind::Binary(
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge,
                a,
                b,
            ) => {
                self.bounded_int(a, false, fuel, depth - 1)
                    && self.bounded_int(b, false, fuel, depth - 1)
            }
            _ => false,
        }
    }

    fn int(&self, e: &TExpr) -> Option<String> {
        if local(e, self.acc) {
            return Some("sum".into());
        }
        if cell(e, self.g, self.r, self.c) {
            return Some("center".into());
        }
        if let Some(n) = number(e) {
            return Some(if n == i64::MIN {
                "INT64_MIN".into()
            } else if n < 0 {
                format!("(-INT64_C({}))", -n)
            } else {
                format!("INT64_C({n})")
            });
        }
        let TExprKind::Cond(b, l, r) = &e.kind else {
            return None;
        };
        Some(format!(
            "({} ? {} : {})",
            self.bool(b)?,
            self.int(l)?,
            self.int(r)?
        ))
    }
    fn bool(&self, e: &TExpr) -> Option<String> {
        match &e.kind {
            TExprKind::Bool(v) => Some(i32::from(*v).to_string()),
            TExprKind::Unary(UnOp::Not, x) => Some(format!("(!{})", self.bool(x)?)),
            TExprKind::Or(a, b) => Some(format!("({} || {})", self.bool(a)?, self.bool(b)?)),
            TExprKind::And(a, b) => Some(format!("({} && {})", self.bool(a)?, self.bool(b)?)),
            TExprKind::Binary(op, a, b) => {
                let op = match op {
                    BinOp::Eq => "==",
                    BinOp::Ne => "!=",
                    BinOp::Lt => "<",
                    BinOp::Le => "<=",
                    BinOp::Gt => ">",
                    BinOp::Ge => ">=",
                    _ => return None,
                };
                Some(format!("({} {op} {})", self.int(a)?, self.int(b)?))
            }
            _ => None,
        }
    }
}

pub(super) fn helpers(
    plan: &Plan,
    name: &str,
    grid: &str,
    row: &str,
    gk: &str,
    rk: &str,
) -> String {
    let ry = plan.row_radius.to_string();
    let rx = plan.col_radius.to_string();
    let limit = ((2 * plan.row_radius + 1) * (2 * plan.col_radius + 1)).to_string();
    let skip = if plan.excludes_center {
        "sum -= center;"
    } else {
        ""
    };
    super::templates::fill(
        C_HELPERS,
        &[
            ("$NAME", name),
            ("$GRID", grid),
            ("$ROW", row),
            ("$GK", gk),
            ("$RK", rk),
            ("$RY", ry.as_str()),
            ("$RX", rx.as_str()),
            ("$LIMIT", limit.as_str()),
            ("$SKIP", skip),
            ("$POST", plan.scalar.as_str()),
        ],
    )
}

pub(super) fn byte_helper(
    plan: &Plan,
    name: &str,
    grid: &str,
    row: &str,
    gk: &str,
    rk: &str,
) -> String {
    let center = if plan.excludes_center {
        ""
    } else {
        " + center"
    };
    super::templates::fill(
        BYTE_REPEAT,
        &[
            ("$NAME", name),
            ("$GRID", grid),
            ("$ROW", row),
            ("$GK", gk),
            ("$RK", rk),
            ("$CENTER", center),
            ("$POST", &plan.scalar),
        ],
    )
}

// Return -1/0/1 through verdict for no scan/ordinary invalid/ordinary valid;
// only one fallback iteration may consume it. The initial classifier keeps
// the same rectangle and signed-sum bounds as stencil_ok.
const BYTE_REPEAT: &str = r#"
static bool byte_stencil_$NAME($GRID *owner, int64_t steps, int *verdict,
                              int64_t *checked_h, int64_t *checked_w) {
    $GRID grid = *owner;
    if (steps <= 1 || !grid || grid->rc != 1) return false;
    int64_t hs = len_$GK(grid);
    if (hs <= 0 || hs > INT64_MAX - 2) return false;
    int64_t ws = len_$RK(grid->data[0]);
    if (ws < 64 || ws > INT64_MAX - 3) return false;
    if ((uintmax_t)(ws + 2) > SIZE_MAX / sizeof(int64_t)) return false;
    if ((uintmax_t)hs > SIZE_MAX - 2 || (uintmax_t)ws > SIZE_MAX - 2) return false;
    size_t h = (size_t)hs, w = (size_t)ws, stride = w + 2;
    if (h + 2 > SIZE_MAX / stride || h + 2 > (uintmax_t)PTRDIFF_MAX / stride) return false;

    *verdict = 0;
    *checked_h = hs;
    *checked_w = ws;
    const int64_t bound = INT64_MAX / 9;
    uint64_t bits = 0;
    bool unique = true;
    for (size_t y = 0; y < h; ++y) {
        $ROW row = grid->data[y];
        if (len_$RK(row) != ws) return false;
        unique = unique && row->rc == 1;
        for (size_t x = 0; x < w; ++x) {
            int64_t cell = row->data[x];
            if (cell < -bound || cell > bound) return false;
            bits |= (uint64_t)cell;
        }
    }
    *verdict = 1;
    if (!unique || bits > 1) return false;

    size_t count = (h + 2) * stride;
    unsigned char *cur = (unsigned char *)rt_calloc(count, 1);
    unsigned char *next = (unsigned char *)rt_calloc(count, 1);
    for (size_t y = 0; y < h; ++y) {
        unsigned char *row = cur + (y + 1) * stride + 1;
        for (size_t x = 0; x < w; ++x) row[x] = (unsigned char)grid->data[y]->data[x];
    }
    release_$GK(grid);
    *owner = NULL;
    for (int64_t k = 0; k < steps; ++k) {
        for (size_t y = 1; y <= h; ++y) {
            const unsigned char *up = cur + (y - 1) * stride;
            const unsigned char *mid = up + stride, *down = mid + stride;
            unsigned char *out = next + y * stride;
            for (size_t x = 1; x <= w; ++x) {
                int64_t center = mid[x];
                (void)center;
                int64_t sum = up[x-1] + up[x] + up[x+1] + mid[x-1] + mid[x+1]
                              + down[x-1] + down[x] + down[x+1]$CENTER;
                out[x] = (unsigned char)($POST);
            }
        }
        unsigned char *swap = cur;
        cur = next;
        next = swap;
    }
    rt_free(next);
    $GRID out = alloc_$GK(hs);
    for (size_t y = 0; y < h; ++y) {
        $ROW row = alloc_$RK(ws);
        const unsigned char *bytes = cur + (y + 1) * stride + 1;
        for (size_t x = 0; x < w; ++x) row->data[x] = bytes[x];
        row->len = ws;
        out->data[out->len++] = row;
    }
    rt_free(cur);
    *owner = out;
    return true;
}
"#;

const C_HELPERS: &str = r#"
static bool stencil_ok_$NAME($GRID grid, int64_t *h, int64_t *w) {
    int64_t rows = len_$GK(grid);
    if (rows <= 0 || rows > INT64_MAX - $RY - 1) return false;
    int64_t cols = len_$RK(grid->data[0]);
    if (cols <= 0 || cols > INT64_MAX - 2 * $RX - 1) return false;
    if ((uintmax_t)(cols + 2 * $RX) > SIZE_MAX / sizeof(int64_t)) return false;
    const int64_t bound = INT64_MAX / $LIMIT;
    for (int64_t y = 0; y < rows; ++y) {
        $ROW row = grid->data[y];
        if (len_$RK(row) != cols) return false;
        for (int64_t x = 0; x < cols; ++x)
            if (row->data[x] < -bound || row->data[x] > bound) return false;
    }
    *h = rows; *w = cols;
    return true;
}
static $GRID stencil_run_$NAME($GRID grid, int64_t h, int64_t w) {
    int64_t *tmp = (int64_t *)rt_calloc((size_t)(w + 2 * $RX), sizeof *tmp);
    int64_t *v = tmp + $RX;
    for (int64_t y = 0; y <= $RY && y < h; ++y) {
        const int64_t *enter = grid->data[y]->data;
        for (int64_t x = 0; x < w; ++x) v[x] += enter[x];
    }
    $GRID out = alloc_$GK(h);
    for (int64_t y = 0; y < h; ++y) {
        $ROW row = alloc_$RK(w);
        const int64_t *src = grid->data[y]->data;
        for (int64_t x = 0; x < w; ++x) {
            int64_t sum = 0;
            for (int64_t dx = -$RX; dx <= $RX; ++dx) sum += v[x + dx];
            int64_t center = src[x];
            (void)center;
            $SKIP
            row->data[x] = $POST;
        }
        row->len = w;
        out->data[out->len++] = row;
        const int64_t *leave = y >= $RY ? grid->data[y - $RY]->data : NULL;
        const int64_t *enter = y + $RY + 1 < h ? grid->data[y + $RY + 1]->data : NULL;
        if (leave && enter) {
            for (int64_t x = 0; x < w; ++x) v[x] = (v[x] - leave[x]) + enter[x];
        } else if (leave) {
            for (int64_t x = 0; x < w; ++x) v[x] -= leave[x];
        } else if (enter) {
            for (int64_t x = 0; x < w; ++x) v[x] += enter[x];
        }
    }
    rt_free(tmp);
    return out;
}
"#;
