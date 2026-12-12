//! Type rules for builtin functions. Builtins are called as functions or methods
//! (`len(xs)` == `xs.len`); the receiver is simply the first argument.

use crate::ast::Expr;
use crate::check::{Checker, Cx};
use crate::diag::{Diag, Result, Span};
use crate::tir::{Builtin, Builtin as B, FnId, TExpr, TExprKind, TPlace};
use crate::types::{Num, Ty, TyKind};

pub const MUTATING: &[&str] = &[
    "push", "pop", "insert", "add", "remove", "heappush", "heappop",
];

pub const BUILTIN_NAMES: &[&str] = &[
    "print",
    "len",
    "push",
    "pop",
    "insert",
    "add",
    "remove",
    "heappush",
    "heappop",
    "sum",
    "min",
    "max",
    "sort",
    "rev",
    "map",
    "filter",
    "fold",
    "any",
    "all",
    "count",
    "find",
    "group",
    "freq",
    "uniq",
    "flat",
    "transpose",
    "enumerate",
    "zip",
    "join",
    "range",
    "set",
    "abs",
    "sqrt",
    "floor",
    "ceil",
    "round",
    "sin",
    "cos",
    "tan",
    "atan2",
    "exp",
    "log",
    "pi",
    "int",
    "float",
    "str",
    "ord",
    "chr",
    "stdin",
    "args",
    "read",
    "write",
    "exit",
    "panic",
    "split",
    "lines",
    "words",
    "trim",
    "upper",
    "lower",
    "replace",
    "starts",
    "ends",
    "chars",
    "isdigit",
    "isalpha",
    "isalnum",
    "isspace",
    "isupper",
    "islower",
    "get",
    "keys",
    "values",
    "items",
];

/// What Thorn calls the things an author who knows Python is likely to reach for.
pub(crate) fn python_alias(name: &str, v1: bool) -> Option<String> {
    if v1 {
        // the spellings of results in other languages
        let thorn = match name {
            "unwrap" | "expect" | "get_or_throw" => "`x?`, which passes the error up, or `x??d`, which falls back to `d`",
            "unwrap_or" | "unwrap_or_default" | "unwrap_or_else" | "or_else" | "getOrElse" => "`x??d`",
            "is_ok" | "is_err" | "is_some" | "is_none" => "a `match` with `Ok(v)` and `Err(e)` arms, or `x??d`",
            "Some" => "`Ok(v)` in a function that returns a result, `T!str`; `m[k]` and `xs[i]` already fail as results under `?`, `??` and `match`",
            "wrapping_add" => "`a+%b`",
            "wrapping_sub" => "`a-%b`",
            "wrapping_mul" => "`a*%b`",
            "wrapping_shl" => "`a<<%n`",
            "checked_add" | "checked_sub" | "checked_mul" => {
                "plain `+` `-` `*`, which already stop the program on overflow (`+%` `-%` `*%` wrap)"
            }
            "into" | "try_into" | "from" => "a conversion: `int(x)`, `u8(x)`, `float(x)`",
            _ => "",
        };
        if !thorn.is_empty() {
            return Some(format!("Thorn writes this as {thorn}"));
        }
    }
    let thorn = match name {
        "append" => "`xs.push(x)`",
        "extend" => "`xs+=ys`",
        "sorted" => "`xs.sort` (or `xs.sort{key}`)",
        "reversed" | "reverse" => "`xs.rev` (it returns a new list)",
        "strip" | "lstrip" | "rstrip" => "`s.trim`",
        "startswith" => "`s.starts(p)`",
        "endswith" => "`s.ends(p)`",
        "splitlines" | "readlines" => "`s.lines`",
        "length" | "size" | "count_of" => "`len(x)` or `x.len`",
        "index" => "`xs.find(x)` (returns -1 when absent)",
        "discard" => "`st.remove(x)` (missing elements are ignored)",
        "Counter" | "counter" => "`xs.freq`",
        "defaultdict" => "a plain map: `m[k]+=1` and `m[k].push(x)` start from empty",
        "reduce" => "`xs.fold(init){acc,x->...}`",
        "input" => "`stdin` (all input) or `stdin.lines`",
        "isinstance" | "type" => "match on an enum: `match v: A(x):... B:...`",
        "format" => "interpolation: \"{x:.2f}\"",
        "dict" => "a map literal `{}` or `{k:v}`",
        "list" => "a list literal `[]`, or `s.chars`, `m.keys`, `range(n)`",
        "tuple" => "a tuple literal `(a,b)`",
        "math" => "the math functions directly: `sqrt(x)`, `floor(x)`, `pi`",
        "heapq" | "heapify" => "`h.heappush(x)` and `h.heappop` on a list",
        "None" | "null" | "nil" | "Some" => {
            "an enum with an empty variant: `type Opt=Some(v)|Nothing`"
        }
        "True" | "False" => "`true` / `false`",
        "and" | "or" | "not" => "`&&`, `||` and `!`",
        _ => return None,
    };
    Some(format!("Thorn writes this as {thorn}"))
}

