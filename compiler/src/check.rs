//! Type checker: infers types, instantiates generic functions per argument-type combination, and
//! lowers the AST to the typed IR.
//!
//! Inference is local unification plus instantiation ("templates"). A function body is checked
//! once per distinct argument-type tuple. Some types are only learned later in the same function
//! (an empty list filled by `push`) or in another function (a recursive call's return type, a
//! record field's type). The checker therefore runs passes: a *soft* pass records "not known yet"
//! and keeps going; incomplete instances are re-checked until nothing changes, and a final *hard*
//! pass turns anything still unknown into an error that asks for an annotation.

use crate::ast::{
    self, BinOp, Expr, ExprKind, FnDef, NodeId, Pattern, StmtKind, StrPiece, TypeDefKind, TypeExpr,
    UnOp,
};
use crate::diag::{Diag, Result, Span};
use crate::tir::*;
use crate::types::{ClosureOrigin, Mismatch, RecordDef, Ty, TyKind, TypeTable, VariantDef};
use std::collections::{HashMap, HashSet};

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum InstKey {
    Fn(String, Vec<Ty>),
    Lambda(Ty, Vec<Ty>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SlotState {
    InProgress,
    Incomplete,
    Done,
}

struct Slot {
    key: InstKey,
    ret: Ty,
    state: SlotState,
    tfn: Option<TFn>,
    hints: HashMap<NodeId, Ty>,
}

pub(crate) struct Cx {
    fn_id: FnId,
    is_main: bool,
    pub(crate) locals: Vec<(String, Ty)>,
    scope: HashMap<String, LocalId>,
    captures: Vec<(String, Ty)>,
    placeholder: Option<LocalId>,
    ret: Ty,
    pub(crate) soft: bool,
    pub(crate) incomplete: bool,
    loops: u32,
    hints: HashMap<NodeId, Ty>,
    new_hints: Vec<(NodeId, Ty)>,
}

pub(crate) struct Checker<'p> {
    pub(crate) t: TypeTable,
    fns: HashMap<&'p str, &'p FnDef>,
    type_by_name: HashMap<String, Ty>,
    variant_by_name: HashMap<String, (Ty, u32)>,
    lambdas: HashMap<NodeId, &'p Expr>,
    insts: HashMap<InstKey, FnId>,
    slots: Vec<Slot>,
    globals: Vec<(String, Ty)>,
    global_ids: HashMap<String, GlobalId>,
    /// Top-level variable names that some function reads (these become globals).
    global_names: HashSet<String>,
    /// Every name the program body assigns.
    top_names: HashSet<String>,
    main: &'p ast::Block,
    depth: u32,
}

pub const BUILTIN_VALUES: &[&str] = &["stdin", "args", "pi"];

/// Instance key of the program body (not a valid identifier, so it cannot clash).
const MAIN: &str = "$main";

macro_rules! need {
    ($s:expr, $cx:expr, $ty:expr, $span:expr) => {
        match $s.need($cx, $ty, $span)? {
            Some(t) => t,
            None => return Ok($s.unknown($span)),
        }
    };
}

pub fn check(prog: &ast::Program) -> Result<TProgram> {
    let mut c = Checker {
        t: TypeTable::new(),
        fns: HashMap::new(),
        type_by_name: HashMap::new(),
        variant_by_name: HashMap::new(),
        lambdas: HashMap::new(),
        insts: HashMap::new(),
        slots: Vec::new(),
        globals: Vec::new(),
        global_ids: HashMap::new(),
        global_names: HashSet::new(),
        top_names: HashSet::new(),
        main: &prog.main,
        depth: 0,
    };
    c.declare(prog)?;
    let main_id = c.new_slot(InstKey::Fn(MAIN.into(), vec![]), Ty::UNIT);
    c.run_pass(main_id, true)?;
    c.solve()?;
    c.finish(main_id)
}

impl<'p> Checker<'p> {
    // ================================================================ setup

    fn declare(&mut self, prog: &'p ast::Program) -> Result<()> {
        for td in &prog.types {
            if self.type_by_name.contains_key(&td.name) {
                return Err(Diag::new(
                    td.span,
                    format!("type `{}` is defined twice", td.name),
                ));
            }
            let ty = match &td.kind {
                TypeDefKind::Record(_) => {
                    let id = self.t.records.len() as u32;
                    self.t.records.push(RecordDef {
                        name: td.name.clone(),
                        fields: vec![],
                        span: td.span,
                    });
                    self.t.mk(TyKind::Record(id))
                }
                TypeDefKind::Enum(_) => {
                    let id = self.t.enums.len() as u32;
                    self.t.enums.push(crate::types::EnumDef {
                        name: td.name.clone(),
                        variants: vec![],
                        span: td.span,
                    });
                    self.t.mk(TyKind::Enum(id))
                }
            };
            self.type_by_name.insert(td.name.clone(), ty);
        }
        for td in &prog.types {
            let ty = self.type_by_name[&td.name];
            match &td.kind {
                TypeDefKind::Record(fields) => {
                    let fields = self.field_types(fields)?;
                    let TyKind::Record(id) = *self.t.kind(ty) else {
                        unreachable!()
                    };
                    self.t.records[id as usize].fields = fields;
                }
                TypeDefKind::Enum(variants) => {
                    let TyKind::Enum(id) = *self.t.kind(ty) else {
                        unreachable!()
                    };
                    for (i, v) in variants.iter().enumerate() {
                        if self.variant_by_name.contains_key(&v.name)
                            || self.type_by_name.contains_key(&v.name)
                        {
                            return Err(Diag::new(
                                v.span,
                                format!("`{}` is already defined", v.name),
                            ));
                        }
                        self.variant_by_name.insert(v.name.clone(), (ty, i as u32));
                        let fields = self.field_types(&v.fields)?;
                        self.t.enums[id as usize].variants.push(VariantDef {
                            name: v.name.clone(),
                            fields,
                        });
                    }
                }
            }
        }
        for f in &prog.fns {
            if self.fns.insert(&f.name, f).is_some() {
                return Err(Diag::new(
                    f.span,
                    format!("function `{}` is defined twice", f.name),
                ));
            }
            if self.type_by_name.contains_key(&f.name) || self.variant_by_name.contains_key(&f.name)
            {
                return Err(Diag::new(
                    f.span,
                    format!("`{}` is already a type or variant name", f.name),
                ));
            }
        }
        // Index lambdas and find which top-level names functions read.
        let mut free = HashSet::new();
        for f in &prog.fns {
            free.extend(fn_free_names(f));
            for s in &f.body.stmts {
                visit_stmt(s, &mut |e| {
                    if let ExprKind::Lambda { .. } = e.kind {
                        self.lambdas.insert(e.id, e);
                    }
                });
            }
        }
        for s in &prog.main.stmts {
            visit_stmt(s, &mut |e| {
                if let ExprKind::Lambda { .. } = e.kind {
                    self.lambdas.insert(e.id, e);
                }
            });
        }
        let mut assigned = HashSet::new();
        for s in &prog.main.stmts {
            collect_assigned(s, &mut assigned);
        }
        self.global_names = assigned.intersection(&free).cloned().collect();
        self.top_names = assigned;
        Ok(())
    }

    fn field_types(&mut self, fields: &[ast::FieldDef]) -> Result<Vec<(String, Ty)>> {
        let mut out: Vec<(String, Ty)> = Vec::new();
        for f in fields {
            if out.iter().any(|(n, _)| n == &f.name) {
                return Err(Diag::new(
                    f.span,
                    format!("field `{}` is listed twice", f.name),
                ));
            }
            let ty = match &f.ty {
                Some(te) => self.type_expr(te)?,
                None => self.t.fresh_var(false),
            };
            out.push((f.name.clone(), ty));
        }
        Ok(out)
    }

    pub(crate) fn type_expr(&mut self, te: &TypeExpr) -> Result<Ty> {
        Ok(match te {
            TypeExpr::Named(n, span) => match n.as_str() {
                "int" => Ty::INT,
                "float" => Ty::FLOAT,
                "bool" => Ty::BOOL,
                "str" => Ty::STR,
                _ => *self.type_by_name.get(n).ok_or_else(|| {
                    Diag::new(*span, format!("unknown type `{n}`")).help(
                        "types are int, float, bool, str, [T], {K:V}, {T}, (A,B) or a defined type",
                    )
                })?,
            },
            TypeExpr::List(e) => {
                let e = self.type_expr(e)?;
                self.t.list(e)
            }
            TypeExpr::Map(k, v) => {
                let (k, v) = (self.type_expr(k)?, self.type_expr(v)?);
                self.t.map(k, v)
            }
            TypeExpr::Set(e) => {
                let e = self.type_expr(e)?;
                self.t.set(e)
            }
            TypeExpr::Tuple(items) => {
                let items = items
                    .iter()
                    .map(|i| self.type_expr(i))
                    .collect::<Result<Vec<_>>>()?;
                self.t.tuple(items)
            }
        })
    }

    // ================================================================ instances and passes

    fn new_slot(&mut self, key: InstKey, ret: Ty) -> FnId {
        let id = self.slots.len() as FnId;
        self.insts.insert(key.clone(), id);
        self.slots.push(Slot {
            key,
            ret,
            state: SlotState::InProgress,
            tfn: None,
            hints: HashMap::new(),
        });
        id
    }

    /// Check one instance's body. In a soft pass, unknown types mark the instance incomplete.
    fn run_pass(&mut self, id: FnId, soft: bool) -> Result<()> {
        self.depth += 1;
        if self.depth > 200 {
            return Err(Diag::new(Span::default(), "generic instantiation is too deep (a function calls itself with ever-growing types)"));
        }
        let key = self.slots[id as usize].key.clone();
        let ret = self.slots[id as usize].ret;
        let hints = std::mem::take(&mut self.slots[id as usize].hints);
        self.slots[id as usize].state = SlotState::InProgress;
        let mut cx = Cx {
            fn_id: id,
            is_main: false,
            locals: vec![],
            scope: HashMap::new(),
            captures: vec![],
            placeholder: None,
            ret,
            soft,
            incomplete: false,
            loops: 0,
            hints,
            new_hints: vec![],
        };
        let result = match &key {
            InstKey::Fn(name, _) if name == MAIN => {
                cx.is_main = true;
                self.check_main(&mut cx)
            }
            InstKey::Fn(name, args) => self.check_fn(&mut cx, name, args),
            InstKey::Lambda(clo, args) => self.check_lambda(&mut cx, *clo, args),
        };
        self.depth -= 1;
        let tfn = result?;
        let slot = &mut self.slots[id as usize];
        for (node, ty) in cx.new_hints {
            slot.hints.insert(node, ty);
        }
        if cx.incomplete {
            slot.state = SlotState::Incomplete;
            slot.tfn = None;
        } else {
            slot.state = SlotState::Done;
            slot.tfn = Some(tfn);
        }
        Ok(())
    }

    /// Re-check incomplete instances until they are done or stop making progress, then report
    /// whatever is still unknown.
    fn solve(&mut self) -> Result<()> {
        for _ in 0..16 {
            let pending: Vec<FnId> = (0..self.slots.len() as FnId)
                .filter(|&i| self.slots[i as usize].state == SlotState::Incomplete)
                .collect();
            if pending.is_empty() {
                return Ok(());
            }
            let before_binds = self.t.bind_count;
            let before_done = self
                .slots
                .iter()
                .filter(|s| s.state == SlotState::Done)
                .count();
            for id in pending {
                if self.slots[id as usize].state == SlotState::Incomplete {
                    self.run_pass(id, true)?;
                }
            }
            let done = self
                .slots
                .iter()
                .filter(|s| s.state == SlotState::Done)
                .count();
            if self.t.bind_count == before_binds && done == before_done {
                break;
            }
        }
        let pending: Vec<FnId> = (0..self.slots.len() as FnId)
            .filter(|&i| self.slots[i as usize].state != SlotState::Done)
            .collect();
        for id in pending {
            self.run_pass(id, false)?;
        }
        Ok(())
    }

    fn check_main(&mut self, cx: &mut Cx) -> Result<TFn> {
        let main = self.main;
        let body = self.block(cx, main, false)?;
        Ok(TFn {
            name: "main".into(),
            params: vec![],
            env: None,
            ret: Ty::UNIT,
            locals: cx.locals.clone(),
            body,
            span: Span::default(),
        })
    }

    fn check_fn(&mut self, cx: &mut Cx, name: &str, args: &[Ty]) -> Result<TFn> {
        let def = self.fns[name];
        let mut params = Vec::new();
        for (p, &ty) in def.params.iter().zip(args) {
            params.push(self.declare_local(cx, &p.name, ty));
        }
        let body = self.block(cx, &def.body, true)?;
        self.finish_body(cx, &body, def.span, name)?;
        let ret = cx.ret;
        Ok(TFn {
            name: mangle(name, cx.fn_id),
            params,
            env: None,
            ret,
            locals: cx.locals.clone(),
            body,
            span: def.span,
        })
    }

    fn check_lambda(&mut self, cx: &mut Cx, clo: Ty, args: &[Ty]) -> Result<TFn> {
        let TyKind::Closure(cid) = *self.t.kind(clo) else {
            unreachable!()
        };
        let def = self.t.closures[cid as usize].clone();
        let ClosureOrigin::Lambda(node) = def.origin else {
            unreachable!()
        };
        let lambda = self.lambdas[&node];
        let ExprKind::Lambda { params, body } = &lambda.kind else {
            unreachable!()
        };
        cx.captures = def.captures.clone();
        let mut ps = Vec::new();
        match params {
            Some(names) => {
                for ((n, _), &ty) in names.iter().zip(args) {
                    ps.push(self.declare_local(cx, n, ty));
                }
            }
            None if !args.is_empty() => {
                let l = self.declare_local(cx, "_", args[0]);
                cx.placeholder = Some(l);
                ps.push(l);
            }
            None => {}
        }
        let value = self.expr(cx, body)?;
        let block = TBlock {
            stmts: vec![],
            value: Some(Box::new(value)),
        };
        self.finish_body(cx, &block, lambda.span, "lambda")?;
        Ok(TFn {
            name: format!("lambda_{}", cx.fn_id),
            params: ps,
            env: Some(clo),
            ret: cx.ret,
            locals: cx.locals.clone(),
            body: block,
            span: lambda.span,
        })
    }

    /// Unify the body's fall-through value with the function's return type.
    fn finish_body(&mut self, cx: &mut Cx, body: &TBlock, span: Span, name: &str) -> Result<()> {
        let (ty, at) = match &body.value {
            Some(v) => (v.ty, v.span),
            None if block_diverges(body) => return Ok(()),
            None => (Ty::UNIT, span),
        };
        if self.t.unify(cx.ret, ty).is_err() {
            return Err(Diag::new(
                at,
                format!(
                    "`{name}` returns {} here but {} elsewhere",
                    self.t.display(ty),
                    self.t.display(cx.ret)
                ),
            ));
        }
        Ok(())
    }

    /// Instantiate a top-level function for these argument types.
    pub(crate) fn instantiate_fn(
        &mut self,
        name: &str,
        args: &[Ty],
        span: Span,
    ) -> Result<(FnId, Ty)> {
        let def = self.fns[name];
        if def.params.len() != args.len() {
            return Err(Diag::new(
                span,
                format!(
                    "`{name}` takes {} argument(s) but got {}",
                    def.params.len(),
                    args.len()
                ),
            ));
        }
        let mut arg_tys = Vec::new();
        for (p, &a) in def.params.iter().zip(args) {
            let a = if let Some(te) = &p.ty {
                let want = self.type_expr(te)?;
                if self.t.unify(a, want).is_err() {
                    return Err(Diag::new(
                        span,
                        format!(
                            "argument `{}` of `{name}` must be {} but got {}",
                            p.name,
                            self.t.display(want),
                            self.t.display(a)
                        ),
                    ));
                }
                want
            } else {
                a
            };
            self.t.default_numeric(a);
            arg_tys.push(self.t.resolve(a));
        }
        let key = InstKey::Fn(name.to_string(), arg_tys);
        if let Some(&id) = self.insts.get(&key) {
            return Ok((id, self.slots[id as usize].ret));
        }
        let ret = match &def.ret {
            Some(te) => self.type_expr(te)?,
            None => self.t.fresh_var(false),
        };
        let id = self.new_slot(key, ret);
        self.run_pass(id, true)?;
        Ok((id, ret))
    }

    /// Instantiate a closure value's body for these argument types.
    pub(crate) fn call_closure(&mut self, clo: Ty, args: &[Ty], span: Span) -> Result<(FnId, Ty)> {
        let clo = self.t.shallow(clo);
        let TyKind::Closure(cid) = *self.t.kind(clo) else {
            return Err(Diag::new(
                span,
                format!("expected a function but got {}", self.t.display(clo)),
            ));
        };
        let origin = self.t.closures[cid as usize].origin.clone();
        match origin {
            ClosureOrigin::Func(name) => self.instantiate_fn(&name, args, span),
            ClosureOrigin::Lambda(node) => {
                let lam: &'p Expr = self.lambdas[&node];
                let ExprKind::Lambda { params, body } = &lam.kind else {
                    unreachable!()
                };
                let arity = match params {
                    Some(p) => p.len(),
                    None => usize::from(uses_placeholder(body)),
                };
                if arity != args.len() && !(params.is_none() && arity == 0 && args.len() == 1) {
                    return Err(Diag::new(
                        span,
                        format!(
                            "this lambda takes {arity} argument(s) but is called with {}",
                            args.len()
                        ),
                    )
                    .help("use `_` for a single argument or `{a,b->...}` to name several"));
                }
                let mut arg_tys = Vec::new();
                for &a in args {
                    self.t.default_numeric(a);
                    arg_tys.push(self.t.resolve(a));
                }
                let key = InstKey::Lambda(clo, arg_tys);
                if let Some(&id) = self.insts.get(&key) {
                    return Ok((id, self.slots[id as usize].ret));
                }
                let ret = self.t.fresh_var(false);
                let id = self.new_slot(key, ret);
                self.run_pass(id, true)?;
                Ok((id, ret))
            }
        }
    }

    // ================================================================ helpers

    /// The concrete top-level shape of `ty`, or None in a soft pass when it is not known yet.
    pub(crate) fn need(&mut self, cx: &mut Cx, ty: Ty, span: Span) -> Result<Option<Ty>> {
        let t = self.t.shallow(ty);
        if self.t.is_numeric_var(t) {
            self.t.default_numeric(t);
            return Ok(Some(Ty::INT));
        }
        if self.t.unbound_var(t).is_some() {
            if cx.soft {
                cx.incomplete = true;
                return Ok(None);
            }
            return Err(Diag::new(span, "cannot infer the type of this expression")
                .help("write the type where the value starts, e.g. `xs:[int]=[]` or `f(xs:[str])=...`"));
        }
        Ok(Some(t))
    }

    /// Like `need`, but every part of the type must be known (numeric literals default to int).
    pub(crate) fn need_deep(&mut self, cx: &mut Cx, ty: Ty, span: Span) -> Result<Option<Ty>> {
        self.t.default_numeric(ty);
        let r = self.t.resolve(ty);
        if self.t.is_concrete(r) {
            return Ok(Some(r));
        }
        if cx.soft {
            cx.incomplete = true;
            return Ok(None);
        }
        // The last pass: whatever is still unknown is unconstrained and holds no values.
        let _ = span;
        self.t.default_all(r);
        Ok(Some(self.t.resolve(r)))
    }

    pub(crate) fn unknown(&mut self, span: Span) -> TExpr {
        TExpr {
            ty: self.t.fresh_var(false),
            span,
            kind: TExprKind::Unit,
        }
    }

    pub(crate) fn mismatch(&self, span: Span, m: Mismatch, ctx: &str) -> Diag {
        match m {
            Mismatch::Types(a, b) => Diag::new(
                span,
                format!(
                    "{ctx}: expected {} but found {}",
                    self.t.display(a),
                    self.t.display(b)
                ),
            ),
            Mismatch::Numeric(t) => Diag::new(
                span,
                format!("{ctx}: a number cannot be {}", self.t.display(t)),
            ),
            Mismatch::Occurs => Diag::new(
                span,
                format!("{ctx}: this would create an infinitely nested type"),
            ),
        }
    }

    pub(crate) fn unify_at(&mut self, a: Ty, b: Ty, span: Span, ctx: &str) -> Result<()> {
        self.t.unify(a, b).map_err(|m| self.mismatch(span, m, ctx))
    }

    pub(crate) fn mk(&self, ty: Ty, span: Span, kind: TExprKind) -> TExpr {
        TExpr { ty, span, kind }
    }

    fn declare_local(&mut self, cx: &mut Cx, name: &str, ty: Ty) -> LocalId {
        let id = cx.locals.len() as LocalId;
        cx.locals.push((name.to_string(), ty));
        if name != "_" {
            cx.scope.insert(name.to_string(), id);
        }
        id
    }

    fn hidden_local(&mut self, cx: &mut Cx, ty: Ty) -> LocalId {
        let id = cx.locals.len() as LocalId;
        cx.locals.push((format!("$t{id}"), ty));
        id
    }

    fn is_float(&self, t: Ty) -> bool {
        self.t.shallow(t) == Ty::FLOAT
    }

    fn is_intlike(&self, t: Ty) -> bool {
        let s = self.t.shallow(t);
        s == Ty::INT || self.t.is_numeric_var(s)
    }

    fn is_numberish(&self, t: Ty) -> bool {
        self.is_float(t) || self.is_intlike(t)
    }

    /// Make two numeric operands agree: a float on either side turns the other into a float.
    pub(crate) fn promote(
        &mut self,
        a: TExpr,
        b: TExpr,
        span: Span,
        ctx: &str,
    ) -> Result<(TExpr, TExpr)> {
        if self.is_numberish(a.ty)
            && self.is_numberish(b.ty)
            && (self.is_float(a.ty) || self.is_float(b.ty))
        {
            return Ok((self.promote_float(a), self.promote_float(b)));
        }
        self.unify_at(a.ty, b.ty, span, ctx)?;
        Ok((a, b))
    }

    pub(crate) fn promote_float(&mut self, e: TExpr) -> TExpr {
        if self.is_float(e.ty) {
            return e;
        }
        if self.t.is_numeric_var(e.ty) {
            let _ = self.t.unify(e.ty, Ty::FLOAT);
            return e;
        }
        let span = e.span;
        self.mk(Ty::FLOAT, span, TExprKind::ToFloat(Box::new(e)))
    }

    /// Coerce `value` to the type of an existing slot (`int` → `float` is implicit).
    fn coerce_to(&mut self, target: Ty, value: TExpr, ctx: &str) -> Result<TExpr> {
        if self.is_float(target) && self.t.shallow(value.ty) == Ty::INT {
            return Ok(self.promote_float(value));
        }
        let span = value.span;
        self.unify_at(target, value.ty, span, ctx)?;
        Ok(value)
    }

    pub(crate) fn condition(&mut self, cx: &mut Cx, e: &'p Expr) -> Result<TExpr> {
        let te = self.expr(cx, e)?;
        self.truthy(cx, te)
    }

    pub(crate) fn truthy(&mut self, cx: &mut Cx, te: TExpr) -> Result<TExpr> {
        let span = te.span;
        let ty = need!(self, cx, te.ty, span);
        match self.t.kind(ty) {
            TyKind::Bool => Ok(te),
            TyKind::Int
            | TyKind::Float
            | TyKind::Str
            | TyKind::List(_)
            | TyKind::Map(..)
            | TyKind::Set(_) => Ok(self.mk(Ty::BOOL, span, TExprKind::Truthy(Box::new(te)))),
            _ => Err(Diag::new(
                span,
                format!("a condition must be bool, not {}", self.t.display(ty)),
            )),
        }
    }

    // ================================================================ statements

    pub(crate) fn block(
        &mut self,
        cx: &mut Cx,
        b: &'p ast::Block,
        want_value: bool,
    ) -> Result<TBlock> {
        let mut out = TBlock::default();
        let n = b.stmts.len();
        for (i, s) in b.stmts.iter().enumerate() {
            let last = i + 1 == n;
            if last && want_value {
                if let StmtKind::Expr(e) = &s.kind {
                    match &e.kind {
                        ExprKind::If { arms, els } => {
                            match self.if_expr(cx, arms, els.as_ref(), e.span, true)? {
                                Ok(v) => out.value = Some(Box::new(v)),
                                Err(stmt) => out.stmts.push(stmt),
                            }
                        }
                        ExprKind::Match { scrut, arms } => {
                            match self.match_expr(cx, scrut, arms, e.span, true)? {
                                Ok(v) => out.value = Some(Box::new(v)),
                                Err(stmt) => out.stmts.push(stmt),
                            }
                        }
                        _ => out.value = Some(Box::new(self.expr(cx, e)?)),
                    }
                    continue;
                }
            }
            self.stmt(cx, s, &mut out.stmts)?;
        }
        Ok(out)
    }

    fn stmt(&mut self, cx: &mut Cx, s: &'p ast::Stmt, out: &mut Vec<TStmt>) -> Result<()> {
        match &s.kind {
            StmtKind::Expr(e) => match &e.kind {
                ExprKind::If { arms, els } => {
                    let r = self.if_expr(cx, arms, els.as_ref(), e.span, false)?;
                    out.push(match r {
                        Ok(v) => TStmt::Expr(v),
                        Err(stmt) => stmt,
                    });
                }
                ExprKind::Match { scrut, arms } => {
                    let r = self.match_expr(cx, scrut, arms, e.span, false)?;
                    out.push(match r {
                        Ok(v) => TStmt::Expr(v),
                        Err(stmt) => stmt,
                    });
                }
                _ => {
                    let te = self.expr(cx, e)?;
                    out.push(TStmt::Expr(te));
                }
            },
            StmtKind::Assign {
                target,
                op: None,
                value,
            } => self.assign(cx, target, value, out)?,
            StmtKind::Assign {
                target,
                op: Some(op),
                value,
            } => {
                let place = self.place(cx, target)?;
                let v = self.expr(cx, value)?;
                let v = self.compound_value(cx, &place, *op, v, s.span)?;
                out.push(TStmt::Compound(place, *op, v));
            }
            StmtKind::Destructure { targets, value } => {
                let v = self.value_expr(cx, value)?;
                let ty = match self.need(cx, v.ty, v.span)? {
                    Some(t) => t,
                    None => return Ok(()),
                };
                let (items, is_list) = match self.t.kind(ty).clone() {
                    TyKind::Tuple(items) => (items, false),
                    TyKind::List(e) => (vec![e; targets.len()], true),
                    _ => {
                        return Err(Diag::new(
                            v.span,
                            format!(
                                "cannot unpack {} into {} names",
                                self.t.display(ty),
                                targets.len()
                            ),
                        ))
                    }
                };
                if items.len() != targets.len() {
                    return Err(Diag::new(
                        v.span,
                        format!(
                            "cannot unpack a {}-tuple into {} names",
                            items.len(),
                            targets.len()
                        ),
                    ));
                }
                let tmp = self.hidden_local(cx, ty);
                out.push(TStmt::Assign(
                    TPlace {
                        ty,
                        kind: TPlaceKind::Local(tmp),
                    },
                    v,
                ));
                if is_list {
                    // a list must hold exactly as many items as there are names
                    let n = targets.len();
                    let sp = s.span;
                    let list = self.mk(ty, sp, TExprKind::Local(tmp));
                    let len = self.mk(Ty::INT, sp, TExprKind::Builtin(Builtin::Len, vec![list]));
                    let want = self.mk(Ty::INT, sp, TExprKind::Int(n as i64));
                    let cond = self.mk(
                        Ty::BOOL,
                        sp,
                        TExprKind::Binary(BinOp::Ne, Box::new(len), Box::new(want)),
                    );
                    let msg = format!("expected exactly {n} items to unpack");
                    let msg = self.mk(Ty::STR, sp, TExprKind::Str(msg));
                    let fail =
                        self.mk(Ty::NEVER, sp, TExprKind::Builtin(Builtin::Panic, vec![msg]));
                    let body = TBlock {
                        stmts: vec![TStmt::Expr(fail)],
                        value: None,
                    };
                    out.push(TStmt::If(vec![(cond, body)], None));
                }
                for (i, ((name, span), ity)) in targets.iter().zip(items).enumerate() {
                    let base = Box::new(self.mk(ty, *span, TExprKind::Local(tmp)));
                    let get = if is_list {
                        let idx = Box::new(self.mk(Ty::INT, *span, TExprKind::Int(i as i64)));
                        self.mk(ity, *span, TExprKind::Index(base, idx))
                    } else {
                        self.mk(ity, *span, TExprKind::TupleGet(base, i as u32))
                    };
                    self.assign_name(cx, name, *span, get, out)?;
                }
            }
            StmtKind::While { cond, body } => {
                let c = self.condition(cx, cond)?;
                cx.loops += 1;
                let b = self.block(cx, body, false);
                cx.loops -= 1;
                out.push(TStmt::While(c, b?));
            }
            StmtKind::For { vars, iter, body } => {
                let f = self.for_header(cx, vars, iter)?;
                cx.loops += 1;
                let b = self.block(cx, body, false);
                cx.loops -= 1;
                if let Some(f) = f {
                    out.push(TStmt::For(f, b?));
                }
            }
            StmtKind::Break | StmtKind::Continue if cx.loops == 0 => {
                return Err(Diag::new(s.span, "`break`/`continue` outside a loop"));
            }
            StmtKind::Break => out.push(TStmt::Break),
            StmtKind::Continue => out.push(TStmt::Continue),
            StmtKind::Return(_) if cx.is_main => {
                return Err(Diag::new(s.span, "`return` outside a function")
                    .help("use `exit(0)` to stop the program"));
            }
            StmtKind::Return(value) => {
                let v = match value {
                    Some(v) => {
                        let te = self.value_expr(cx, v)?;
                        let ret = cx.ret;
                        let te = if self.is_float(ret) {
                            self.coerce_to(ret, te, "return value")?
                        } else {
                            te
                        };
                        let span = te.span;
                        self.unify_at(ret, te.ty, span, "return value")?;
                        Some(te)
                    }
                    None => {
                        let ret = cx.ret;
                        self.unify_at(ret, Ty::UNIT, s.span, "return without a value")?;
                        None
                    }
                };
                out.push(TStmt::Return(v));
            }
        }
        Ok(())
    }

    /// An expression on the right of `=`/`return`, where block `if`/`match` produce values.
    fn value_expr(&mut self, cx: &mut Cx, e: &'p Expr) -> Result<TExpr> {
        match &e.kind {
            ExprKind::If { arms, els } => {
                match self.if_expr(cx, arms, els.as_ref(), e.span, true)? {
                    Ok(v) => Ok(v),
                    Err(_) => Err(Diag::new(e.span, "this `if` does not produce a value")
                        .help("every branch needs a value and there must be an `else`")),
                }
            }
            ExprKind::Match { scrut, arms } => {
                match self.match_expr(cx, scrut, arms, e.span, true)? {
                    Ok(v) => Ok(v),
                    Err(_) => Err(Diag::new(
                        e.span,
                        "this `match` does not produce a value in every arm",
                    )),
                }
            }
            _ => self.expr(cx, e),
        }
    }

    fn assign(
        &mut self,
        cx: &mut Cx,
        target: &'p Expr,
        value: &'p Expr,
        out: &mut Vec<TStmt>,
    ) -> Result<()> {
        if let ExprKind::Name(name) = &target.kind {
            let v = self.value_expr(cx, value)?;
            return self.assign_name(cx, name, target.span, v, out);
        }
        let place = self.place(cx, target)?;
        let v = self.value_expr(cx, value)?;
        let v = self.coerce_to(place.ty, v, "assignment")?;
        out.push(TStmt::Assign(place, v));
        Ok(())
    }

    fn assign_name(
        &mut self,
        cx: &mut Cx,
        name: &str,
        span: Span,
        v: TExpr,
        out: &mut Vec<TStmt>,
    ) -> Result<()> {
        if name == "_" {
            out.push(TStmt::Expr(v));
            return Ok(());
        }
        if let Some(&id) = cx.scope.get(name) {
            let ty = cx.locals[id as usize].1;
            let v = self.coerce_to(ty, v, &format!("`{name}`"))?;
            out.push(TStmt::Assign(
                TPlace {
                    ty,
                    kind: TPlaceKind::Local(id),
                },
                v,
            ));
            return Ok(());
        }
        if cx.captures.iter().any(|(n, _)| n == name) {
            return Err(Diag::new(
                span,
                format!(
                    "cannot assign `{name}` inside a lambda; lambdas capture values, not variables"
                ),
            ));
        }
        if cx.is_main && self.global_names.contains(name) {
            if let Some(&g) = self.global_ids.get(name) {
                let ty = self.globals[g as usize].1;
                let v = self.coerce_to(ty, v, &format!("`{name}`"))?;
                out.push(TStmt::Assign(
                    TPlace {
                        ty,
                        kind: TPlaceKind::Global(g),
                    },
                    v,
                ));
            } else {
                self.check_storable(v.ty, span)?;
                let g = self.globals.len() as GlobalId;
                self.globals.push((name.to_string(), v.ty));
                self.global_ids.insert(name.to_string(), g);
                out.push(TStmt::Assign(
                    TPlace {
                        ty: v.ty,
                        kind: TPlaceKind::Global(g),
                    },
                    v,
                ));
            }
            return Ok(());
        }
        if !cx.is_main && self.global_ids.contains_key(name) {
            return Err(Diag::new(
                span,
                format!("cannot assign the top-level variable `{name}` inside a function"),
            )
            .help("pass it in and return the new value instead"));
        }
        self.check_storable(v.ty, span)?;
        let id = self.declare_local(cx, name, v.ty);
        let ty = v.ty;
        out.push(TStmt::Assign(
            TPlace {
                ty,
                kind: TPlaceKind::Local(id),
            },
            v,
        ));
        Ok(())
    }

    fn check_storable(&self, ty: Ty, span: Span) -> Result<()> {
        match self.t.kind(self.t.shallow(ty)) {
            TyKind::Unit => Err(Diag::new(
                span,
                "this expression produces no value to store",
            )),
            TyKind::Never => Err(Diag::new(span, "this expression never produces a value")),
            _ => Ok(()),
        }
    }

    fn compound_value(
        &mut self,
        cx: &mut Cx,
        place: &TPlace,
        op: BinOp,
        v: TExpr,
        span: Span,
    ) -> Result<TExpr> {
        let pt = self.t.shallow(place.ty);
        if self.t.unbound_var(pt).is_some() && !self.t.is_numeric_var(pt) {
            // a new map entry (or an element of a list not yet typed) takes the type of what is
            // combined with it: `m[k]+=1` makes the values ints, `m[k]+="x"` strings
            let target = if op == BinOp::Div { Ty::FLOAT } else { v.ty };
            self.unify_at(place.ty, target, span, "compound assignment")?;
        }
        if self.t.is_numeric_var(pt) && (op == BinOp::Div || self.t.shallow(v.ty) == Ty::FLOAT) {
            // an integer literal meeting a float becomes one: `t=0;t+=1.5` makes `t` a float
            self.t.unify(place.ty, Ty::FLOAT).ok();
        }
        let pty = need!(self, cx, place.ty, span);
        let vt = self.t.shallow(v.ty);
        match op {
            BinOp::Add if pty == Ty::STR => {
                self.unify_at(Ty::STR, vt, span, "`+=` on a string")?;
                Ok(v)
            }
            BinOp::Add if matches!(self.t.kind(pty), TyKind::List(_)) => {
                self.unify_at(pty, vt, span, "`+=` on a list")?;
                Ok(v)
            }
            BinOp::Div if self.is_intlike(pty) => {
                Err(Diag::new(span, "`/=` on an int would produce a float")
                    .help("use `//=` for integer division"))
            }
            _ if self.is_numberish(pty) && self.is_numberish(vt) => {
                if self.is_float(pty) {
                    Ok(self.promote_float(v))
                } else if self.is_float(vt) {
                    if self.t.is_numeric_var(place.ty) {
                        self.t.unify(place.ty, Ty::FLOAT).ok();
                        Ok(v)
                    } else {
                        Err(Diag::new(span, "this int variable cannot take a float")
                            .help("start it as a float, e.g. `x=0.0`"))
                    }
                } else {
                    self.unify_at(pty, vt, span, "compound assignment")?;
                    Ok(v)
                }
            }
            _ => Err(Diag::new(
                span,
                format!(
                    "`{}=` is not defined for {}",
                    op.symbol(),
                    self.t.display(pty)
                ),
            )),
        }
    }

    pub(crate) fn place(&mut self, cx: &mut Cx, e: &'p Expr) -> Result<TPlace> {
        match &e.kind {
            ExprKind::Name(n) => {
                if let Some(&id) = cx.scope.get(n.as_str()) {
                    return Ok(TPlace {
                        ty: cx.locals[id as usize].1,
                        kind: TPlaceKind::Local(id),
                    });
                }
                if cx.is_main {
                    if let Some(&g) = self.global_ids.get(n.as_str()) {
                        return Ok(TPlace {
                            ty: self.globals[g as usize].1,
                            kind: TPlaceKind::Global(g),
                        });
                    }
                }
                if cx.captures.iter().any(|(c, _)| c == n) {
                    return Err(Diag::new(e.span, format!("cannot change `{n}` inside a lambda; lambdas capture values, not variables")));
                }
                if self.global_ids.contains_key(n.as_str())
                    || (!cx.is_main && self.top_names.contains(n.as_str()))
                {
                    return Err(Diag::new(
                        e.span,
                        format!("cannot change the top-level variable `{n}` inside a function"),
                    )
                    .help(format!("pass it in and return the new value: `{n}=f({n})`")));
                }
                Err(Diag::new(e.span, format!("unknown variable `{n}`"))
                    .help("a variable must be assigned before it is changed"))
            }
            ExprKind::Method {
                recv,
                name,
                args: None,
                name_span,
            } => {
                let base = self.place(cx, recv)?;
                let bty = match self.need(cx, base.ty, recv.span)? {
                    Some(t) => t,
                    None => {
                        return Ok(TPlace {
                            ty: self.t.fresh_var(false),
                            kind: base.kind,
                        })
                    }
                };
                if let TyKind::Record(r) = *self.t.kind(bty) {
                    if let Some(i) = self.t.records[r as usize]
                        .fields
                        .iter()
                        .position(|f| &f.0 == name)
                    {
                        let fty = self.t.records[r as usize].fields[i].1;
                        return Ok(TPlace {
                            ty: fty,
                            kind: TPlaceKind::Field(Box::new(base), i as u32),
                        });
                    }
                }
                Err(Diag::new(
                    *name_span,
                    format!("{} has no field `{name}`", self.t.display(bty)),
                ))
            }
            ExprKind::Index(base, idx) => {
                let base = self.place(cx, base)?;
                let i = self.expr(cx, idx)?;
                let pt = self.t.shallow(base.ty);
                if self.t.unbound_var(pt).is_some() && !self.t.is_numeric_var(pt) {
                    // assigning into an element of a new slot (`m[a][b]+=1`): a list there would be
                    // empty, so the slot holds a map keyed by the index
                    let v = self.t.fresh_var(false);
                    let m = self.t.map(i.ty, v);
                    self.unify_at(base.ty, m, e.span, "nested map")?;
                }
                let bty = match self.need(cx, base.ty, e.span)? {
                    Some(t) => t,
                    None => {
                        return Ok(TPlace {
                            ty: self.t.fresh_var(false),
                            kind: base.kind,
                        })
                    }
                };
                match self.t.kind(bty).clone() {
                    TyKind::List(elem) => {
                        self.unify_at(Ty::INT, i.ty, i.span, "list index")?;
                        Ok(TPlace {
                            ty: elem,
                            kind: TPlaceKind::Index(Box::new(base), Box::new(i)),
                        })
                    }
                    TyKind::Map(k, v) => {
                        let i = self.coerce_to(k, i, "map key")?;
                        Ok(TPlace {
                            ty: v,
                            kind: TPlaceKind::Index(Box::new(base), Box::new(i)),
                        })
                    }
                    TyKind::Str => Err(Diag::new(e.span, "strings cannot be changed in place")
                        .help("build a new string, e.g. `s=s[:i]+c+s[i+1:]`")),
                    _ => Err(Diag::new(
                        e.span,
                        format!("cannot assign into an element of {}", self.t.display(bty)),
                    )),
                }
            }
            _ => Err(Diag::new(e.span, "cannot assign to this expression")),
        }
    }

    fn for_header(
        &mut self,
        cx: &mut Cx,
        vars: &[(String, Span)],
        iter: &'p Expr,
    ) -> Result<Option<TFor>> {
        let shadowed = |c: &Self, n: &str| c.fns.contains_key(n) || cx.scope.contains_key(n);
        // for i in range(...)
        if let ExprKind::Call { name, args, .. } = &iter.kind {
            if name == "range" && !shadowed(self, "range") && (1..=3).contains(&args.len()) {
                if vars.len() != 1 {
                    return Err(Diag::new(iter.span, "a range yields one value per step"));
                }
                let mut a = Vec::new();
                for x in args {
                    let te = self.expr(cx, x)?;
                    self.unify_at(Ty::INT, te.ty, te.span, "range bound")?;
                    a.push(te);
                }
                let var = self.loop_var(cx, &vars[0], Ty::INT)?;
                let mut it = a.into_iter();
                let (start, end, step) = match args.len() {
                    1 => (
                        self.mk(Ty::INT, iter.span, TExprKind::Int(0)),
                        it.next().unwrap(),
                        None,
                    ),
                    2 => (it.next().unwrap(), it.next().unwrap(), None),
                    _ => (it.next().unwrap(), it.next().unwrap(), it.next()),
                };
                return Ok(Some(TFor::Range {
                    var,
                    start,
                    end,
                    step,
                }));
            }
        }
        // for i,x in xs.enumerate / for k,v in m.items
        if let ExprKind::Method {
            recv,
            name,
            args: None,
            ..
        } = &iter.kind
        {
            if (name == "enumerate" || name == "items") && !self.fns.contains_key(name.as_str()) {
                let src = self.expr(cx, recv)?;
                let sty = match self.need(cx, src.ty, src.span)? {
                    Some(t) => t,
                    None => return Ok(None),
                };
                match (name.as_str(), self.t.kind(sty).clone()) {
                    ("enumerate", TyKind::List(elem)) if vars.len() >= 2 => {
                        let index = self.loop_var(cx, &vars[0], Ty::INT)?;
                        let vs = self.bind_elem(cx, &vars[1..], elem, iter.span)?;
                        return Ok(Some(TFor::Enumerate {
                            index,
                            vars: vs,
                            list: src,
                        }));
                    }
                    ("items", TyKind::Map(k, v)) if vars.len() == 2 => {
                        let key = self.loop_var(cx, &vars[0], k)?;
                        let value = self.loop_var(cx, &vars[1], v)?;
                        return Ok(Some(TFor::Items {
                            key,
                            value,
                            map: src,
                        }));
                    }
                    _ => {
                        let e = self.method_on(cx, src, name, None, iter.span, iter.span)?;
                        return self.for_over(cx, vars, e, iter.span);
                    }
                }
            }
        }
        let e = self.expr(cx, iter)?;
        self.for_over(cx, vars, e, iter.span)
    }

    fn for_over(
        &mut self,
        cx: &mut Cx,
        vars: &[(String, Span)],
        e: TExpr,
        span: Span,
    ) -> Result<Option<TFor>> {
        let ty = match self.need(cx, e.ty, span)? {
            Some(t) => t,
            None => return Ok(None),
        };
        Ok(Some(match self.t.kind(ty).clone() {
            TyKind::List(elem) => TFor::List {
                vars: self.bind_elem(cx, vars, elem, span)?,
                list: e,
            },
            TyKind::Str if vars.len() == 1 => TFor::Str {
                var: self.loop_var(cx, &vars[0], Ty::STR)?,
                s: e,
            },
            TyKind::Map(k, _) if vars.len() == 1 => TFor::Keys {
                var: self.loop_var(cx, &vars[0], k)?,
                map: e,
            },
            TyKind::Map(..) => {
                return Err(Diag::new(span, "iterating a map yields its keys")
                    .help("write `for k,v in m.items:` for key/value pairs"))
            }
            TyKind::Set(elem) if vars.len() == 1 => TFor::Set {
                var: self.loop_var(cx, &vars[0], elem)?,
                set: e,
            },
            _ => {
                return Err(Diag::new(
                    span,
                    format!(
                        "cannot loop over {} with {} variable(s)",
                        self.t.display(ty),
                        vars.len()
                    ),
                ))
            }
        }))
    }

    fn bind_elem(
        &mut self,
        cx: &mut Cx,
        vars: &[(String, Span)],
        elem: Ty,
        span: Span,
    ) -> Result<ForVars> {
        if vars.len() == 1 {
            return Ok(ForVars::One(self.loop_var(cx, &vars[0], elem)?));
        }
        let ety = self.t.shallow(elem);
        let TyKind::Tuple(items) = self.t.kind(ety).clone() else {
            return Err(Diag::new(
                span,
                format!(
                    "cannot unpack {} into {} loop variables",
                    self.t.display(ety),
                    vars.len()
                ),
            ));
        };
        if items.len() != vars.len() {
            return Err(Diag::new(
                span,
                format!(
                    "cannot unpack a {}-tuple into {} loop variables",
                    items.len(),
                    vars.len()
                ),
            ));
        }
        let mut ids = Vec::new();
        for (v, ty) in vars.iter().zip(items) {
            ids.push(self.loop_var(cx, v, ty)?);
        }
        Ok(ForVars::Tuple(ids))
    }

    fn loop_var(&mut self, cx: &mut Cx, (name, span): &(String, Span), ty: Ty) -> Result<LocalId> {
        if let Some(&id) = cx.scope.get(name) {
            let lt = cx.locals[id as usize].1;
            self.unify_at(lt, ty, *span, &format!("loop variable `{name}`"))?;
            return Ok(id);
        }
        if cx.is_main && self.global_names.contains(name) {
            return Err(Diag::new(
                *span,
                format!("loop variable `{name}` is also read by a function; rename one of them"),
            ));
        }
        Ok(self.declare_local(cx, name, ty))
    }

    // ================================================================ if / match

    /// Ok(value) when used as a value, Err(statement) otherwise.
    fn if_expr(
        &mut self,
        cx: &mut Cx,
        arms: &'p [(Expr, ast::Block)],
        els: Option<&'p ast::Block>,
        span: Span,
        want_value: bool,
    ) -> Result<std::result::Result<TExpr, TStmt>> {
        let mut tarms = Vec::new();
        for (c, b) in arms {
            let c = self.condition(cx, c)?;
            tarms.push((c, self.block(cx, b, want_value)?));
        }
        let tels = match els {
            Some(b) => Some(self.block(cx, b, want_value)?),
            None => None,
        };
        if want_value {
            if let Some(else_block) = &tels {
                let blocks: Vec<&TBlock> = tarms
                    .iter()
                    .map(|a| &a.1)
                    .chain(std::iter::once(else_block))
                    .collect();
                if let Some(ty) = self.join_blocks(&blocks) {
                    let tels = tels.unwrap();
                    return Ok(Ok(self.mk(ty, span, TExprKind::If(tarms, tels))));
                }
            }
        }
        Ok(Err(TStmt::If(tarms, tels)))
    }

    /// The common type of value-producing blocks, or None if they do not all produce one value.
    fn join_blocks(&mut self, blocks: &[&TBlock]) -> Option<Ty> {
        let mut ty: Option<Ty> = None;
        let mut any_float = false;
        let mut all_numeric = true;
        for b in blocks {
            match &b.value {
                Some(v) => {
                    let vt = self.t.shallow(v.ty);
                    if vt == Ty::UNIT {
                        return None;
                    }
                    any_float |= vt == Ty::FLOAT;
                    all_numeric &= self.is_numberish(vt) || vt == Ty::NEVER;
                }
                None if block_diverges(b) => {}
                None => return None,
            }
        }
        if any_float && all_numeric {
            return Some(Ty::FLOAT);
        }
        for b in blocks {
            if let Some(v) = &b.value {
                match ty {
                    None => ty = Some(v.ty),
                    Some(t) => {
                        if self.t.unify(t, v.ty).is_err() {
                            return None;
                        }
                        if t == Ty::NEVER {
                            ty = Some(v.ty);
                        }
                    }
                }
            }
        }
        Some(ty.unwrap_or(Ty::NEVER))
    }

    fn match_expr(
        &mut self,
        cx: &mut Cx,
        scrut: &'p Expr,
        arms: &'p [ast::MatchArm],
        span: Span,
        want_value: bool,
    ) -> Result<std::result::Result<TExpr, TStmt>> {
        let s = self.expr(cx, scrut)?;
        let sty = match self.need(cx, s.ty, s.span)? {
            Some(t) => t,
            None => return Ok(Ok(self.unknown(span))),
        };
        let mut tarms = Vec::new();
        for arm in arms {
            let pat = self.pattern(cx, &arm.pat, sty)?;
            let body = self.block(cx, &arm.body, want_value)?;
            tarms.push(TArm { pat, body });
        }
        self.check_exhaustive(sty, arms, span)?;
        if want_value {
            let blocks: Vec<&TBlock> = tarms.iter().map(|a| &a.body).collect();
            if let Some(ty) = self.join_blocks(&blocks) {
                return Ok(Ok(self.mk(ty, span, TExprKind::Match(Box::new(s), tarms))));
            }
        }
        Ok(Err(TStmt::Match(s, tarms)))
    }

    fn pattern(&mut self, cx: &mut Cx, p: &Pattern, ty: Ty) -> Result<TPat> {
        let ty = self.t.shallow(ty);
        Ok(match p {
            Pattern::Wild(_) => TPat::Wild,
            Pattern::Bind(n, span) => {
                if let Some(&id) = cx.scope.get(n.as_str()) {
                    let lt = cx.locals[id as usize].1;
                    self.unify_at(lt, ty, *span, &format!("pattern variable `{n}`"))?;
                    TPat::Bind(id)
                } else {
                    TPat::Bind(self.declare_local(cx, n, ty))
                }
            }
            Pattern::Int(v, span) => {
                self.unify_at(ty, Ty::INT, *span, "pattern")?;
                TPat::Int(*v)
            }
            Pattern::Str(v, span) => {
                self.unify_at(ty, Ty::STR, *span, "pattern")?;
                TPat::Str(v.clone())
            }
            Pattern::Bool(v, span) => {
                self.unify_at(ty, Ty::BOOL, *span, "pattern")?;
                TPat::Bool(*v)
            }
            Pattern::Tuple(items, span) => {
                let TyKind::Tuple(tys) = self.t.kind(ty).clone() else {
                    return Err(Diag::new(
                        *span,
                        format!("tuple pattern used on {}", self.t.display(ty)),
                    ));
                };
                if tys.len() != items.len() {
                    return Err(Diag::new(
                        *span,
                        format!(
                            "pattern has {} items but the tuple has {}",
                            items.len(),
                            tys.len()
                        ),
                    ));
                }
                let mut out = Vec::new();
                for (i, t) in items.iter().zip(tys) {
                    out.push(self.pattern(cx, i, t)?);
                }
                TPat::Tuple(out)
            }
            Pattern::List(items, span) => {
                if self.t.unbound_var(ty).is_some() && !self.t.is_numeric_var(ty) {
                    let e = self.t.fresh_var(false);
                    let lt = self.t.list(e);
                    self.unify_at(ty, lt, *span, "list pattern")?;
                }
                let ty = self.t.shallow(ty);
                let TyKind::List(e) = self.t.kind(ty).clone() else {
                    return Err(Diag::new(
                        *span,
                        format!("list pattern used on {}", self.t.display(ty)),
                    ));
                };
                let mut out = Vec::new();
                for i in items {
                    out.push(self.pattern(cx, i, e)?);
                }
                TPat::List(out)
            }
            Pattern::Variant(name, subs, span) => {
                let Some(&(ety, idx)) = self.variant_by_name.get(name) else {
                    return Err(Diag::new(*span, format!("unknown variant `{name}`")));
                };
                self.unify_at(ty, ety, *span, &format!("variant `{name}`"))?;
                let TyKind::Enum(eid) = *self.t.kind(ety) else {
                    unreachable!()
                };
                let fields: Vec<Ty> = self.t.enums[eid as usize].variants[idx as usize]
                    .fields
                    .iter()
                    .map(|f| f.1)
                    .collect();
                if !subs.is_empty() && subs.len() != fields.len() {
                    return Err(Diag::new(
                        *span,
                        format!(
                            "`{name}` has {} field(s) but the pattern lists {}",
                            fields.len(),
                            subs.len()
                        ),
                    ));
                }
                let mut out = Vec::new();
                for (sp, ft) in subs.iter().zip(fields) {
                    out.push(self.pattern(cx, sp, ft)?);
                }
                TPat::Variant(idx, out)
            }
            Pattern::Or(alts, span) => {
                let mut out = Vec::new();
                for a in alts {
                    if pattern_binds(a) {
                        return Err(Diag::new(*span, "alternatives (`a|b`) cannot bind names"));
                    }
                    out.push(self.pattern(cx, a, ty)?);
                }
                TPat::Or(out)
            }
        })
    }

    fn check_exhaustive(&mut self, ty: Ty, arms: &[ast::MatchArm], span: Span) -> Result<()> {
        if arms.iter().any(|a| irrefutable(&a.pat)) {
            return Ok(());
        }
        match self.t.kind(ty).clone() {
            TyKind::Enum(eid) => {
                let mut covered = HashSet::new();
                for a in arms {
                    covers(&a.pat, &mut covered);
                }
                let missing: Vec<String> = self.t.enums[eid as usize]
                    .variants
                    .iter()
                    .filter(|v| !covered.contains(&v.name))
                    .map(|v| v.name.clone())
                    .collect();
                if missing.is_empty() {
                    return Ok(());
                }
                Err(
                    Diag::new(span, format!("match does not cover {}", missing.join(", ")))
                        .help("add the missing arms or a `_:` arm"),
                )
            }
            TyKind::Bool => {
                let has = |b: bool| {
                    arms.iter()
                        .any(|a| matches!(a.pat, Pattern::Bool(x, _) if x == b))
                };
                if has(true) && has(false) {
                    return Ok(());
                }
                Err(Diag::new(
                    span,
                    "match on bool needs both `true` and `false` arms, or `_`",
                ))
            }
            _ => Err(Diag::new(span, "this match needs a final `_:` arm")),
        }
    }

    // ================================================================ expressions

    pub(crate) fn expr(&mut self, cx: &mut Cx, e: &'p Expr) -> Result<TExpr> {
        let span = e.span;
        match &e.kind {
            ExprKind::Int(n) => {
                let ty = self.t.fresh_var(true);
                Ok(self.mk(ty, span, TExprKind::Int(*n)))
            }
            ExprKind::Float(f) => Ok(self.mk(Ty::FLOAT, span, TExprKind::Float(*f))),
            ExprKind::Bool(b) => Ok(self.mk(Ty::BOOL, span, TExprKind::Bool(*b))),
            ExprKind::Str(pieces) => self.string(cx, pieces, span),
            ExprKind::Name(n) => self.name(cx, n, span),
            ExprKind::Placeholder => match cx.placeholder {
                Some(l) => Ok(self.mk(cx.locals[l as usize].1, span, TExprKind::Local(l))),
                None => Err(Diag::new(
                    span,
                    "`_` can only be used inside a lambda `{...}`",
                )),
            },
            ExprKind::List(items) => {
                if items.is_empty() {
                    let elem = self.hinted_var(cx, e.id);
                    let ty = self.t.list(elem);
                    return Ok(self.mk(ty, span, TExprKind::List(vec![])));
                }
                let mut out: Vec<TExpr> = Vec::new();
                for i in items {
                    out.push(self.expr(cx, i)?);
                }
                let elem = self.unify_all(&mut out, "list element")?;
                let ty = self.t.list(elem);
                Ok(self.mk(ty, span, TExprKind::List(out)))
            }
            ExprKind::Map(entries) => {
                if entries.is_empty() {
                    let (k, v) = (
                        self.hinted_var(cx, e.id),
                        self.hinted_var(cx, e.id + 1_000_000_000),
                    );
                    let ty = self.t.map(k, v);
                    return Ok(self.mk(ty, span, TExprKind::Map(vec![])));
                }
                let mut keys = Vec::new();
                let mut vals = Vec::new();
                for (k, v) in entries {
                    keys.push(self.expr(cx, k)?);
                    vals.push(self.expr(cx, v)?);
                }
                let kt = self.unify_all(&mut keys, "map key")?;
                let vt = self.unify_all(&mut vals, "map value")?;
                let kt_known = need!(self, cx, kt, span);
                if !self.t.supports_hash(kt_known) && self.t.is_concrete(kt_known) {
                    return Err(Diag::new(
                        span,
                        format!("{} cannot be a map key", self.t.display(kt_known)),
                    ));
                }
                let ty = self.t.map(kt, vt);
                Ok(self.mk(
                    ty,
                    span,
                    TExprKind::Map(keys.into_iter().zip(vals).collect()),
                ))
            }
            ExprKind::Tuple(items) => {
                let mut out = Vec::new();
                for i in items {
                    out.push(self.expr(cx, i)?);
                }
                let ty = self.t.tuple(out.iter().map(|x| x.ty).collect());
                Ok(self.mk(ty, span, TExprKind::Tuple(out)))
            }
            ExprKind::Unary(UnOp::Not, inner) => {
                let c = self.condition(cx, inner)?;
                Ok(self.mk(Ty::BOOL, span, TExprKind::Unary(UnOp::Not, Box::new(c))))
            }
            ExprKind::Unary(UnOp::Neg, inner) => {
                let v = self.expr(cx, inner)?;
                if !self.is_numberish(v.ty) {
                    let ty = need!(self, cx, v.ty, span);
                    return Err(Diag::new(
                        span,
                        format!("cannot negate {}", self.t.display(ty)),
                    ));
                }
                Ok(self.mk(v.ty, span, TExprKind::Unary(UnOp::Neg, Box::new(v))))
            }
            ExprKind::Binary(op, a, b) => self.binary(cx, *op, a, b, span),
            ExprKind::Cond(c, a, b) => {
                let c = self.condition(cx, c)?;
                let a = self.expr(cx, a)?;
                let b = self.expr(cx, b)?;
                let (a, b) = self.promote(a, b, span, "both sides of `?:`")?;
                // A diverging branch contributes no value, regardless of which side it is on.
                let ty = if self.t.shallow(a.ty) == Ty::NEVER {
                    b.ty
                } else {
                    a.ty
                };
                Ok(self.mk(
                    ty,
                    span,
                    TExprKind::Cond(Box::new(c), Box::new(a), Box::new(b)),
                ))
            }
            ExprKind::Call {
                name,
                name_span,
                args,
            } => self.call(cx, name, *name_span, args, span),
            ExprKind::Annotate(inner, te) => {
                let ty = self.type_expr(te)?;
                let v = self.expr(cx, inner)?;
                self.coerce_to(ty, v, "the annotated value")
            }
            ExprKind::Apply { callee, args } => {
                let c = self.expr(cx, callee)?;
                let fty = need!(self, cx, c.ty, callee.span);
                if !matches!(self.t.kind(fty), TyKind::Closure(_)) {
                    return Err(Diag::new(
                        callee.span,
                        format!("this is a {}, not a function", self.t.display(fty)),
                    ));
                }
                let targs = self.args(cx, args)?;
                let tys = match self.arg_types(cx, &targs, span)? {
                    Some(t) => t,
                    None => return Ok(self.unknown(span)),
                };
                let (fid, ret) = self.call_closure(fty, &tys, span)?;
                Ok(self.mk(ret, span, TExprKind::CallClosure(fid, Box::new(c), targs)))
            }
            ExprKind::Method {
                recv,
                name,
                name_span,
                args,
            } => self.method(cx, recv, name, *name_span, args.as_deref(), span),
            ExprKind::Index(base, idx) => {
                let b = self.expr(cx, base)?;
                let bty = need!(self, cx, b.ty, span);
                match self.t.kind(bty).clone() {
                    TyKind::List(elem) => {
                        let i = self.expr(cx, idx)?;
                        self.unify_at(Ty::INT, i.ty, i.span, "list index")?;
                        Ok(self.mk(elem, span, TExprKind::Index(Box::new(b), Box::new(i))))
                    }
                    TyKind::Str => {
                        let i = self.expr(cx, idx)?;
                        self.unify_at(Ty::INT, i.ty, i.span, "string index")?;
                        Ok(self.mk(Ty::STR, span, TExprKind::Index(Box::new(b), Box::new(i))))
                    }
                    TyKind::Map(k, v) => {
                        let i = self.expr(cx, idx)?;
                        let i = self.coerce_to(k, i, "map key")?;
                        Ok(self.mk(v, span, TExprKind::Index(Box::new(b), Box::new(i))))
                    }
                    TyKind::Tuple(items) => {
                        let ExprKind::Int(n) = idx.kind else {
                            return Err(Diag::new(
                                idx.span,
                                "tuple index must be a literal number",
                            ));
                        };
                        let n = if n < 0 { n + items.len() as i64 } else { n };
                        if n < 0 || n as usize >= items.len() {
                            return Err(Diag::new(
                                idx.span,
                                format!(
                                    "tuple index out of range (the tuple has {} items)",
                                    items.len()
                                ),
                            ));
                        }
                        Ok(self.mk(
                            items[n as usize],
                            span,
                            TExprKind::TupleGet(Box::new(b), n as u32),
                        ))
                    }
                    _ => Err(Diag::new(
                        span,
                        format!("cannot index {}", self.t.display(bty)),
                    )),
                }
            }
            ExprKind::Slice(base, lo, hi) => {
                let b = self.expr(cx, base)?;
                let bty = need!(self, cx, b.ty, span);
                if !matches!(self.t.kind(bty), TyKind::List(_) | TyKind::Str) {
                    return Err(Diag::new(
                        span,
                        format!("cannot slice {}", self.t.display(bty)),
                    ));
                }
                let mut bound =
                    |c: &mut Self, x: &'p Option<Box<Expr>>| -> Result<Option<Box<TExpr>>> {
                        match x {
                            Some(x) => {
                                let v = c.expr(cx, x)?;
                                c.unify_at(Ty::INT, v.ty, v.span, "slice bound")?;
                                Ok(Some(Box::new(v)))
                            }
                            None => Ok(None),
                        }
                    };
                let lo = bound(self, lo)?;
                let hi = bound(self, hi)?;
                Ok(self.mk(bty, span, TExprKind::Slice(Box::new(b), lo, hi)))
            }
            ExprKind::Lambda { .. } => self.lambda_value(cx, e),
            ExprKind::If { .. } | ExprKind::Match { .. } => self.value_expr(cx, e),
        }
    }

    fn hinted_var(&mut self, cx: &mut Cx, node: NodeId) -> Ty {
        if let Some(&h) = cx.hints.get(&node) {
            return h;
        }
        let v = self.t.fresh_var(false);
        cx.new_hints.push((node, v));
        v
    }

    /// Unify the types of a list of expressions (promoting ints to float if any item is a float).
    fn unify_all(&mut self, items: &mut [TExpr], ctx: &str) -> Result<Ty> {
        let any_float = items.iter().any(|i| self.is_float(i.ty));
        if any_float && items.iter().all(|i| self.is_numberish(i.ty)) {
            for it in items.iter_mut() {
                let e = std::mem::replace(
                    it,
                    TExpr {
                        ty: Ty::UNIT,
                        span: Span::default(),
                        kind: TExprKind::Unit,
                    },
                );
                *it = self.promote_float(e);
            }
            return Ok(Ty::FLOAT);
        }
        let first = items[0].ty;
        for it in items.iter().skip(1) {
            self.unify_at(first, it.ty, it.span, ctx)?;
        }
        Ok(first)
    }

    fn string(&mut self, cx: &mut Cx, pieces: &'p [StrPiece], span: Span) -> Result<TExpr> {
        if let [StrPiece::Lit(s)] = pieces {
            return Ok(self.mk(Ty::STR, span, TExprKind::Str(s.clone())));
        }
        let mut parts = Vec::new();
        for p in pieces {
            match p {
                StrPiece::Lit(s) => parts.push(TInterp::Lit(s.clone())),
                StrPiece::Expr(e, spec) => {
                    let v = self.expr(cx, e)?;
                    let ty = need!(self, cx, v.ty, e.span);
                    if let Some(spec) = spec {
                        crate::format::validate(spec, self.t.kind(ty))
                            .map_err(|m| Diag::new(e.span, m))?;
                    } else if !self.printable(ty) {
                        return Err(Diag::new(
                            e.span,
                            format!("{} cannot be converted to text", self.t.display(ty)),
                        ));
                    }
                    if self.need_deep(cx, ty, e.span)?.is_none() {
                        return Ok(self.unknown(span));
                    }
                    parts.push(TInterp::Val(v, spec.clone()));
                }
            }
        }
        Ok(self.mk(Ty::STR, span, TExprKind::Interp(parts)))
    }

    pub(crate) fn printable(&self, ty: Ty) -> bool {
        !matches!(
            self.t.kind(self.t.shallow(ty)),
            TyKind::Closure(_) | TyKind::Unit | TyKind::Never
        )
    }

    fn name(&mut self, cx: &mut Cx, n: &str, span: Span) -> Result<TExpr> {
        if let Some(&id) = cx.scope.get(n) {
            return Ok(self.mk(cx.locals[id as usize].1, span, TExprKind::Local(id)));
        }
        if let Some(i) = cx.captures.iter().position(|(c, _)| c == n) {
            return Ok(self.mk(cx.captures[i].1, span, TExprKind::Capture(i as u32)));
        }
        if let Some(&g) = self.global_ids.get(n) {
            return Ok(self.mk(self.globals[g as usize].1, span, TExprKind::Global(g)));
        }
        if self.fns.contains_key(n) {
            let ty = self.t.closure(ClosureOrigin::Func(n.to_string()), vec![]);
            return Ok(self.mk(ty, span, TExprKind::MakeClosure(vec![])));
        }
        if let Some(&(ety, idx)) = self.variant_by_name.get(n) {
            let TyKind::Enum(eid) = *self.t.kind(ety) else {
                unreachable!()
            };
            let nfields = self.t.enums[eid as usize].variants[idx as usize]
                .fields
                .len();
            if nfields > 0 {
                return Err(Diag::new(
                    span,
                    format!("variant `{n}` needs {nfields} value(s): `{n}(...)`"),
                ));
            }
            return Ok(self.mk(ety, span, TExprKind::Variant(idx, vec![])));
        }
        if BUILTIN_VALUES.contains(&n) {
            return self
                .builtin_call(cx, n, None, &[], span)
                .map(|o| o.unwrap());
        }
        if self.global_names.contains(n) && !cx.is_main {
            return Err(Diag::new(
                span,
                format!("top-level variable `{n}` is used here before the program assigns it"),
            )
            .help("assign it before the first call of this function"));
        }
        let mut candidates: Vec<&str> = cx.scope.keys().map(|s| s.as_str()).collect();
        candidates.extend(self.fns.keys().copied());
        candidates.extend(crate::check_builtins::BUILTIN_NAMES.iter().copied());
        let mut d = Diag::new(span, format!("unknown name `{n}`"));
        if let Some(help) = crate::check_builtins::python_alias(n) {
            d = d.help(help);
        } else if let Some(best) = closest(n, &candidates) {
            d = d.help(format!("did you mean `{best}`?"));
        }
        Err(d)
    }

    fn lambda_value(&mut self, cx: &mut Cx, e: &'p Expr) -> Result<TExpr> {
        let ExprKind::Lambda { params, body } = &e.kind else {
            unreachable!()
        };
        let mut bound: HashSet<String> = params.iter().flatten().map(|(n, _)| n.clone()).collect();
        bound.insert("_".into());
        let mut free = Vec::new();
        free_names(body, &mut bound, &mut free);
        let mut captures = Vec::new();
        let mut values = Vec::new();
        for n in free {
            let te = if let Some(&id) = cx.scope.get(&n) {
                self.mk(cx.locals[id as usize].1, e.span, TExprKind::Local(id))
            } else if let Some(i) = cx.captures.iter().position(|(c, _)| c == &n) {
                self.mk(cx.captures[i].1, e.span, TExprKind::Capture(i as u32))
            } else if let Some(&g) = self.global_ids.get(&n) {
                // Named functions read global slots; lambdas snapshot them when created.
                self.mk(self.globals[g as usize].1, e.span, TExprKind::Global(g))
            } else {
                continue;
            };
            let ty = match self.need_deep(cx, te.ty, e.span)? {
                Some(t) => t,
                None => return Ok(self.unknown(e.span)),
            };
            captures.push((n, ty));
            values.push(TExpr { ty, ..te });
        }
        let ty = self.t.closure(ClosureOrigin::Lambda(e.id), captures);
        Ok(self.mk(ty, e.span, TExprKind::MakeClosure(values)))
    }

    fn binary(
        &mut self,
        cx: &mut Cx,
        op: BinOp,
        a: &'p Expr,
        b: &'p Expr,
        span: Span,
    ) -> Result<TExpr> {
        use BinOp::*;
        if matches!(op, And | Or) {
            let a = self.condition(cx, a)?;
            let b = self.condition(cx, b)?;
            let kind = if op == And {
                TExprKind::And(Box::new(a), Box::new(b))
            } else {
                TExprKind::Or(Box::new(a), Box::new(b))
            };
            return Ok(self.mk(Ty::BOOL, span, kind));
        }
        let x = self.expr(cx, a)?;
        let y = self.expr(cx, b)?;
        self.binary_typed(cx, op, x, y, span)
    }

    pub(crate) fn binary_typed(
        &mut self,
        cx: &mut Cx,
        op: BinOp,
        x: TExpr,
        y: TExpr,
        span: Span,
    ) -> Result<TExpr> {
        use BinOp::*;
        let bin = |c: &Self, ty: Ty, x: TExpr, y: TExpr| {
            c.mk(ty, span, TExprKind::Binary(op, Box::new(x), Box::new(y)))
        };
        match op {
            In | NotIn => {
                let cty = need!(self, cx, y.ty, span);
                match self.t.kind(cty).clone() {
                    TyKind::List(elem) | TyKind::Set(elem) | TyKind::Map(elem, _) => {
                        let x = self.coerce_to(elem, x, "`in`")?;
                        Ok(bin(self, Ty::BOOL, x, y))
                    }
                    TyKind::Str => {
                        self.unify_at(Ty::STR, x.ty, x.span, "`in` on a string")?;
                        Ok(bin(self, Ty::BOOL, x, y))
                    }
                    _ => Err(Diag::new(
                        span,
                        format!(
                            "`in` needs a list, set, map or string, not {}",
                            self.t.display(cty)
                        ),
                    )),
                }
            }
            Eq | Ne => {
                let (x, y) = self.promote(x, y, span, &format!("`{}`", op.symbol()))?;
                let ty = need!(self, cx, x.ty, span);
                if self.t.is_concrete(ty) && !self.t.supports_eq(ty) {
                    return Err(Diag::new(
                        span,
                        format!("{} values cannot be compared", self.t.display(ty)),
                    ));
                }
                if self.need_deep(cx, ty, span)?.is_none() {
                    return Ok(self.unknown(span));
                }
                Ok(bin(self, Ty::BOOL, x, y))
            }
            Lt | Gt | Le | Ge => {
                let (x, y) = self.promote(x, y, span, &format!("`{}`", op.symbol()))?;
                let ty = need!(self, cx, x.ty, span);
                if self.need_deep(cx, ty, span)?.is_none() {
                    return Ok(self.unknown(span));
                }
                if !self.t.supports_ord(ty) {
                    return Err(Diag::new(
                        span,
                        format!(
                            "{} values cannot be ordered with `{}`",
                            self.t.display(ty),
                            op.symbol()
                        ),
                    ));
                }
                Ok(bin(self, Ty::BOOL, x, y))
            }
            BitAnd | BitOr | BitXor | Shl | Shr => {
                self.unify_at(Ty::INT, x.ty, x.span, &format!("`{}`", op.symbol()))?;
                self.unify_at(Ty::INT, y.ty, y.span, &format!("`{}`", op.symbol()))?;
                Ok(bin(self, Ty::INT, x, y))
            }
            Add | Sub | Mul | Div | FloorDiv | Mod | Pow => {
                let (xt, yt) = (self.t.shallow(x.ty), self.t.shallow(y.ty));
                if self.is_numberish(xt) && self.is_numberish(yt) {
                    if op == Div {
                        let (x, y) = (self.promote_float(x), self.promote_float(y));
                        return Ok(bin(self, Ty::FLOAT, x, y));
                    }
                    let (x, y) = self.promote(x, y, span, &format!("`{}`", op.symbol()))?;
                    let ty = x.ty;
                    return Ok(bin(self, ty, x, y));
                }
                let xt = need!(self, cx, xt, x.span);
                let yt = need!(self, cx, yt, y.span);
                let (xk, yk) = (self.t.kind(xt).clone(), self.t.kind(yt).clone());
                match (op, &xk, &yk) {
                    (Add, TyKind::Str, TyKind::Str) => Ok(bin(self, Ty::STR, x, y)),
                    (Add, TyKind::List(_), TyKind::List(_)) => {
                        self.unify_at(xt, yt, span, "list `+`")?;
                        Ok(bin(self, xt, x, y))
                    }
                    (Mul, TyKind::Str | TyKind::List(_), _) if self.is_intlike(yt) => {
                        self.t.default_numeric(yt);
                        Ok(bin(self, xt, x, y))
                    }
                    (Mul, _, TyKind::Str | TyKind::List(_)) if self.is_intlike(xt) => {
                        self.t.default_numeric(xt);
                        // Preserve source operand order for side effects.
                        Ok(bin(self, yt, x, y))
                    }
                    _ => Err(Diag::new(
                        span,
                        format!(
                            "`{}` is not defined for {} and {}",
                            op.symbol(),
                            self.t.display(xt),
                            self.t.display(yt)
                        ),
                    )
                    .help(if op == Add && (xt == Ty::STR || yt == Ty::STR) {
                        "convert with `str(x)` or use interpolation \"{x}\""
                    } else {
                        "check the operand types"
                    })),
                }
            }
            And | Or => unreachable!(),
        }
    }

    fn call(
        &mut self,
        cx: &mut Cx,
        name: &str,
        name_span: Span,
        args: &'p [Expr],
        span: Span,
    ) -> Result<TExpr> {
        // a local holding a function value
        let local = cx
            .scope
            .get(name)
            .map(|&id| (cx.locals[id as usize].1, TExprKind::Local(id)))
            .or_else(|| {
                cx.captures
                    .iter()
                    .position(|(c, _)| c == name)
                    .map(|i| (cx.captures[i].1, TExprKind::Capture(i as u32)))
            });
        if let Some((fty, kind)) = local {
            let fty = need!(self, cx, fty, name_span);
            if !matches!(self.t.kind(fty), TyKind::Closure(_)) {
                return Err(Diag::new(
                    name_span,
                    format!("`{name}` is a {}, not a function", self.t.display(fty)),
                ));
            }
            let targs = self.args(cx, args)?;
            let tys = match self.arg_types(cx, &targs, span)? {
                Some(t) => t,
                None => return Ok(self.unknown(span)),
            };
            let (fid, ret) = self.call_closure(fty, &tys, span)?;
            let callee = self.mk(fty, name_span, kind);
            return Ok(self.mk(
                ret,
                span,
                TExprKind::CallClosure(fid, Box::new(callee), targs),
            ));
        }
        if self.fns.contains_key(name) {
            let targs = self.args(cx, args)?;
            return self.call_fn(cx, name, targs, span);
        }
        if let Some(&rty) = self.type_by_name.get(name) {
            let TyKind::Record(rid) = *self.t.kind(rty) else {
                return Err(Diag::new(
                    name_span,
                    format!("`{name}` is an enum; construct one of its variants"),
                ));
            };
            let fields: Vec<(String, Ty)> = self.t.records[rid as usize].fields.clone();
            if fields.len() != args.len() {
                return Err(Diag::new(
                    span,
                    format!(
                        "`{name}` has {} field(s) but got {} value(s)",
                        fields.len(),
                        args.len()
                    ),
                ));
            }
            let mut vals = Vec::new();
            for ((fname, fty), a) in fields.into_iter().zip(args) {
                let v = self.expr(cx, a)?;
                vals.push(self.coerce_to(fty, v, &format!("field `{fname}` of `{name}`"))?);
            }
            return Ok(self.mk(rty, span, TExprKind::Record(vals)));
        }
        if let Some(&(ety, idx)) = self.variant_by_name.get(name) {
            let TyKind::Enum(eid) = *self.t.kind(ety) else {
                unreachable!()
            };
            let fields: Vec<(String, Ty)> = self.t.enums[eid as usize].variants[idx as usize]
                .fields
                .clone();
            if fields.len() != args.len() {
                return Err(Diag::new(
                    span,
                    format!(
                        "`{name}` has {} field(s) but got {} value(s)",
                        fields.len(),
                        args.len()
                    ),
                ));
            }
            let mut vals = Vec::new();
            for ((fname, fty), a) in fields.into_iter().zip(args) {
                let v = self.expr(cx, a)?;
                vals.push(self.coerce_to(fty, v, &format!("field `{fname}` of `{name}`"))?);
            }
            return Ok(self.mk(ety, span, TExprKind::Variant(idx, vals)));
        }
        if let Some(e) = self.builtin_call(cx, name, None, args, span)? {
            return Ok(e);
        }
        let mut candidates: Vec<&str> = self.fns.keys().copied().collect();
        candidates.extend(crate::check_builtins::BUILTIN_NAMES.iter().copied());
        let mut d = Diag::new(name_span, format!("unknown function `{name}`"));
        if let Some(help) = crate::check_builtins::python_alias(name) {
            d = d.help(help);
        } else if let Some(best) = closest(name, &candidates) {
            d = d.help(format!("did you mean `{best}`?"));
        }
        Err(d)
    }

    pub(crate) fn args(&mut self, cx: &mut Cx, args: &'p [Expr]) -> Result<Vec<TExpr>> {
        args.iter().map(|a| self.expr(cx, a)).collect()
    }

    fn arg_types(&mut self, cx: &mut Cx, args: &[TExpr], span: Span) -> Result<Option<Vec<Ty>>> {
        let mut tys = Vec::new();
        for a in args {
            match self.need_deep(cx, a.ty, span)? {
                Some(t) => tys.push(t),
                None => return Ok(None),
            }
        }
        Ok(Some(tys))
    }

    pub(crate) fn call_fn(
        &mut self,
        cx: &mut Cx,
        name: &str,
        targs: Vec<TExpr>,
        span: Span,
    ) -> Result<TExpr> {
        let tys = match self.arg_types(cx, &targs, span)? {
            Some(t) => t,
            None => return Ok(self.unknown(span)),
        };
        let (fid, ret) = self.instantiate_fn(name, &tys, span)?;
        // annotated float parameters accept ints
        let def = self.fns[name];
        let mut out = Vec::new();
        for (p, a) in def.params.iter().zip(targs) {
            if p.ty.is_some() && self.t.shallow(a.ty) == Ty::INT {
                let want = self.type_expr(p.ty.as_ref().unwrap())?;
                if want == Ty::FLOAT {
                    out.push(self.promote_float(a));
                    continue;
                }
            }
            out.push(a);
        }
        Ok(self.mk(ret, span, TExprKind::Call(fid, out)))
    }

    fn method(
        &mut self,
        cx: &mut Cx,
        recv: &'p Expr,
        name: &str,
        name_span: Span,
        args: Option<&'p [Expr]>,
        span: Span,
    ) -> Result<TExpr> {
        if crate::check_builtins::MUTATING.contains(&name) && !self.fns.contains_key(name) {
            if let Some(e) = self.builtin_call(cx, name, Some(recv), args.unwrap_or(&[]), span)? {
                return Ok(e);
            }
        }
        let r = self.expr(cx, recv)?;
        if args.is_none() {
            if let Some(rty) = self.need(cx, r.ty, recv.span)? {
                if let TyKind::Record(rid) = *self.t.kind(rty) {
                    if let Some(i) = self.t.records[rid as usize]
                        .fields
                        .iter()
                        .position(|f| f.0 == name)
                    {
                        let fty = self.t.records[rid as usize].fields[i].1;
                        return Ok(self.mk(fty, span, TExprKind::Field(Box::new(r), i as u32)));
                    }
                }
            } else {
                return Ok(self.unknown(span));
            }
        }
        let targs = match args {
            Some(a) => self.args(cx, a)?,
            None => vec![],
        };
        self.method_on(cx, r, name, Some(targs), name_span, span)
    }

    /// `recv.name(args)` once the receiver is checked: a user function or a builtin.
    pub(crate) fn method_on(
        &mut self,
        cx: &mut Cx,
        r: TExpr,
        name: &str,
        targs: Option<Vec<TExpr>>,
        name_span: Span,
        span: Span,
    ) -> Result<TExpr> {
        let recv_ty = r.ty;
        let mut all = vec![r];
        all.extend(targs.unwrap_or_default());
        if self.fns.contains_key(name) {
            return self.call_fn(cx, name, all, span);
        }
        if let Some(e) = self.builtin_typed(cx, name, all, span)? {
            return Ok(e);
        }
        let mut d = Diag::new(name_span, format!("no field or function named `{name}`"));
        // a record's own fields are the likeliest intent
        let rty = self.t.shallow(recv_ty);
        let fields: Vec<String> = match self.t.kind(rty) {
            TyKind::Record(r) => self.t.records[*r as usize]
                .fields
                .iter()
                .map(|f| f.0.clone())
                .collect(),
            _ => Vec::new(),
        };
        let field_refs: Vec<&str> = fields.iter().map(|s| s.as_str()).collect();
        let mut candidates: Vec<&str> = self.fns.keys().copied().collect();
        candidates.extend(crate::check_builtins::BUILTIN_NAMES.iter().copied());
        if let Some(help) = crate::check_builtins::python_alias(name) {
            d = d.help(help);
        } else if let Some(best) = closest(name, &field_refs) {
            d = d.help(format!("did you mean the field `{best}`?"));
        } else if !fields.is_empty() {
            d = d.help(format!(
                "{} has the fields {}",
                self.t.display(rty),
                fields
                    .iter()
                    .map(|f| format!("`{f}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        } else if let Some(best) = closest(name, &candidates) {
            d = d.help(format!("did you mean `{best}`?"));
        }
        Err(d)
    }

    // ================================================================ finishing

    fn finish(mut self, main_id: FnId) -> Result<TProgram> {
        for r in 0..self.t.records.len() {
            for f in 0..self.t.records[r].fields.len() {
                let ty = self.t.records[r].fields[f].1;
                self.t.default_numeric(ty);
                let ty = self.t.resolve(ty);
                if !self.t.is_concrete(ty) {
                    let rec = &self.t.records[r];
                    return Err(Diag::new(
                        rec.span,
                        format!(
                            "cannot infer the type of field `{}` of `{}`",
                            rec.fields[f].0, rec.name
                        ),
                    )
                    .help("annotate it, e.g. `type P(x:float)`"));
                }
                self.t.records[r].fields[f].1 = ty;
            }
        }
        for e in 0..self.t.enums.len() {
            for v in 0..self.t.enums[e].variants.len() {
                for f in 0..self.t.enums[e].variants[v].fields.len() {
                    let ty = self.t.enums[e].variants[v].fields[f].1;
                    self.t.default_numeric(ty);
                    let ty = self.t.resolve(ty);
                    if !self.t.is_concrete(ty) {
                        let en = &self.t.enums[e];
                        return Err(Diag::new(
                            en.span,
                            format!(
                                "cannot infer the type of a field of variant `{}`",
                                en.variants[v].name
                            ),
                        )
                        .help("annotate it, e.g. `type E=A(x:int)`"));
                    }
                    self.t.enums[e].variants[v].fields[f].1 = ty;
                }
            }
        }
        // records may not contain themselves by value
        for r in 0..self.t.records.len() {
            let me = self.t.mk(TyKind::Record(r as u32));
            let mut seen = HashSet::new();
            if self.contains_by_value(me, me, &mut seen, true) {
                let rec = &self.t.records[r];
                return Err(
                    Diag::new(rec.span, format!("record `{}` contains itself", rec.name))
                        .help("use an enum variant or a list for recursive data"),
                );
            }
        }
        let mut fns = Vec::new();
        let mut zonker = Zonk { t: &mut self.t };
        for slot in self.slots.iter_mut() {
            let mut f = slot
                .tfn
                .take()
                .expect("all instances are complete after solve");
            zonker.tfn(&mut f);
            fns.push(f);
        }
        let globals = self
            .globals
            .iter()
            .map(|(n, t)| (n.clone(), zonker.ty(*t)))
            .collect();
        Ok(TProgram {
            types: self.t,
            fns,
            main: main_id,
            globals,
        })
    }

    fn contains_by_value(&self, ty: Ty, target: Ty, seen: &mut HashSet<Ty>, top: bool) -> bool {
        if !top && ty == target {
            return true;
        }
        if !seen.insert(ty) {
            return false;
        }
        match self.t.kind(ty) {
            TyKind::Record(r) => self.t.records[*r as usize]
                .fields
                .iter()
                .any(|f| self.contains_by_value(f.1, target, seen, false)),
            TyKind::Tuple(items) => items
                .iter()
                .any(|&i| self.contains_by_value(i, target, seen, false)),
            _ => false,
        }
    }
}

// ==================================================================== zonking

/// Replaces every type in a function with its fully resolved form.
struct Zonk<'a> {
    t: &'a mut TypeTable,
}

impl Zonk<'_> {
    fn ty(&mut self, t: Ty) -> Ty {
        self.t.default_numeric(t);
        let r = self.t.resolve(t);
        if self.t.unbound_var(r).is_some() {
            // An unconstrained value that is never used concretely (e.g. an empty list that is only
            // printed for its length); any element type works, so pick int.
            let _ = self.t.unify(r, Ty::INT);
            return Ty::INT;
        }
        if !self.t.is_concrete(r) {
            self.t.default_all(r);
            return self.t.resolve(r);
        }
        r
    }

    fn tfn(&mut self, f: &mut TFn) {
        f.ret = self.ty(f.ret);
        for l in f.locals.iter_mut() {
            l.1 = self.ty(l.1);
        }
        self.block(&mut f.body);
    }

    fn block(&mut self, b: &mut TBlock) {
        for s in b.stmts.iter_mut() {
            self.stmt(s);
        }
        if let Some(v) = b.value.as_mut() {
            self.expr(v);
        }
    }

    fn place(&mut self, p: &mut TPlace) {
        p.ty = self.ty(p.ty);
        match &mut p.kind {
            TPlaceKind::Field(b, _) => self.place(b),
            TPlaceKind::Index(b, i) => {
                self.place(b);
                self.expr(i);
            }
            _ => {}
        }
    }

    fn stmt(&mut self, s: &mut TStmt) {
        match s {
            TStmt::Expr(e) => self.expr(e),
            TStmt::Assign(p, e) | TStmt::Compound(p, _, e) => {
                self.place(p);
                self.expr(e);
            }
            TStmt::If(arms, els) => {
                for (c, b) in arms {
                    self.expr(c);
                    self.block(b);
                }
                if let Some(b) = els {
                    self.block(b);
                }
            }
            TStmt::While(c, b) => {
                self.expr(c);
                self.block(b);
            }
            TStmt::For(f, b) => {
                match f {
                    TFor::Range {
                        start, end, step, ..
                    } => {
                        self.expr(start);
                        self.expr(end);
                        if let Some(s) = step {
                            self.expr(s);
                        }
                    }
                    TFor::List { list: e, .. }
                    | TFor::Enumerate { list: e, .. }
                    | TFor::Str { s: e, .. }
                    | TFor::Keys { map: e, .. }
                    | TFor::Items { map: e, .. }
                    | TFor::Set { set: e, .. } => self.expr(e),
                }
                self.block(b);
            }
            TStmt::Match(e, arms) => {
                self.expr(e);
                for a in arms {
                    self.block(&mut a.body);
                }
            }
            TStmt::Return(Some(e)) => self.expr(e),
            _ => {}
        }
    }

    fn expr(&mut self, e: &mut TExpr) {
        e.ty = self.ty(e.ty);
        match &mut e.kind {
            TExprKind::Interp(parts) => {
                for p in parts {
                    if let TInterp::Val(v, _) = p {
                        self.expr(v);
                    }
                }
            }
            TExprKind::List(items)
            | TExprKind::Tuple(items)
            | TExprKind::Record(items)
            | TExprKind::Variant(_, items)
            | TExprKind::Call(_, items)
            | TExprKind::MakeClosure(items)
            | TExprKind::Builtin(_, items) => items.iter_mut().for_each(|i| self.expr(i)),
            TExprKind::Map(entries) => {
                for (k, v) in entries {
                    self.expr(k);
                    self.expr(v);
                }
            }
            TExprKind::Field(b, _)
            | TExprKind::TupleGet(b, _)
            | TExprKind::Unary(_, b)
            | TExprKind::ToFloat(b)
            | TExprKind::Truthy(b) => self.expr(b),
            TExprKind::Binary(_, a, b)
            | TExprKind::And(a, b)
            | TExprKind::Or(a, b)
            | TExprKind::Index(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            TExprKind::Cond(c, a, b) => {
                self.expr(c);
                self.expr(a);
                self.expr(b);
            }
            TExprKind::CallClosure(_, c, args) => {
                self.expr(c);
                args.iter_mut().for_each(|i| self.expr(i));
            }
            TExprKind::BuiltinMut(_, p, args) => {
                self.place(p);
                args.iter_mut().for_each(|i| self.expr(i));
            }
            TExprKind::Slice(b, lo, hi) => {
                self.expr(b);
                if let Some(x) = lo {
                    self.expr(x);
                }
                if let Some(x) = hi {
                    self.expr(x);
                }
            }
            TExprKind::If(arms, els) => {
                for (c, b) in arms {
                    self.expr(c);
                    self.block(b);
                }
                self.block(els);
            }
            TExprKind::Match(s, arms) => {
                self.expr(s);
                for a in arms {
                    self.block(&mut a.body);
                }
            }
            _ => {}
        }
    }
}

// ==================================================================== AST utilities

fn mangle(name: &str, id: FnId) -> String {
    format!("f_{name}_{id}")
}

pub(crate) fn block_diverges(b: &TBlock) -> bool {
    b.value.is_none() && b.stmts.last().is_some_and(stmt_diverges)
}

fn stmt_diverges(s: &TStmt) -> bool {
    match s {
        TStmt::Return(_) | TStmt::Break | TStmt::Continue => true,
        TStmt::If(arms, Some(els)) => {
            arms.iter().all(|(_, b)| block_diverges(b)) && block_diverges(els)
        }
        TStmt::Match(_, arms) => !arms.is_empty() && arms.iter().all(|a| block_diverges(&a.body)),
        TStmt::Expr(e) => e.ty == Ty::NEVER,
        TStmt::While(c, body) => matches!(c.kind, TExprKind::Bool(true)) && !contains_break(body),
        _ => false,
    }
}

fn contains_break(b: &TBlock) -> bool {
    b.stmts.iter().any(|s| match s {
        TStmt::Break => true,
        TStmt::If(arms, els) => {
            arms.iter().any(|(_, b)| contains_break(b)) || els.as_ref().is_some_and(contains_break)
        }
        TStmt::Match(_, arms) => arms.iter().any(|a| contains_break(&a.body)),
        _ => false,
    })
}

fn irrefutable(p: &Pattern) -> bool {
    match p {
        Pattern::Wild(_) | Pattern::Bind(..) => true,
        Pattern::Tuple(items, _) => items.iter().all(irrefutable),
        Pattern::Or(alts, _) => alts.iter().any(irrefutable),
        _ => false,
    }
}

fn covers(p: &Pattern, out: &mut HashSet<String>) {
    match p {
        Pattern::Variant(name, subs, _) if subs.iter().all(irrefutable) => {
            out.insert(name.clone());
        }
        Pattern::Or(alts, _) => alts.iter().for_each(|a| covers(a, out)),
        _ => {}
    }
}

fn pattern_binds(p: &Pattern) -> bool {
    match p {
        Pattern::Bind(..) => true,
        Pattern::Variant(_, subs, _)
        | Pattern::Tuple(subs, _)
        | Pattern::List(subs, _)
        | Pattern::Or(subs, _) => subs.iter().any(pattern_binds),
        _ => false,
    }
}

/// Whether a lambda body uses the implicit parameter `_` (not counting nested lambdas).
pub(crate) fn uses_placeholder(e: &Expr) -> bool {
    let mut found = false;
    visit_expr_shallow(e, &mut |x| {
        if matches!(x.kind, ExprKind::Placeholder) {
            found = true;
        }
    });
    found
}

/// Visit `e` and its sub-expressions, without entering nested lambdas.
fn visit_expr_shallow<'e>(e: &'e Expr, f: &mut dyn FnMut(&'e Expr)) {
    f(e);
    if matches!(e.kind, ExprKind::Lambda { .. }) {
        return;
    }
    for_each_child(e, &mut |c| visit_expr_shallow(c, f));
}

/// Visit every expression in a statement (including inside lambdas).
pub(crate) fn visit_stmt<'e>(s: &'e ast::Stmt, f: &mut dyn FnMut(&'e Expr)) {
    match &s.kind {
        StmtKind::Expr(e) => visit_expr(e, f),
        StmtKind::Assign { target, value, .. } => {
            visit_expr(target, f);
            visit_expr(value, f);
        }
        StmtKind::Destructure { value, .. } => visit_expr(value, f),
        StmtKind::While { cond, body } => {
            visit_expr(cond, f);
            body.stmts.iter().for_each(|s| visit_stmt(s, f));
        }
        StmtKind::For { iter, body, .. } => {
            visit_expr(iter, f);
            body.stmts.iter().for_each(|s| visit_stmt(s, f));
        }
        StmtKind::Return(Some(e)) => visit_expr(e, f),
        _ => {}
    }
}

fn visit_expr<'e>(e: &'e Expr, f: &mut dyn FnMut(&'e Expr)) {
    f(e);
    for_each_child(e, &mut |c| visit_expr(c, f));
    match &e.kind {
        ExprKind::If { arms, els } => {
            for (_, b) in arms {
                b.stmts.iter().for_each(|s| visit_stmt(s, f));
            }
            if let Some(b) = els {
                b.stmts.iter().for_each(|s| visit_stmt(s, f));
            }
        }
        ExprKind::Match { arms, .. } => {
            for a in arms {
                a.body.stmts.iter().for_each(|s| visit_stmt(s, f));
            }
        }
        _ => {}
    }
}

/// Direct child expressions (block bodies of if/match are not included).
fn for_each_child<'e>(e: &'e Expr, f: &mut dyn FnMut(&'e Expr)) {
    match &e.kind {
        ExprKind::Str(pieces) => {
            for p in pieces {
                if let StrPiece::Expr(x, _) = p {
                    f(x);
                }
            }
        }
        ExprKind::List(items) | ExprKind::Tuple(items) => items.iter().for_each(&mut *f),
        ExprKind::Call { args, .. } => args.iter().for_each(&mut *f),
        ExprKind::Apply { callee, args } => {
            f(callee);
            args.iter().for_each(&mut *f);
        }
        ExprKind::Annotate(x, _) => f(x),
        ExprKind::Map(entries) => {
            for (k, v) in entries {
                f(k);
                f(v);
            }
        }
        ExprKind::Unary(_, x) => f(x),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            f(a);
            f(b);
        }
        ExprKind::Cond(c, a, b) => {
            f(c);
            f(a);
            f(b);
        }
        ExprKind::Method { recv, args, .. } => {
            f(recv);
            if let Some(a) = args {
                a.iter().for_each(&mut *f);
            }
        }
        ExprKind::Slice(b, lo, hi) => {
            f(b);
            if let Some(x) = lo {
                f(x);
            }
            if let Some(x) = hi {
                f(x);
            }
        }
        ExprKind::Lambda { body, .. } => f(body),
        ExprKind::If { arms, .. } => arms.iter().for_each(|(c, _)| f(c)),
        ExprKind::Match { scrut, .. } => f(scrut),
        _ => {}
    }
}

/// Names a lambda body reads that it does not bind itself, in first-use order.
fn free_names(e: &Expr, bound: &mut HashSet<String>, out: &mut Vec<String>) {
    match &e.kind {
        ExprKind::Name(n) | ExprKind::Call { name: n, .. } => {
            if !bound.contains(n) && !out.contains(n) {
                out.push(n.clone());
            }
        }
        _ => {}
    }
    if let ExprKind::Lambda { params, body } = &e.kind {
        let added: Vec<String> = params
            .iter()
            .flatten()
            .map(|(n, _)| n.clone())
            .filter(|n| bound.insert(n.clone()))
            .collect();
        free_names(body, bound, out);
        for n in added {
            bound.remove(&n);
        }
        return;
    }
    for_each_child(e, &mut |c| free_names(c, bound, out));
}

/// Names a function reads that are not its parameters or its own locals (candidate globals).
fn fn_free_names(f: &FnDef) -> HashSet<String> {
    let mut bound: HashSet<String> = f.params.iter().map(|p| p.name.clone()).collect();
    for s in &f.body.stmts {
        collect_assigned(s, &mut bound);
        visit_stmt(s, &mut |e| {
            if let ExprKind::Match { arms, .. } = &e.kind {
                for a in arms {
                    pattern_names(&a.pat, &mut bound);
                }
            }
        });
    }
    let mut out = Vec::new();
    fn stmt(s: &ast::Stmt, bound: &mut HashSet<String>, out: &mut Vec<String>) {
        let expr = |e: &Expr, bound: &mut HashSet<String>, out: &mut Vec<String>| {
            free_names(e, bound, out);
            let blocks: Vec<&ast::Block> = match &e.kind {
                ExprKind::If { arms, els } => arms.iter().map(|a| &a.1).chain(els.iter()).collect(),
                ExprKind::Match { arms, .. } => arms.iter().map(|a| &a.body).collect(),
                _ => vec![],
            };
            for b in blocks {
                b.stmts.iter().for_each(|s| stmt(s, bound, out));
            }
        };
        match &s.kind {
            StmtKind::Expr(e) | StmtKind::Return(Some(e)) => expr(e, bound, out),
            StmtKind::Assign { target, value, .. } => {
                expr(target, bound, out);
                expr(value, bound, out);
            }
            StmtKind::Destructure { value, .. } => expr(value, bound, out),
            StmtKind::While { cond, body } => {
                expr(cond, bound, out);
                body.stmts.iter().for_each(|s| stmt(s, bound, out));
            }
            StmtKind::For { iter, body, .. } => {
                expr(iter, bound, out);
                body.stmts.iter().for_each(|s| stmt(s, bound, out));
            }
            _ => {}
        }
    }
    for s in &f.body.stmts {
        stmt(s, &mut bound, &mut out);
    }
    out.into_iter().collect()
}

fn pattern_names(p: &Pattern, out: &mut HashSet<String>) {
    match p {
        Pattern::Bind(n, _) => {
            out.insert(n.clone());
        }
        Pattern::Variant(_, subs, _)
        | Pattern::Tuple(subs, _)
        | Pattern::List(subs, _)
        | Pattern::Or(subs, _) => subs.iter().for_each(|s| pattern_names(s, out)),
        _ => {}
    }
}

fn collect_assigned(s: &ast::Stmt, out: &mut HashSet<String>) {
    match &s.kind {
        StmtKind::Assign {
            target: Expr {
                kind: ExprKind::Name(n),
                ..
            },
            ..
        } => {
            out.insert(n.clone());
        }
        StmtKind::Destructure { targets, .. } => {
            for (n, _) in targets {
                out.insert(n.clone());
            }
        }
        StmtKind::For { vars, body, .. } => {
            for (n, _) in vars {
                out.insert(n.clone());
            }
            body.stmts.iter().for_each(|s| collect_assigned(s, out));
        }
        StmtKind::While { body, .. } => body.stmts.iter().for_each(|s| collect_assigned(s, out)),
        StmtKind::Expr(Expr {
            kind: ExprKind::If { arms, els },
            ..
        }) => {
            for (_, b) in arms {
                b.stmts.iter().for_each(|s| collect_assigned(s, out));
            }
            if let Some(b) = els {
                b.stmts.iter().for_each(|s| collect_assigned(s, out));
            }
        }
        StmtKind::Expr(Expr {
            kind: ExprKind::Match { arms, .. },
            ..
        }) => {
            for a in arms {
                a.body.stmts.iter().for_each(|s| collect_assigned(s, out));
            }
        }
        _ => {}
    }
}

/// The candidate with the smallest edit distance to `name`, if it is close enough to suggest.
pub(crate) fn closest<'a>(name: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let dist = |a: &str, b: &str| {
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let mut prev: Vec<usize> = (0..=b.len()).collect();
        for i in 1..=a.len() {
            let mut cur = vec![i; b.len() + 1];
            for j in 1..=b.len() {
                cur[j] = (prev[j] + 1)
                    .min(cur[j - 1] + 1)
                    .min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
            }
            prev = cur;
        }
        prev[b.len()]
    };
    // a shared prefix of 3+ characters also counts (`lenght` -> `len`, `items_` -> `items`)
    let prefix = |c: &str| {
        let n = name
            .chars()
            .zip(c.chars())
            .take_while(|(a, b)| a == b)
            .count();
        n >= 3 && (n == c.chars().count() || n == name.chars().count())
    };
    candidates
        .iter()
        .filter(|c| **c != name)
        .map(|c| (if prefix(c) { 1 } else { dist(name, c) }, *c))
        .filter(|(d, c)| *d <= 2.max(name.len() / 3) && *d < c.len())
        .min()
        .map(|(_, c)| c)
}
