//! Interned types with unification variables.
//!
//! Types are hash-consed into `Ty` handles. Inference variables live in the same table; a variable
//! is either unbound or bound to another type. Numeric variables (the type of an integer literal
//! that has not been used yet) may only become a number type and default to `int`; in v1, a float
//! literal's variable may only become a float type and defaults to `float`.

use crate::ast::NodeId;
use crate::diag::Span;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Ty(pub u32);

impl Ty {
    pub const INT: Ty = Ty(0);
    pub const FLOAT: Ty = Ty(1);
    pub const BOOL: Ty = Ty(2);
    pub const STR: Ty = Ty(3);
    pub const UNIT: Ty = Ty(4);
    pub const NEVER: Ty = Ty(5);
}

/// The fixed-width number types of v1; `int` (i64) and `float` (f64) are `TyKind::Int` and
/// `TyKind::Float`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Num {
    I8,
    I16,
    I32,
    U8,
    U16,
    U32,
    U64,
    F32,
}

impl Num {
    pub const ALL: [Num; 8] = [
        Num::I8,
        Num::I16,
        Num::I32,
        Num::U8,
        Num::U16,
        Num::U32,
        Num::U64,
        Num::F32,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Num::I8 => "i8",
            Num::I16 => "i16",
            Num::I32 => "i32",
            Num::U8 => "u8",
            Num::U16 => "u16",
            Num::U32 => "u32",
            Num::U64 => "u64",
            Num::F32 => "f32",
        }
    }

    /// The C type.
    pub fn c(self) -> &'static str {
        match self {
            Num::I8 => "int8_t",
            Num::I16 => "int16_t",
            Num::I32 => "int32_t",
            Num::U8 => "uint8_t",
            Num::U16 => "uint16_t",
            Num::U32 => "uint32_t",
            Num::U64 => "uint64_t",
            Num::F32 => "float",
        }
    }

    pub fn from_name(s: &str) -> Option<Num> {
        Num::ALL.into_iter().find(|n| n.name() == s)
    }
}

/// What a number type can hold.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NumInfo {
    pub float: bool,
    pub signed: bool,
    pub bits: u32,
}

impl NumInfo {
    /// The smallest and largest value of an integer type.
    pub fn range(self) -> (i128, i128) {
        if self.signed {
            (-(1i128 << (self.bits - 1)), (1i128 << (self.bits - 1)) - 1)
        } else {
            (0, (1i128 << self.bits) - 1)
        }
    }