impl<'p> Checker<'p> {
    /// Check a builtin call from the AST. Returns None when `name` is not a builtin.
    pub(crate) fn builtin_call(
        &mut self,
        cx: &mut Cx,
        name: &str,
        recv: Option<&'p Expr>,
        args: &'p [Expr],
        span: Span,
    ) -> Result<Option<TExpr>> {
        if MUTATING.contains(&name) {
            let (target, rest) = match recv {
                Some(r) => (r, args),
                None if !args.is_empty() => (&args[0], &args[1..]),
                None => {
                    return Err(Diag::new(
                        span,
                        format!("`{name}` needs a list, map or set to change"),
                    ))
                }
            };
            if !is_place_expr(target) {
                return Err(Diag::new(
                    target.span,
                    format!("`{name}` changes a value in place, so it needs a variable, field or element"),
                )
                .help("store the value in a variable first: `xs=f();xs.push(x)`"));
            }
            let place = self.place(cx, target)?;
            let rest = self.args(cx, rest)?;
            return self.builtin_mut(cx, name, place, rest, span).map(Some);
        }
        if !BUILTIN_NAMES.contains(&name) && self.conv_target(name).is_none() {
            return Ok(None);
        }
        let mut all = Vec::new();
        if let Some(r) = recv {
            all.push(self.expr(cx, r)?);
        }
        all.extend(self.args(cx, args)?);
        self.builtin_typed(cx, name, all, span)
    }

    fn arity(&self, name: &str, args: &[TExpr], lo: usize, hi: usize, span: Span) -> Result<()> {
        if args.len() < lo || args.len() > hi {
            let want = if lo == hi {
                format!("{lo}")
            } else {
                format!("{lo} to {hi}")
            };
            return Err(Diag::new(
                span,
                format!("`{name}` takes {want} argument(s) but got {}", args.len()),
            ));
        }
        Ok(())
    }

    /// True (and the pass marked incomplete) when `t` is still an unknown type in a soft pass,
    /// so a check that depends on it must wait for a later pass.
    fn deferred(&mut self, cx: &mut Cx, t: Ty) -> bool {
        let t = self.t.shallow(t);
        if cx.soft && self.t.unbound_var(t).is_some() && !self.t.is_numeric_var(t) {
            cx.incomplete = true;
            return true;
        }
        false
    }

    /// An exact function or (v1) a function value.
    fn is_closure(&self, t: Ty) -> bool {
        matches!(
            self.t.kind(self.t.shallow(t)),
            TyKind::Closure(_) | TyKind::Fn(..)
        )
    }

    /// Instantiate a lambda argument for the given parameter types; returns (instance, result type).
    fn lambda(
        &mut self,
        cx: &mut Cx,
        f: &TExpr,
        params: &[Ty],
        name: &str,
    ) -> Result<Option<(FnId, Ty)>> {
        if !self.is_closure(f.ty) {
            if self.deferred(cx, f.ty) {
                return Ok(None);
            }
            return Err(Diag::new(
                f.span,
                format!("`{name}` expects a lambda here, e.g. `{name}{{_*2}}`"),
            ));
        }
        if let Some((ps, _)) = self.t.fn_parts(f.ty) {
            // a function value: the builtin calls it through an adapter instance
            if ps.len() != params.len() {
                return Err(Diag::new(
                    f.span,
                    format!(
                        "`{name}` calls this function with {} argument(s), but {} takes {}",
                        params.len(),
                        self.t.display(f.ty),
                        ps.len()
                    ),
                ));
            }
            for (&p, &want) in ps.iter().zip(params) {
                self.unify_at(p, want, f.span, &format!("argument of `{name}`"))?;
            }
            let (fid, ret) = self.fn_adapter(f.ty);
            return Ok(self.need(cx, ret, f.span)?.map(|r| (fid, r)));
        }
        let mut tys = Vec::new();
        for &p in params {
            match self.need_known(cx, p, f.span)? {
                Some(t) => tys.push(t),
                None => return Ok(None),
            }
        }
        let (fid, ret) = self.call_closure(f.ty, &tys, f.span)?;
        match self.need(cx, ret, f.span)? {
            Some(r) => Ok(Some((fid, r))),
            None => Ok(None),
        }
    }

    fn is_num(&self, t: Ty) -> bool {
        let s = self.t.shallow(t);
        self.t.num_info(s).is_some() || self.t.is_numeric_var(s)
    }

    /// v1: the number type that a conversion function such as `u8(x)` produces.
    fn conv_target(&mut self, name: &str) -> Option<Ty> {
        if !self.v1 {
            return None;
        }
        Some(match name {
            "i64" => Ty::INT,
            "f64" => Ty::FLOAT,
            _ => self.t.mk(TyKind::Num(Num::from_name(name)?)),
        })
    }

    /// `T(x)` and `T(s,base)` for a number type `T` (v1): converts a number, a bool or a string.
    /// A conversion that can lose the value is checked: a runtime error, or an error value under
    /// `?` and `??`. A literal simply takes the type: `u8(255)`.
    fn convert_call(
        &mut self,
        cx: &mut Cx,
        name: &str,
        to: Ty,
        mut a: Vec<TExpr>,
        span: Span,
    ) -> Result<Option<TExpr>> {
        self.arity(name, &a, 1, 2, span)?;
        let base = (a.len() == 2).then(|| a.pop().expect("two arguments"));
        let x = a.pop().expect("one argument");
        let to_int = self.t.num_info(to).is_some_and(|i| !i.float);
        if let Some(b) = &base {
            if !to_int {
                return Err(Diag::new(b.span, format!("`{name}` takes no base")));
            }
            self.unify_at(Ty::STR, x.ty, x.span, &format!("argument of `{name}`"))?;
            self.unify_at(Ty::INT, b.ty, b.span, "the base")?;
        }
        let literal = matches!(x.kind, TExprKind::Int(_) | TExprKind::Float(_));
        if literal && (to_int != self.t.is_float_var(x.ty) || !to_int) {
            // a literal written here takes the type it is converted to (and is range-checked)
            if self.t.unify(x.ty, to).is_ok() {
                if let TExprKind::Int(n) = x.kind {
                    crate::check::lit_fits(&self.t, n, to, x.span)?;
                }
                return Ok(Some(x));
            }
        }
        let Some(from) = self.need(cx, x.ty, x.span)? else {
            return Ok(Some(self.unknown(span)));
        };
        let ok = self.t.num_info(from).is_some() || from == Ty::BOOL || from == Ty::STR;
        if !ok {
            return Err(Diag::new(
                x.span,
                format!("cannot convert {} to {name}", self.t.display(from)),
            ));
        }
        Ok(Some(TExpr {
            ty: to,
            span,
            kind: TExprKind::Convert(Box::new(x), base.map(Box::new)),
        }))
    }

    fn list_elem(&mut self, cx: &mut Cx, t: Ty, span: Span, name: &str) -> Result<Option<Ty>> {
        let Some(t) = self.need(cx, t, span)? else {
            return Ok(None);
        };
        match self.t.kind(t) {
            TyKind::List(e) => Ok(Some(*e)),
            _ => Err(Diag::new(
                span,
                format!("`{name}` needs a list, not {}", self.t.display(t)),
            )),
        }
    }