    /// Whether every value of `self` is exactly a value of `to`, so converting can neither fail
    /// nor round. The one exception is v0's: `int` mixed with `float` is a `float`.
    pub fn fits_in(self, to: NumInfo) -> bool {
        match (self.float, to.float) {
            (true, true) => self.bits <= to.bits,
            (true, false) => false,
            (false, true) => {
                let mantissa = if to.bits == 32 { 24 } else { 53 };
                let magnitude = if self.signed {
                    self.bits - 1
                } else {
                    self.bits
                };
                magnitude <= mantissa || self.signed && self.bits == 64 && to.bits == 64
            }
            (false, false) => {
                let ((a, b), (c, d)) = (self.range(), to.range());
                c <= a && b <= d
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum TyKind {
    Int,
    Float,
    /// v1's fixed-width numbers.
    Num(Num),
    Bool,
    Str,
    Unit,
    /// The type of expressions that never produce a value (`panic`, `exit`).
    Never,
    List(Ty),
    Map(Ty, Ty),
    Set(Ty),
    Tuple(Vec<Ty>),
    /// `T!E` (v1): a success value `T` or an error `E`, held by value.
    Result(Ty, Ty),
    Record(u32),
    Enum(u32),
    Closure(u32),
    /// A function value (v1): any function with these parameter and return types. It holds the
    /// function's code and captured values, and calls go through it.
    Fn(Vec<Ty>, Ty),
    Var(u32),
}

#[derive(Clone, Debug)]
pub struct VarState {
    pub binding: Option<Ty>,
    pub numeric: bool,
    /// A float literal's variable (v1): only a float type.
    pub float: bool,
    /// A literal stored in a variable (v1): `int` or `float` only, as in v0, so `s=0;s+=b` with a
    /// `u8` `b` makes an `int` sum rather than a `u8` one that overflows at 255.
    pub stored: bool,
    /// A site where a function becomes a value (v1): a lambda, a named function used as a value,
    /// or a variable read whose value is a function. Bound to that exact function, which costs
    /// nothing to pass and call; when a different function meets it, the binding changes to a
    /// function type (`Fn`) and the site makes a function value instead.
    pub site: bool,
}

#[derive(Clone, Debug)]
pub struct RecordDef {
    pub name: String,
    pub fields: Vec<(String, Ty)>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct VariantDef {
    pub name: String,
    pub fields: Vec<(String, Ty)>,
}

#[derive(Clone, Debug)]
pub struct EnumDef {
    pub name: String,
    pub variants: Vec<VariantDef>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ClosureOrigin {
    Lambda(NodeId),
    Func(String),
}

#[derive(Clone, Debug)]
pub struct ClosureDef {
    pub origin: ClosureOrigin,
    pub captures: Vec<(String, Ty)>,
    /// How many arguments it takes. `flex`: a lambda that names no parameter and does not use
    /// `_`, which also accepts (and ignores) one argument.
    pub arity: usize,
    pub flex: bool,
}

/// What a type can do, beyond being stored and passed around.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cap {
    Eq,
    Hash,
    Ord,
}

#[derive(Default)]
pub struct TypeTable {
    kinds: Vec<TyKind>,
    intern: HashMap<TyKind, Ty>,
    pub vars: Vec<VarState>,
    pub records: Vec<RecordDef>,
    pub enums: Vec<EnumDef>,
    pub closures: Vec<ClosureDef>,
    closure_intern: HashMap<(ClosureOrigin, Vec<Ty>), u32>,
    /// Incremented on every variable binding; used to detect progress between checker passes.
    pub bind_count: u64,
    /// Incremented when a function site turns into a function value: code checked before that
    /// saw the exact function, so the checker checks everything again.
    pub promotions: u64,
}

pub enum Mismatch {
    Types(Ty, Ty),
    Numeric(Ty),
    Occurs,
}

impl TypeTable {
    pub fn new() -> TypeTable {
        let mut t = TypeTable::default();
        for k in [
            TyKind::Int,
            TyKind::Float,
            TyKind::Bool,
            TyKind::Str,
            TyKind::Unit,
            TyKind::Never,
        ] {
            t.mk(k);
        }
        t
    }

    pub fn mk(&mut self, kind: TyKind) -> Ty {
        if let Some(&t) = self.intern.get(&kind) {
            return t;
        }
        let t = Ty(self.kinds.len() as u32);
        self.kinds.push(kind.clone());
        self.intern.insert(kind, t);
        t
    }

    pub fn kind(&self, t: Ty) -> &TyKind {
        &self.kinds[t.0 as usize]
    }

    pub fn list(&mut self, elem: Ty) -> Ty {
        self.mk(TyKind::List(elem))
    }

    pub fn map(&mut self, k: Ty, v: Ty) -> Ty {
        self.mk(TyKind::Map(k, v))
    }

    pub fn set(&mut self, elem: Ty) -> Ty {
        self.mk(TyKind::Set(elem))
    }

    pub fn tuple(&mut self, items: Vec<Ty>) -> Ty {
        self.mk(TyKind::Tuple(items))
    }

    pub fn result(&mut self, ok: Ty, err: Ty) -> Ty {
        self.mk(TyKind::Result(ok, err))
    }

    pub fn func(&mut self, params: Vec<Ty>, ret: Ty) -> Ty {
        self.mk(TyKind::Fn(params, ret))
    }

    /// The parameter and return types when `t` is a function type.
    pub fn fn_parts(&self, t: Ty) -> Option<(Vec<Ty>, Ty)> {
        match self.kind(self.shallow(t)) {
            TyKind::Fn(ps, r) => Some((ps.clone(), *r)),
            _ => None,
        }
    }

    /// A new site variable bound to the exact function `clo` (see `VarState::site`).
    pub fn site_var(&mut self, clo: Ty) -> Ty {
        let t = self.var(false, false);
        let TyKind::Var(v) = *self.kind(t) else {
            unreachable!()
        };
        self.vars[v as usize].site = true;
        self.bind(v, clo);
        t
    }

    /// Point the site variable `site` at a new exact function: its captured values have types
    /// that are known better now. Code checked before saw the old one, so it counts as a
    /// promotion: the checker checks everything again.
    pub fn rebind_site(&mut self, site: Ty, to: Ty) {
        let TyKind::Var(v) = *self.kind(site) else {
            unreachable!("a site is a variable")
        };
        self.bind(v, to);
        self.promotions += 1;
    }

    /// Like `resolve`, but an exact function inside a list, map, set, tuple or result keeps the
    /// site that made it. An instance that gets such a value can then turn the caller's site
    /// into a function value, e.g. when it pushes a different function into the list.
    pub fn resolve_keeping_sites(&mut self, t: Ty) -> Ty {
        self.resolve_k(t, false)
    }

    fn resolve_k(&mut self, t: Ty, nested: bool) -> Ty {
        let h = self.head(t);
        if nested && self.bound_site(h).is_some() {
            return h;
        }
        let t = self.shallow(h);
        let kind = self.kind(t).clone();
        let rebuilt = match kind {
            TyKind::List(e) => TyKind::List(self.resolve_k(e, true)),
            TyKind::Map(k, v) => TyKind::Map(self.resolve_k(k, true), self.resolve_k(v, true)),
            TyKind::Set(e) => TyKind::Set(self.resolve_k(e, true)),
            TyKind::Tuple(items) => {
                TyKind::Tuple(items.into_iter().map(|i| self.resolve_k(i, true)).collect())
            }
            TyKind::Result(o, e) => {
                TyKind::Result(self.resolve_k(o, true), self.resolve_k(e, true))
            }
            TyKind::Fn(ps, r) => TyKind::Fn(
                ps.into_iter().map(|p| self.resolve_k(p, true)).collect(),
                self.resolve_k(r, true),
            ),
            _ => return t,
        };
        self.mk(rebuilt)
    }

    /// The success and error types when `t` is a result.
    pub fn result_parts(&self, t: Ty) -> Option<(Ty, Ty)> {
        match self.kind(self.shallow(t)) {
            TyKind::Result(o, e) => Some((*o, *e)),
            _ => None,
        }
    }

    pub fn fresh_var(&mut self, numeric: bool) -> Ty {
        self.var(numeric, false)
    }

    /// The type of a float literal in v1: becomes `float` or `f32`.
    pub fn fresh_float_var(&mut self) -> Ty {
        self.var(true, true)
    }

    /// Number facts for `int`, `float` and the fixed-width types.
    pub fn num_info(&self, t: Ty) -> Option<NumInfo> {
        let (float, signed, bits) = match self.kind(self.shallow(t)) {
            TyKind::Int => (false, true, 64),
            TyKind::Float => (true, true, 64),
            TyKind::Num(n) => match n {
                Num::I8 => (false, true, 8),
                Num::I16 => (false, true, 16),
                Num::I32 => (false, true, 32),
                Num::U8 => (false, false, 8),
                Num::U16 => (false, false, 16),
                Num::U32 => (false, false, 32),
                Num::U64 => (false, false, 64),
                Num::F32 => (true, true, 32),
            },
            _ => return None,
        };
        Some(NumInfo {
            float,
            signed,
            bits,
        })
    }

    /// Whether `t` is a float literal's variable.
    pub fn is_float_var(&self, t: Ty) -> bool {
        self.unbound_var(t)
            .is_some_and(|v| self.vars[v as usize].float)
    }

    /// Whether `t` is the variable of a literal stored in a variable.
    pub fn is_stored_var(&self, t: Ty) -> bool {
        self.unbound_var(t)
            .is_some_and(|v| self.vars[v as usize].stored)
    }

    /// Mark every literal's variable inside `t` as stored: it becomes `int` or `float`, never a
    /// fixed-width type.
    pub fn mark_stored(&mut self, t: Ty) {
        let t = self.shallow(t);
        match self.kind(t).clone() {
            TyKind::Var(v) if self.vars[v as usize].numeric => self.vars[v as usize].stored = true,
            TyKind::List(e) | TyKind::Set(e) => self.mark_stored(e),
            TyKind::Map(k, v) | TyKind::Result(k, v) => {
                self.mark_stored(k);
                self.mark_stored(v);
            }
            TyKind::Tuple(items) => items.into_iter().for_each(|i| self.mark_stored(i)),
            _ => {}
        }
    }

    fn var(&mut self, numeric: bool, float: bool) -> Ty {
        let id = self.vars.len() as u32;
        self.vars.push(VarState {
            binding: None,
            numeric,
            float,
            stored: false,
            site: false,
        });
        // Vars are never shared through the intern table, so each one gets its own handle.
        let t = Ty(self.kinds.len() as u32);
        self.kinds.push(TyKind::Var(id));
        t
    }

    pub fn closure(
        &mut self,
        origin: ClosureOrigin,
        captures: Vec<(String, Ty)>,
        (arity, flex): (usize, bool),
    ) -> Ty {
        let key = (
            origin.clone(),
            captures.iter().map(|c| c.1).collect::<Vec<_>>(),
        );
        let id = match self.closure_intern.get(&key) {
            Some(&id) => id,
            None => {
                let id = self.closures.len() as u32;
                self.closures.push(ClosureDef {
                    origin,
                    captures,
                    arity,
                    flex,
                });
                self.closure_intern.insert(key, id);
                id
            }
        };
        self.mk(TyKind::Closure(id))
    }

    /// Follow variable bindings at the top level only.
    pub fn shallow(&self, mut t: Ty) -> Ty {
        while let TyKind::Var(v) = self.kind(t) {
            match self.vars[*v as usize].binding {
                Some(b) => t = b,
                None => return t,
            }
        }
        t
    }

    pub fn unbound_var(&self, t: Ty) -> Option<u32> {
        match self.kind(self.shallow(t)) {
            TyKind::Var(v) => Some(*v),
            _ => None,
        }
    }

    pub fn is_numeric_var(&self, t: Ty) -> bool {
        self.unbound_var(t)
            .is_some_and(|v| self.vars[v as usize].numeric)
    }

    fn bind(&mut self, v: u32, t: Ty) {
        self.vars[v as usize].binding = Some(t);
        self.bind_count += 1;
    }

    /// Replace every bound variable inside `t` by its binding.
    pub fn resolve(&mut self, t: Ty) -> Ty {
        let t = self.shallow(t);
        let kind = self.kind(t).clone();
        let rebuilt = match kind {
            TyKind::List(e) => TyKind::List(self.resolve(e)),
            TyKind::Map(k, v) => TyKind::Map(self.resolve(k), self.resolve(v)),
            TyKind::Set(e) => TyKind::Set(self.resolve(e)),
            TyKind::Tuple(items) => {
                TyKind::Tuple(items.into_iter().map(|i| self.resolve(i)).collect())
            }
            TyKind::Result(o, e) => TyKind::Result(self.resolve(o), self.resolve(e)),
            TyKind::Fn(ps, r) => TyKind::Fn(
                ps.into_iter().map(|p| self.resolve(p)).collect(),
                self.resolve(r),
            ),
            _ => return t,
        };
        self.mk(rebuilt)
    }

    /// True when `t` contains no unbound variables.
    pub fn is_concrete(&self, t: Ty) -> bool {
        let t = self.shallow(t);
        match self.kind(t) {
            TyKind::Var(_) => false,
            TyKind::List(e) | TyKind::Set(e) => self.is_concrete(*e),
            TyKind::Map(k, v) | TyKind::Result(k, v) => {
                self.is_concrete(*k) && self.is_concrete(*v)
            }
            TyKind::Tuple(items) => items.iter().all(|&i| self.is_concrete(i)),
            TyKind::Fn(ps, r) => ps.iter().all(|&p| self.is_concrete(p)) && self.is_concrete(*r),
            _ => true,
        }
    }

    /// True when nothing in `t` is unknown except inside function types, whose parameter and
    /// result types may stay open until the function is called.
    pub fn is_known(&self, t: Ty) -> bool {
        let t = self.shallow(t);
        match self.kind(t) {
            TyKind::Var(_) => false,
            TyKind::List(e) | TyKind::Set(e) => self.is_known(*e),
            TyKind::Map(k, v) | TyKind::Result(k, v) => self.is_known(*k) && self.is_known(*v),
            TyKind::Tuple(items) => items.iter().all(|&i| self.is_known(i)),
            _ => true,
        }
    }

    /// Bind every unbound variable inside `t` to `int`. Used once inference is over: a type that
    /// nothing constrains has no values (e.g. the elements of a list that stays empty), so any
    /// choice is unobservable, and `int` supports equality, hashing and ordering.
    pub fn default_all(&mut self, t: Ty) {
        let t = self.shallow(t);
        match self.kind(t).clone() {
            TyKind::Var(v) => self.bind(v, Ty::INT),
            TyKind::List(e) | TyKind::Set(e) => self.default_all(e),
            TyKind::Map(k, v) | TyKind::Result(k, v) => {
                self.default_all(k);
                self.default_all(v);
            }
            TyKind::Tuple(items) => items.into_iter().for_each(|i| self.default_all(i)),
            TyKind::Fn(ps, r) => {
                ps.into_iter().for_each(|p| self.default_all(p));
                self.default_all(r);
            }
            _ => {}
        }
    }

    /// Bind every unbound numeric variable inside `t` to `int`.
    pub fn default_numeric(&mut self, t: Ty) {
        let t = self.shallow(t);
        match self.kind(t).clone() {
            TyKind::Var(v) if self.vars[v as usize].numeric => {
                let to = if self.vars[v as usize].float {
                    Ty::FLOAT
                } else {
                    Ty::INT
                };
                self.bind(v, to)
            }
            TyKind::List(e) | TyKind::Set(e) => self.default_numeric(e),
            TyKind::Map(k, v) | TyKind::Result(k, v) => {
                self.default_numeric(k);
                self.default_numeric(v);
            }
            TyKind::Tuple(items) => items.into_iter().for_each(|i| self.default_numeric(i)),
            TyKind::Fn(ps, r) => {
                ps.into_iter().for_each(|p| self.default_numeric(p));
                self.default_numeric(r);
            }
            _ => {}
        }
    }

    fn occurs(&self, v: u32, t: Ty) -> bool {
        let t = self.shallow(t);
        match self.kind(t) {
            TyKind::Var(w) => *w == v,
            TyKind::List(e) | TyKind::Set(e) => self.occurs(v, *e),
            TyKind::Map(k, x) | TyKind::Result(k, x) => self.occurs(v, *k) || self.occurs(v, *x),
            TyKind::Tuple(items) => items.iter().any(|&i| self.occurs(v, i)),
            TyKind::Fn(ps, r) => ps.iter().any(|&p| self.occurs(v, p)) || self.occurs(v, *r),
            _ => false,
        }
    }

    /// Follow bindings, but stop at a site variable still bound to its exact function, so a
    /// variable bound to the site follows it when it turns into a function type.
    fn head(&self, mut t: Ty) -> Ty {
        while let TyKind::Var(v) = self.kind(t) {
            let s = &self.vars[*v as usize];
            match s.binding {
                Some(b) if s.site && matches!(self.kind(b), TyKind::Closure(_)) => return t,
                Some(b) => t = b,
                None => return t,
            }
        }
        t
    }

    /// The exact function a site variable is bound to, when `t` is such a variable.
    fn bound_site(&self, t: Ty) -> Option<(u32, Ty)> {
        let TyKind::Var(v) = *self.kind(t) else {
            return None;
        };
        let s = &self.vars[v as usize];
        match s.binding {
            Some(b) if s.site && matches!(self.kind(b), TyKind::Closure(_)) => Some((v, b)),
            _ => None,
        }
    }

    /// How many arguments the exact function `clo` takes, and whether it also takes one.
    pub fn arity(&self, clo: Ty) -> (usize, bool) {
        match self.kind(self.shallow(clo)) {
            TyKind::Closure(c) => {
                let d = &self.closures[*c as usize];
                (d.arity, d.flex)
            }
            _ => (0, false),
        }
    }

    /// Whether the exact function `clo` can be called with `n` arguments.
    fn takes(&self, clo: Ty, n: usize) -> bool {
        let (a, flex) = self.arity(clo);
        a == n || flex && n == 1
    }

    /// Turn site `v` into the function type `f`. Code checked so far saw the exact function.
    fn promote(&mut self, v: u32, f: Ty) {
        self.bind(v, f);
        self.promotions += 1;
    }

    /// Unify when either side is a site still bound to its exact function: the same function
    /// unifies as it is; a different function, or a function type, turns the sites into one
    /// function type. None when neither side is such a site.
    fn unify_sites(&mut self, a: Ty, b: Ty) -> Option<Result<(), Mismatch>> {
        let (sa, sb) = (self.bound_site(a), self.bound_site(b));
        let ((v, clo), site, other) = match (sa, sb) {
            (None, None) => return None,
            (Some((v, x)), Some((w, y))) => {
                if x == y {
                    return Some(Ok(()));
                }
                let ((ax, fx), (ay, fy)) = (self.arity(x), self.arity(y));
                let n = if ax == ay {
                    ax
                } else if fx && ay == 1 || fy && ax == 1 {
                    1
                } else {
                    return Some(Err(Mismatch::Types(x, y)));
                };
                let params = (0..n).map(|_| self.var(false, false)).collect();
                let ret = self.var(false, false);
                let f = self.func(params, ret);
                self.promote(v, f);
                self.promote(w, f);
                return Some(Ok(()));
            }
            (Some(s), None) => (s, a, b),
            (None, Some(s)) => (s, b, a),
        };
        let o = self.shallow(other);
        Some(match self.kind(o).clone() {
            TyKind::Never => Ok(()),
            TyKind::Var(u) if self.vars[u as usize].numeric => Err(Mismatch::Numeric(clo)),
            TyKind::Var(u) => {
                // an unknown type meets the function: it follows the site from now on
                self.bind(u, site);
                Ok(())
            }
            TyKind::Fn(ps, _) if self.takes(clo, ps.len()) => {
                self.promote(v, o);
                Ok(())
            }
            _ => Err(Mismatch::Types(clo, o)),
        })
    }

    pub fn unify(&mut self, a: Ty, b: Ty) -> Result<(), Mismatch> {
        let (a, b) = (self.head(a), self.head(b));
        if a == b {
            return Ok(());
        }
        if let Some(r) = self.unify_sites(a, b) {
            return r;
        }
        let (a, b) = (self.shallow(a), self.shallow(b));
        if a == b {
            return Ok(());
        }
        match (self.kind(a).clone(), self.kind(b).clone()) {
            (TyKind::Never, _) | (_, TyKind::Never) => Ok(()),
            (TyKind::Var(v), TyKind::Var(w)) => {
                let (x, y) = (&self.vars[v as usize], &self.vars[w as usize]);
                let (numeric, float, stored) = (
                    x.numeric || y.numeric,
                    x.float || y.float,
                    x.stored || y.stored,
                );
                let y = &mut self.vars[w as usize];
                (y.numeric, y.float, y.stored) = (numeric, float, stored);
                self.bind(v, b);
                Ok(())
            }
            (TyKind::Var(v), other) | (other, TyKind::Var(v)) => {
                let target = if matches!(self.kind(a), TyKind::Var(_)) {
                    b
                } else {
                    a
                };
                let s = &self.vars[v as usize];
                let ok = match other {
                    TyKind::Float => true,
                    TyKind::Num(Num::F32) => !s.stored,
                    TyKind::Int => !s.float,
                    TyKind::Num(_) => !s.float && !s.stored,
                    _ => false,
                };
                if s.numeric && !ok {
                    // a stored literal is an `int` or `float` to the person reading the error
                    return Err(if s.stored && matches!(other, TyKind::Num(_)) {
                        Mismatch::Types(a, b)
                    } else {
                        Mismatch::Numeric(target)
                    });
                }
                if self.occurs(v, target) {
                    return Err(Mismatch::Occurs);
                }
                self.bind(v, target);
                Ok(())
            }
            (TyKind::List(x), TyKind::List(y)) | (TyKind::Set(x), TyKind::Set(y)) => {
                self.unify(x, y)
            }
            (TyKind::Map(k1, v1), TyKind::Map(k2, v2))
            | (TyKind::Result(k1, v1), TyKind::Result(k2, v2)) => {
                self.unify(k1, k2)?;
                self.unify(v1, v2)
            }
            (TyKind::Tuple(xs), TyKind::Tuple(ys)) if xs.len() == ys.len() => {
                for (x, y) in xs.into_iter().zip(ys) {
                    self.unify(x, y)?;
                }
                Ok(())
            }
            (TyKind::Fn(xs, r1), TyKind::Fn(ys, r2)) if xs.len() == ys.len() => {
                for (x, y) in xs.into_iter().zip(ys) {
                    self.unify(x, y)?;
                }
                self.unify(r1, r2)
            }
            _ => Err(Mismatch::Types(a, b)),
        }
    }

    /// User-facing spelling of a type, matching the annotation syntax.
    pub fn display(&self, t: Ty) -> String {
        let t = self.shallow(t);
        match self.kind(t) {
            TyKind::Int => "int".into(),
            TyKind::Float => "float".into(),
            TyKind::Num(n) => n.name().into(),
            TyKind::Bool => "bool".into(),
            TyKind::Str => "str".into(),
            TyKind::Unit => "nothing".into(),
            TyKind::Never => "never".into(),
            TyKind::List(e) => format!("[{}]", self.display(*e)),
            TyKind::Map(k, v) => format!("{{{}:{}}}", self.display(*k), self.display(*v)),
            TyKind::Set(e) => format!("{{{}}}", self.display(*e)),
            TyKind::Tuple(items) => format!(
                "({})",
                items
                    .iter()
                    .map(|&i| self.display(i))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            TyKind::Result(o, e) => format!("{}!{}", self.display(*o), self.display(*e)),
            TyKind::Record(r) => self.records[*r as usize].name.clone(),
            TyKind::Enum(e) => self.enums[*e as usize].name.clone(),
            TyKind::Closure(_) => "function".into(),
            TyKind::Fn(ps, r) => {
                let show = |t: Ty| {
                    if self.kind(self.shallow(t)) == &TyKind::Unit {
                        "()".to_string()
                    } else {
                        self.display(t)
                    }
                };
                let simple = ps.len() == 1
                    && !matches!(
                        self.kind(self.shallow(ps[0])),
                        TyKind::Fn(..) | TyKind::Tuple(_) | TyKind::Unit | TyKind::Result(..)
                    );
                let params = if simple {
                    show(ps[0])
                } else {
                    format!(
                        "({})",
                        ps.iter().map(|&p| show(p)).collect::<Vec<_>>().join(",")
                    )
                };
                format!("{params}->{}", show(*r))
            }
            TyKind::Var(v) if self.vars[*v as usize].float => "float".into(),
            TyKind::Var(v) if self.vars[*v as usize].numeric => "number".into(),
            TyKind::Var(_) => "?".into(),
        }
    }

    // ---------------------------------------------------------------- capabilities

    /// `==` and `!=`: everything except functions (and what contains them).
    pub fn supports_eq(&self, t: Ty) -> bool {
        self.capable(t, Cap::Eq, &mut Vec::new())
    }

    /// Use as a map key or set element: what supports `==`, except maps and sets.
    pub fn supports_hash(&self, t: Ty) -> bool {
        self.capable(t, Cap::Hash, &mut Vec::new())
    }

    /// `<` and sorting: numbers, strings, bools, and lists and tuples of those.
    pub fn supports_ord(&self, t: Ty) -> bool {
        self.capable(t, Cap::Ord, &mut Vec::new())
    }

    /// `seen` holds the records and enums being checked, so recursive enums terminate.
    fn capable(&self, t: Ty, cap: Cap, seen: &mut Vec<Ty>) -> bool {
        let t = self.shallow(t);
        let all =
            |tys: Vec<Ty>, seen: &mut Vec<Ty>| tys.into_iter().all(|f| self.capable(f, cap, seen));
        match self.kind(t) {
            // Not known yet: it is checked again once it is, or defaults to int, which can do all.
            TyKind::Var(_) => true,
            TyKind::Closure(_) | TyKind::Fn(..) => false,
            TyKind::Int | TyKind::Float | TyKind::Num(_) | TyKind::Str | TyKind::Bool => true,
            TyKind::Unit | TyKind::Never => cap != Cap::Ord,
            TyKind::List(e) => self.capable(*e, cap, seen),
            TyKind::Tuple(items) => all(items.clone(), seen),
            TyKind::Set(e) => cap == Cap::Eq && self.capable(*e, cap, seen),
            TyKind::Map(k, v) => cap == Cap::Eq && all(vec![*k, *v], seen),
            TyKind::Result(o, e) => cap != Cap::Ord && all(vec![*o, *e], seen),
            TyKind::Record(_) | TyKind::Enum(_) if cap == Cap::Ord => false,
            _ if seen.contains(&t) => true,
            TyKind::Record(r) => {
                let fields: Vec<Ty> = self.records[*r as usize]
                    .fields
                    .iter()
                    .map(|f| f.1)
                    .collect();
                seen.push(t);
                all(fields, seen)
            }
            TyKind::Enum(e) => {
                let fields: Vec<Ty> = self.enums[*e as usize]
                    .variants
                    .iter()
                    .flat_map(|v| v.fields.iter().map(|f| f.1))
                    .collect();
                seen.push(t);
                all(fields, seen)
            }
        }
    }

    /// Whether values of this type own heap memory (and so need reference counting).
    pub fn is_managed(&self, t: Ty) -> bool {
        let t = self.shallow(t);
        match self.kind(t) {
            TyKind::Int
            | TyKind::Float
            | TyKind::Num(_)
            | TyKind::Bool
            | TyKind::Unit
            | TyKind::Never
            | TyKind::Var(_) => false,
            TyKind::Str
            | TyKind::List(_)
            | TyKind::Map(..)
            | TyKind::Set(_)
            | TyKind::Enum(_)
            | TyKind::Fn(..) => true,
            TyKind::Tuple(items) => items.iter().any(|&i| self.is_managed(i)),
            TyKind::Result(o, e) => self.is_managed(*o) || self.is_managed(*e),
            TyKind::Record(r) => self.records[*r as usize]
                .fields
                .iter()
                .any(|f| self.is_managed(f.1)),
            TyKind::Closure(c) => self.closures[*c as usize]
                .captures
                .iter()
                .any(|f| self.is_managed(f.1)),
        }
    }

    pub fn count(&self) -> usize {
        self.kinds.len()
    }
}