    /// Check a builtin call whose arguments are already checked.
    #[allow(clippy::needless_range_loop)] // the checking macros take argument indices
    pub(crate) fn builtin_typed(
        &mut self,
        cx: &mut Cx,
        name: &str,
        mut a: Vec<TExpr>,
        span: Span,
    ) -> Result<Option<TExpr>> {
        if let Some(to) = self.conv_target(name) {
            return self.convert_call(cx, name, to, a, span);
        }
        macro_rules! done {
            ($b:expr, $ty:expr) => {{
                let ty = $ty;
                return Ok(Some(TExpr {
                    ty,
                    span,
                    kind: TExprKind::Builtin($b, a),
                }));
            }};
        }
        macro_rules! elem {
            ($i:expr) => {
                match self.list_elem(cx, a[$i].ty, a[$i].span, name)? {
                    Some(e) => e,
                    None => return Ok(Some(self.unknown(span))),
                }
            };
        }
        macro_rules! lam {
            ($f:expr, $params:expr) => {
                match self.lambda(cx, &a[$f], $params, name)? {
                    Some(x) => x,
                    None => return Ok(Some(self.unknown(span))),
                }
            };
        }
        macro_rules! deep {
            ($t:expr) => {
                match self.need_deep(cx, $t, span)? {
                    Some(t) => t,
                    None => return Ok(Some(self.unknown(span))),
                }
            };
        }
        macro_rules! want {
            ($i:expr, $ty:expr) => {{
                let (ty, sp) = (a[$i].ty, a[$i].span);
                self.unify_at($ty, ty, sp, &format!("argument of `{}`", name))?;
            }};
        }
        let k0 = match a.first() {
            Some(x) => {
                let t = match self.need(cx, x.ty, x.span)? {
                    Some(t) => t,
                    None => return Ok(Some(self.unknown(span))),
                };
                Some(self.t.kind(t).clone())
            }
            None => None,
        };
        let n = a.len();
        use crate::tir::TaskOp;
        match name {
            "std.tasks._map" | "std.http._serve" => {
                self.arity(name, &a, 5, 5, span)?;
                let map = name == "std.tasks._map";
                let output = if map { self.t.list(Ty::STR) } else { Ty::STR };
                want!(0, if map { output } else { Ty::INT });
                for i in 1..4 {
                    want!(i, Ty::INT);
                }
                let (f, ret) = lam!(4, &[Ty::STR]);
                let expected = if matches!(self.t.kind(self.t.shallow(ret)), TyKind::Result(..)) {
                    self.t.result(Ty::STR, Ty::STR)
                } else {
                    Ty::STR
                };
                self.unify_at(expected, ret, a[4].span, "a worker returns str or str!str")?;
                let op = if map {
                    TaskOp::Map(f)
                } else {
                    TaskOp::Serve(f)
                };
                done!(B::Task(op), self.t.result(output, Ty::STR))
            }
            "std.tasks._cancelled"
            | "std.tasks._cancel"
            | "std.tasks._drain"
            | "std.tasks._worker"
            | "std.tasks._wait" => {
                let op = match name {
                    "std.tasks._cancelled" => TaskOp::Cancelled,
                    "std.tasks._cancel" => TaskOp::Cancel,
                    "std.tasks._drain" => TaskOp::Drain,
                    "std.tasks._worker" => TaskOp::Worker,
                    _ => TaskOp::Wait,
                };
                let count = usize::from(op == TaskOp::Wait);
                self.arity(name, &a, count, count, span)?;
                if count == 1 {
                    want!(0, Ty::INT);
                }
                done!(
                    B::Task(op),
                    if op == TaskOp::Worker {
                        Ty::INT
                    } else {
                        Ty::BOOL
                    }
                )
            }
            "print" => {
                for x in &a {
                    if !self.printable(x.ty) {
                        return Err(Diag::new(
                            x.span,
                            format!("{} cannot be printed", self.t.display(x.ty)),
                        ));
                    }
                    let sp = x.span;
                    if self.need_deep(cx, x.ty, sp)?.is_none() {
                        return Ok(Some(self.unknown(span)));
                    }
                }
                done!(B::Print, Ty::UNIT)
            }
            "stdin" | "args" | "pi" => {
                self.arity(name, &a, 0, 0, span)?;
                match name {
                    "stdin" => done!(B::Stdin, Ty::STR),
                    "args" => done!(B::Args, self.t.list(Ty::STR)),
                    _ => done!(B::Pi, Ty::FLOAT),
                }
            }
            "len" => {
                self.arity(name, &a, 1, 1, span)?;
                match k0.unwrap() {
                    TyKind::Str | TyKind::List(_) | TyKind::Map(..) | TyKind::Set(_) => {
                        done!(B::Len, Ty::INT)
                    }
                    _ => Err(Diag::new(
                        span,
                        format!(
                            "`len` needs a string, list, map or set, not {}",
                            self.t.display(a[0].ty)
                        ),
                    )),
                }
            }
            "sum" => {
                self.arity(name, &a, 1, 2, span)?;
                let e = elem!(0);
                if self.deferred(cx, e) {
                    return Ok(Some(self.unknown(span)));
                }
                if n == 1 {
                    if !self.is_num(e) {
                        return Err(Diag::new(
                            span,
                            format!("`sum` needs numbers, not {}", self.t.display(e)),
                        ));
                    }
                    let e = deep!(e);
                    let e = self.accumulator(e);
                    done!(B::Sum, e)
                }
                let (f, r) = lam!(1, &[e]);
                if !self.is_num(r) {
                    return Err(Diag::new(
                        a[1].span,
                        "the lambda given to `sum` must return a number",
                    ));
                }
                let r = self.accumulator(r);
                done!(B::SumBy(f), r)
            }
            "min" | "max" => {
                self.arity(name, &a, 1, 2, span)?;
                let is_list = matches!(k0, Some(TyKind::List(_)));
                if n == 2 && !is_list {
                    let y = a.pop().unwrap();
                    let x = a.pop().unwrap();
                    let (x, y) = self.promote(x, y, span, &format!("`{name}`"))?;
                    let ty = deep!(x.ty);
                    if !self.t.supports_ord(ty) {
                        return Err(Diag::new(
                            span,
                            format!("{} values cannot be compared", self.t.display(ty)),
                        ));
                    }
                    a = vec![x, y];
                    done!(if name == "min" { B::Min2 } else { B::Max2 }, ty)
                }
                let e = elem!(0);
                let e = deep!(e);
                if n == 1 {
                    if !self.t.supports_ord(e) {
                        return Err(Diag::new(
                            span,
                            format!("{} values cannot be compared", self.t.display(e)),
                        ));
                    }
                    done!(if name == "min" { B::MinOf } else { B::MaxOf }, e)
                }
                let (f, r) = lam!(1, &[e]);
                let r = deep!(r);
                if !self.t.supports_ord(r) {
                    return Err(self.lambda_result_help(
                        Diag::new(
                            a[1].span,
                            format!("the key {} cannot be compared", self.t.display(r)),
                        ),
                        r,
                    ));
                }
                done!(
                    if name == "min" {
                        B::MinBy(f)
                    } else {
                        B::MaxBy(f)
                    },
                    e
                )
            }
            "sort" => {
                self.arity(name, &a, 1, 2, span)?;
                let e = elem!(0);
                let e = deep!(e);
                let lt = self.t.list(e);
                if n == 1 {
                    if !self.t.supports_ord(e) {
                        return Err(Diag::new(
                            span,
                            format!(
                                "{} values cannot be sorted without a key",
                                self.t.display(e)
                            ),
                        )
                        .help("give a key: `xs.sort{_.name}`"));
                    }
                    done!(B::Sort, lt)
                }
                let (f, r) = lam!(1, &[e]);
                let r = deep!(r);
                if !self.t.supports_ord(r) {
                    return Err(self.lambda_result_help(
                        Diag::new(
                            a[1].span,
                            format!("the sort key {} cannot be compared", self.t.display(r)),
                        ),
                        r,
                    ));
                }
                done!(B::SortBy(f), lt)
            }
            "rev" => {
                self.arity(name, &a, 1, 1, span)?;
                match k0.unwrap() {
                    TyKind::Str => done!(B::Rev, Ty::STR),
                    TyKind::List(e) => {
                        let ty = self.t.list(e);
                        done!(B::Rev, ty)
                    }
                    _ => Err(Diag::new(span, "`rev` needs a list or a string")),
                }
            }
            "map" | "filter" | "any" | "all" | "group" => {
                self.arity(name, &a, 2, 2, span)?;
                let e = elem!(0);
                let (f, r) = lam!(1, &[e]);
                match name {
                    "map" => {
                        let r = deep!(r);
                        if matches!(self.t.kind(r), TyKind::Unit | TyKind::Never) {
                            return Err(Diag::new(
                                a[1].span,
                                "the lambda given to `map` must return a value",
                            ));
                        }
                        let ty = self.t.list(r);
                        done!(B::MapF(f), ty)
                    }
                    "filter" | "any" | "all" => {
                        self.cond_ret(r, &a[1])?;
                        match name {
                            "filter" => {
                                let ty = self.t.list(e);
                                done!(B::Filter(f), ty)
                            }
                            "any" => done!(B::Any(f), Ty::BOOL),
                            _ => done!(B::All(f), Ty::BOOL),
                        }
                    }
                    _ => {
                        let r = deep!(r);
                        if !self.t.supports_hash(r) {
                            return Err(Diag::new(
                                a[1].span,
                                format!("{} cannot be a group key", self.t.display(r)),
                            ));
                        }
                        let lt = self.t.list(e);
                        let ty = self.t.map(r, lt);
                        done!(B::GroupBy(f), ty)
                    }
                }
            }
            "fold" => {
                self.arity(name, &a, 3, 3, span)?;
                let e = elem!(0);
                let init_ty = a[1].ty;
                let (f, r) = lam!(2, &[init_ty, e]);
                if self.t.shallow(r) == Ty::FLOAT && self.t.shallow(init_ty) != Ty::FLOAT {
                    return Err(Diag::new(
                        a[1].span,
                        "the fold starts with an int but the lambda returns a float",
                    )
                    .help("start from a float, e.g. `fold(0.0)`"));
                }
                self.unify_at(init_ty, r, a[2].span, "fold accumulator")?;
                let ty = deep!(init_ty);
                done!(B::Fold(f), ty)
            }
            "count" | "find" => {
                self.arity(name, &a, 2, 2, span)?;
                if matches!(k0, Some(TyKind::Str)) {
                    want!(1, Ty::STR);
                    done!(
                        if name == "count" {
                            B::StrCount
                        } else {
                            B::StrFind
                        },
                        Ty::INT
                    )
                }
                let e = elem!(0);
                if self.deferred(cx, a[1].ty) {
                    return Ok(Some(self.unknown(span)));
                }
                if self.is_closure(a[1].ty) {
                    let (f, r) = lam!(1, &[e]);
                    self.cond_ret(r, &a[1])?;
                    done!(
                        if name == "count" {
                            B::CountBy(f)
                        } else {
                            B::FindBy(f)
                        },
                        Ty::INT
                    )
                }
                let x = a.pop().unwrap();
                let x = self.coerce(e, x, name)?;
                a.push(x);
                let e = deep!(e);
                if !self.t.supports_eq(e) {
                    return Err(Diag::new(
                        span,
                        format!("{} values cannot be compared", self.t.display(e)),
                    ));
                }
                done!(if name == "count" { B::Count } else { B::Find }, Ty::INT)
            }
            "freq" | "uniq" => {
                self.arity(name, &a, 1, 1, span)?;
                let e = if matches!(k0, Some(TyKind::Str)) && name == "freq" {
                    Ty::STR
                } else {
                    elem!(0)
                };
                let e = deep!(e);
                if !self.t.supports_hash(e) {
                    return Err(Diag::new(
                        span,
                        format!(
                            "{} values cannot be counted or deduplicated",
                            self.t.display(e)
                        ),
                    ));
                }
                if name == "freq" {
                    let ty = self.t.map(e, Ty::INT);
                    done!(B::Freq, ty)
                }
                let ty = self.t.list(e);
                done!(B::Uniq, ty)
            }
            "flat" => {
                self.arity(name, &a, 1, 1, span)?;
                let e = elem!(0);
                let e = deep!(e);
                match self.t.kind(e) {
                    TyKind::List(_) => done!(B::Flat, e),
                    _ => Err(Diag::new(span, "`flat` needs a list of lists")),
                }
            }
            "transpose" => {
                self.arity(name, &a, 1, 1, span)?;
                let e = elem!(0);
                let e = deep!(e);
                match self.t.kind(e) {
                    TyKind::List(_) => done!(B::Transpose, a[0].ty),
                    _ => Err(Diag::new(span, "`transpose` needs a list of lists")),
                }
            }
            "enumerate" => {
                self.arity(name, &a, 1, 1, span)?;
                let e = elem!(0);
                let tup = self.t.tuple(vec![Ty::INT, e]);
                let ty = self.t.list(tup);
                done!(B::Enumerate, ty)
            }
            "zip" => {
                self.arity(name, &a, 2, 2, span)?;
                let x = elem!(0);
                let y = elem!(1);
                let tup = self.t.tuple(vec![x, y]);
                let ty = self.t.list(tup);
                done!(B::Zip, ty)
            }
            "join" => {
                self.arity(name, &a, 1, 2, span)?;
                let e = elem!(0);
                let e = deep!(e);
                if !self.printable(e) {
                    return Err(Diag::new(
                        span,
                        format!("{} cannot be joined into text", self.t.display(e)),
                    ));
                }
                if n == 2 {
                    want!(1, Ty::STR);
                }
                done!(B::Join, Ty::STR)
            }
            "range" => {
                self.arity(name, &a, 1, 3, span)?;
                a = a
                    .into_iter()
                    .map(|x| self.int_operand(x, "argument of `range`"))
                    .collect::<Result<_>>()?;
                let ty = self.t.list(Ty::INT);
                done!(B::Range, ty)
            }
            "set" => {
                self.arity(name, &a, 0, 1, span)?;
                if n == 0 {
                    let v = self.t.fresh_var(false);
                    let ty = self.t.set(v);
                    done!(B::SetNew, ty)
                }
                let e = elem!(0);
                // v1: literal numbers keep their type open, as in a list, so a parameter's
                // declared type can still give them one; every number type can be in a set
                let e = if self.v1 && self.t.is_numeric_var(e) {
                    e
                } else {
                    deep!(e)
                };
                if !self.t.supports_hash(e) {
                    return Err(Diag::new(
                        span,
                        format!("{} values cannot be in a set", self.t.display(e)),
                    ));
                }
                let ty = self.t.set(e);
                done!(B::SetFrom, ty)
            }
            "abs" => {
                self.arity(name, &a, 1, 1, span)?;
                self.num_arg(&a[0], name)?;
                let ty = a[0].ty;
                done!(B::Abs, ty)
            }
            "sqrt" | "sin" | "cos" | "tan" | "exp" | "log" | "atan2" => {
                self.arity(
                    name,
                    &a,
                    if name == "atan2" { 2 } else { 1 },
                    if name == "atan2" { 2 } else { 1 },
                    span,
                )?;
                for i in 0..n {
                    self.num_arg(&a[i], name)?;
                    let x = std::mem::replace(
                        &mut a[i],
                        TExpr {
                            ty: Ty::UNIT,
                            span,
                            kind: TExprKind::Unit,
                        },
                    );
                    a[i] = self.promote_float(x);
                }
                // v1: an f32 (or a float literal that may become one) gives that type back
                let rty = if self.v1 && self.is_float(a[0].ty) {
                    if n == 2 {
                        let y = a.pop().expect("two arguments");
                        let x = a.pop().expect("two arguments");
                        let (x, y) = self.promote(x, y, span, &format!("`{name}`"))?;
                        a = vec![x, y];
                    }
                    a[0].ty
                } else {
                    Ty::FLOAT
                };
                let b = match name {
                    "sqrt" => B::Sqrt,
                    "sin" => B::Sin,
                    "cos" => B::Cos,
                    "tan" => B::Tan,
                    "exp" => B::Exp,
                    "log" => B::Log,
                    _ => B::Atan2,
                };
                done!(b, rty)
            }
            "floor" | "ceil" | "round" => {
                self.arity(name, &a, 1, 1, span)?;
                self.num_arg(&a[0], name)?;
                let x = a.pop().unwrap();
                a.push(self.promote_float(x));
                done!(
                    match name {
                        "floor" => B::Floor,
                        "ceil" => B::Ceil,
                        _ => B::Round,
                    },
                    Ty::INT
                )
            }
            "int" => {
                self.arity(name, &a, 1, 2, span)?;
                match k0.unwrap() {
                    TyKind::Str if n == 2 => {
                        want!(1, Ty::INT);
                        done!(B::ParseIntBase, Ty::INT)
                    }
                    TyKind::Str | TyKind::Float | TyKind::Int | TyKind::Bool if n == 1 => {
                        done!(B::ToInt, Ty::INT)
                    }
                    TyKind::Num(_) if n == 1 => self.convert_call(cx, name, Ty::INT, a, span),
                    _ => Err(Diag::new(
                        span,
                        format!("cannot convert {} to int", self.t.display(a[0].ty)),
                    )),
                }
            }
            "float" => {
                self.arity(name, &a, 1, 1, span)?;
                match k0.unwrap() {
                    TyKind::Str | TyKind::Float | TyKind::Int => done!(B::ToFloatB, Ty::FLOAT),
                    TyKind::Num(_) => self.convert_call(cx, name, Ty::FLOAT, a, span),
                    _ => Err(Diag::new(
                        span,
                        format!("cannot convert {} to float", self.t.display(a[0].ty)),
                    )),
                }
            }
            "str" => {
                self.arity(name, &a, 1, 1, span)?;
                if !self.printable(a[0].ty) {
                    return Err(Diag::new(
                        span,
                        format!("{} cannot be converted to text", self.t.display(a[0].ty)),
                    ));
                }
                deep!(a[0].ty);
                done!(B::ToStr, Ty::STR)
            }
            "ord" => {
                self.arity(name, &a, 1, 1, span)?;
                want!(0, Ty::STR);
                done!(B::Ord, Ty::INT)
            }
            "chr" => {
                self.arity(name, &a, 1, 1, span)?;
                a = vec![self.int_operand(a.pop().expect("one argument"), "argument of `chr`")?];
                done!(B::Chr, Ty::STR)
            }
            "read" => {
                self.arity(name, &a, 1, 1, span)?;
                want!(0, Ty::STR);
                done!(B::ReadFile, Ty::STR)
            }
            "write" => {
                self.arity(name, &a, 2, 2, span)?;
                want!(0, Ty::STR);
                want!(1, Ty::STR);
                done!(B::WriteFile, Ty::UNIT)
            }
            "exit" => {
                self.arity(name, &a, 1, 1, span)?;
                want!(0, Ty::INT);
                done!(B::Exit, Ty::NEVER)
            }
            "panic" => {
                self.arity(name, &a, 1, 1, span)?;
                want!(0, Ty::STR);
                done!(B::Panic, Ty::NEVER)
            }
            "split" => {
                self.arity(name, &a, 1, 2, span)?;
                want!(0, Ty::STR);
                let ty = self.t.list(Ty::STR);
                if n == 2 {
                    want!(1, Ty::STR);
                    done!(B::SplitSep, ty)
                }
                done!(B::Split, ty)
            }
            "lines" | "words" | "chars" => {
                self.arity(name, &a, 1, 1, span)?;
                want!(0, Ty::STR);
                let ty = self.t.list(Ty::STR);
                done!(
                    match name {
                        "lines" => B::Lines,
                        "words" => B::Words,
                        _ => B::Chars,
                    },
                    ty
                )
            }
            "trim" | "upper" | "lower" => {
                self.arity(name, &a, 1, 1, span)?;
                want!(0, Ty::STR);
                done!(
                    match name {
                        "trim" => B::Trim,
                        "upper" => B::Upper,
                        _ => B::Lower,
                    },
                    Ty::STR
                )
            }
            "replace" => {
                self.arity(name, &a, 3, 3, span)?;
                for i in 0..3 {
                    want!(i, Ty::STR);
                }
                done!(B::Replace, Ty::STR)
            }
            "starts" | "ends" => {
                self.arity(name, &a, 2, 2, span)?;
                want!(0, Ty::STR);
                want!(1, Ty::STR);
                done!(if name == "starts" { B::Starts } else { B::Ends }, Ty::BOOL)
            }
            "isdigit" | "isalpha" | "isalnum" | "isspace" | "isupper" | "islower" => {
                self.arity(name, &a, 1, 1, span)?;
                want!(0, Ty::STR);
                let b = match name {
                    "isdigit" => B::IsDigit,
                    "isalpha" => B::IsAlpha,
                    "isalnum" => B::IsAlnum,
                    "isspace" => B::IsSpace,
                    "isupper" => B::IsUpper,
                    _ => B::IsLower,
                };
                done!(b, Ty::BOOL)
            }
            "get" => {
                self.arity(name, &a, 3, 3, span)?;
                let Some(TyKind::Map(k, v)) = k0 else {
                    return Err(Diag::new(span, "`get` needs a map: `m.get(key,default)`"));
                };
                let d = a.pop().unwrap();
                let key = a.pop().unwrap();
                let key = self.coerce(k, key, "map key")?;
                let d = self.coerce(v, d, "default value")?;
                a.push(key);
                a.push(d);
                done!(B::MapGet, v)
            }
            "keys" | "values" | "items" => {
                self.arity(name, &a, 1, 1, span)?;
                let Some(TyKind::Map(k, v)) = k0 else {
                    return Err(Diag::new(span, format!("`{name}` needs a map")));
                };
                let ty = match name {
                    "keys" => self.t.list(k),
                    "values" => self.t.list(v),
                    _ => {
                        let tup = self.t.tuple(vec![k, v]);
                        self.t.list(tup)
                    }
                };
                done!(
                    match name {
                        "keys" => B::Keys,
                        "values" => B::Values,
                        _ => B::Items,
                    },
                    ty
                )
            }
            _ => Ok(None),
        }
    }

    fn cond_ret(&self, r: Ty, f: &TExpr) -> Result<()> {
        match self.t.kind(self.t.shallow(r)) {
            TyKind::Bool
            | TyKind::Int
            | TyKind::Float
            | TyKind::Str
            | TyKind::List(_)
            | TyKind::Map(..)
            | TyKind::Set(_) => Ok(()),
            _ => Err(self.lambda_result_help(
                Diag::new(
                    f.span,
                    format!(
                        "the lambda must return a condition, not {}",
                        self.t.display(r)
                    ),
                ),
                r,
            )),
        }
    }

    /// A lambda whose `?` makes it return a result cannot be a condition or a key.
    fn lambda_result_help(&self, d: Diag, r: Ty) -> Diag {
        if self.t.result_parts(r).is_some() {
            d.help("its `?` makes it return a result: give a fallback inside, `{int(_)??0}`, or use a `for` loop with `?`")
        } else {
            d
        }
    }

    fn num_arg(&self, x: &TExpr, name: &str) -> Result<()> {
        if self.is_num(x.ty) {
            Ok(())
        } else {
            Err(Diag::new(
                x.span,
                format!("`{name}` needs a number, not {}", self.t.display(x.ty)),
            ))
        }
    }

    fn coerce(&mut self, target: Ty, v: TExpr, ctx: &str) -> Result<TExpr> {
        if self.t.shallow(target) == Ty::FLOAT && self.t.shallow(v.ty) == Ty::INT {
            return Ok(self.promote_float(v));
        }
        let v = match self.widen(v, target) {
            Ok(v) if self.t.num_info(target).is_some() => return Ok(v),
            Ok(v) | Err(v) => v,
        };
        let sp = v.span;
        self.unify_at(target, v.ty, sp, ctx)?;
        Ok(v)
    }

    fn builtin_mut(
        &mut self,
        cx: &mut Cx,
        name: &str,
        place: TPlace,
        mut a: Vec<TExpr>,
        span: Span,
    ) -> Result<TExpr> {
        let pt = self.t.shallow(place.ty);
        if self.t.unbound_var(pt).is_some() && !self.t.is_numeric_var(pt) {
            // the operation says what kind of container this is: `m[k].push(x)` makes a list
            let elem = self.t.fresh_var(false);
            let implied = match (name, a.len()) {
                ("push" | "insert" | "heappush", _) | ("pop" | "heappop", 0) => {
                    Some(self.t.list(elem))
                }
                ("add" | "remove", _) => Some(self.t.set(elem)),
                _ => None,
            };
            if let Some(t) = implied {
                self.unify_at(place.ty, t, span, &format!("`{name}`"))?;
            }
        }
        let pty = match self.need(cx, place.ty, span)? {
            Some(t) => t,
            None => return Ok(self.unknown(span)),
        };
        let kind = self.t.kind(pty).clone();
        let mk = |b: Builtin, ty: Ty, place: TPlace, a: Vec<TExpr>| TExpr {
            ty,
            span,
            kind: TExprKind::BuiltinMut(b, place, a),
        };
        match (name, &kind, a.len()) {
            ("push", TyKind::List(e), 1) => {
                let v = a.pop().unwrap();
                let v = self.coerce(*e, v, "pushed value")?;
                Ok(mk(B::Push, Ty::UNIT, place, vec![v]))
            }
            ("pop", TyKind::List(e), 0) => Ok(mk(B::Pop, *e, place, a)),
            ("pop", TyKind::List(e), 1) => {
                let a = vec![self.int_operand(a.pop().expect("one argument"), "pop index")?];
                Ok(mk(B::PopAt, *e, place, a))
            }
            ("pop", TyKind::Map(k, v), 1) => {
                let key = a.pop().unwrap();
                let key = self.coerce(*k, key, "map key")?;
                Ok(mk(B::MapPop, *v, place, vec![key]))
            }
            ("insert", TyKind::List(e), 2) => {
                let pos = self.int_operand(a.remove(0), "insert position")?;
                a.insert(0, pos);
                let v = a.pop().unwrap();
                let v = self.coerce(*e, v, "inserted value")?;
                a.push(v);
                Ok(mk(B::Insert, Ty::UNIT, place, a))
            }
            ("heappush", TyKind::List(e), 1) | ("heappop", TyKind::List(e), 0) => {
                let e = *e;
                if let Some(v) = a.pop() {
                    a.push(self.coerce(e, v, "pushed value")?);
                }
                let ety = match self.need_deep(cx, e, span)? {
                    Some(t) => t,
                    None => return Ok(self.unknown(span)),
                };
                if !self.t.supports_ord(ety) {
                    return Err(Diag::new(
                        span,
                        format!("{} values cannot be ordered in a heap", self.t.display(ety)),
                    ));
                }
                Ok(if name == "heappush" {
                    mk(B::HeapPush, Ty::UNIT, place, a)
                } else {
                    mk(B::HeapPop, e, place, a)
                })
            }
            ("add" | "remove", TyKind::Set(e), 1) => {
                let v = a.pop().unwrap();
                let v = self.coerce(*e, v, "set element")?;
                let ety = match self.need_deep(cx, *e, span)? {
                    Some(t) => t,
                    None => return Ok(self.unknown(span)),
                };
                if !self.t.supports_hash(ety) {
                    return Err(Diag::new(
                        span,
                        format!("{} values cannot be in a set", self.t.display(ety)),
                    ));
                }
                Ok(mk(
                    if name == "add" {
                        B::SetAdd
                    } else {
                        B::SetRemove
                    },
                    Ty::UNIT,
                    place,
                    vec![v],
                ))
            }
            _ => Err(Diag::new(
                span,
                format!(
                    "`{name}` with {} argument(s) is not defined for {}",
                    a.len(),
                    self.t.display(pty)
                ),
            )
            .help(match name {
                "push" | "insert" => "lists: `xs.push(v)`, `xs.insert(i,v)`",
                "pop" => "lists: `xs.pop`, `xs.pop(i)`; maps: `m.pop(k)`",
                "heappush" | "heappop" => "lists used as a min-heap: `h.heappush(x)`, `h.heappop`",
                _ => "sets: `s.add(x)`, `s.remove(x)`",
            })),
        }
    }
}

/// Whether `e` names storage that can be changed: a variable, a field or an element of one.
fn is_place_expr(e: &Expr) -> bool {
    use crate::ast::ExprKind;
    match &e.kind {
        ExprKind::Name(_) => true,
        ExprKind::Index(base, _) => is_place_expr(base),
        ExprKind::Method {
            recv, args: None, ..
        } => is_place_expr(recv),
        _ => false,
    }
}
