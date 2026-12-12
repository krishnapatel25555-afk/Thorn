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
use crate::types::{ClosureOrigin, Mismatch, Num, RecordDef, Ty, TyKind, TypeTable, VariantDef};
use std::collections::{HashMap, HashSet};

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum InstKey {
    Fn(String, Vec<Ty>),
    Lambda(Ty, Vec<Ty>),
    /// v1: an instance that calls the function value it gets as environment, so builtins that
    /// take a lambda (`xs.map(f)`) also take a function value.
    Adapter(Ty),
}

/// Offset of a function site's hint key from its node's id (see `Checker::site`).
const SITE_HINT: NodeId = 2_000_000_000;

/// How many times function sites may turn into function values before the checker gives up.
const MAX_PROMOTIONS: u64 = 10_000;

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum LoopScope {
    Outside,
    Body,
    WhileCondition,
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
    loop_scope: LoopScope,
    hints: HashMap<NodeId, Ty>,
    new_hints: Vec<(NodeId, Ty)>,
    /// Success and error types when this function returns a result (v1): it uses `?` or
    /// returns `Err(...)`, and its plain return values are successes.
    fallible: Option<(Ty, Ty)>,
}

impl Cx {
    fn with_loop_scope<T>(
        &mut self,
        scope: LoopScope,
        f: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        let previous = std::mem::replace(&mut self.loop_scope, scope);
        let result = f(self);
        self.loop_scope = previous;
        result
    }
}

pub(crate) struct Checker<'p> {
    bindings: &'p [crate::native::Binding],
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
    /// Spans before this offset are the main file's (see `ast::Program::main_end`).
    main_end: u32,
    /// The original per-file import spellings, retained only for actionable diagnostics.
    main_uses: &'p [ast::Use],
    module_uses: &'p [(u32, Vec<ast::Use>)],
    depth: u32,
    /// `--v1`: errors as values, `&` parameters, fixed-width numbers, modules.
    pub(crate) v1: bool,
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

pub fn check(prog: &ast::Program, opts: crate::Options) -> Result<TProgram> {
    let (mut c, main_id) = start(prog, opts)?;
    c.solve()?;
    c.finish(main_id)
}

/// Public functions checked at their declared parameter types, and those for which
/// only actual call sites can provide types. A generic may have some checked instances.
#[derive(Default)]
pub struct LibraryReport {
    pub checked: Vec<String>,
    pub generic: Vec<String>,
}

/// Add roots only for an explicit v1 library check. Never pass the resulting
/// instances to code generation or change the roots of an application build.
pub(crate) fn check_library(prog: &ast::Program) -> Result<LibraryReport> {
    let (mut c, main_id) = start(prog, crate::Options { v1: true })?;
    let mut report = LibraryReport::default();
    // Walk in source order, including dependency modules before their users.
    for f in &prog.fns {
        if short_name(&f.name).starts_with('_') {
            continue;
        }
        let Some(params) = f
            .params
            .iter()
            .map(|p| p.ty.as_ref())
            .collect::<Option<Vec<_>>>()
        else {
            report.generic.push(f.name.clone());
            continue;
        };
        let args = params
            .into_iter()
            .map(|ty| c.type_expr(ty))
            .collect::<Result<Vec<_>>>()?;
        c.instantiate_fn(&f.name, &args, f.span)?;
        report.checked.push(f.name.clone());
    }
    c.solve()?;
    c.finish(main_id)?;
    report.checked.sort();
    report.generic.sort();
    Ok(report)
}

fn start(prog: &ast::Program, opts: crate::Options) -> Result<(Checker<'_>, FnId)> {
    let mut c = Checker {
        bindings: &prog.bindings,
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
        main_end: prog.main_end,
        main_uses: &prog.uses,
        module_uses: &prog.module_uses,
        depth: 0,
        v1: opts.v1,
    };
    c.declare(prog)?;
    let main_id = c.new_slot(InstKey::Fn(MAIN.into(), vec![]), Ty::UNIT);
    c.run_pass(main_id, true)?;
    Ok((c, main_id))
}

impl<'p> Checker<'p> {
    // ================================================================ setup

    fn declare(&mut self, prog: &'p ast::Program) -> Result<()> {
        if self.v1 {
            let builtin = |name: &str| matches!(short_name(name), "Ok" | "Err");
            let clash = prog
                .types
                .iter()
                .flat_map(|td| {
                    let mut v = vec![(&td.name, td.span)];
                    if let TypeDefKind::Enum(vs) = &td.kind {
                        v.extend(vs.iter().map(|x| (&x.name, x.span)));
                    }
                    v
                })
                .chain(prog.fns.iter().map(|f| (&f.name, f.span)))
                .find(|(n, _)| builtin(n));
            if let Some((n, span)) = clash {
                return Err(Diag::new(
                    span,
                    format!("`{n}` is built in: `Ok(v)` and `Err(e)` build results"),
                )
                .help("delete this definition and use the built-in results, written `T!E` in types (`f(s):int!str=...`), or rename it"));
            }
        }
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
                "i64" if self.v1 => Ty::INT,
                "f64" if self.v1 => Ty::FLOAT,
                _ if self.v1 && Num::from_name(n).is_some() => {
                    self.t.mk(TyKind::Num(Num::from_name(n).expect("checked")))
                }
                _ => *self.type_by_name.get(n).ok_or_else(|| {
                    Diag::new(*span, format!("unknown type `{n}`")).help(if self.v1 {
                        self.module_name_hint(n, *span).unwrap_or_else(|| {
                            "types are int, float, i8 to i64, u8 to u64, f32, f64, bool, str, [T], {K:V}, {T}, (A,B), T!E or a defined type".to_string()
                        })
                    } else {
                        "types are int, float, bool, str, [T], {K:V}, {T}, (A,B) or a defined type".to_string()
                    })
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
            // `()` is "no value", as in `:()!str` (v1)
            TypeExpr::Tuple(items) if items.is_empty() && self.v1 => Ty::UNIT,
            TypeExpr::Tuple(items) => {
                let items = items
                    .iter()
                    .map(|i| self.type_expr(i))
                    .collect::<Result<Vec<_>>>()?;
                self.t.tuple(items)
            }
            TypeExpr::Result(o, e) => {
                let (o, e) = (self.type_expr(o)?, self.type_expr(e)?);
                self.t.result(o, e)
            }
            TypeExpr::Fn(params, ret) => {
                let params = params
                    .iter()
                    .map(|p| self.type_expr(p))
                    .collect::<Result<Vec<_>>>()?;
                let ret = self.type_expr(ret)?;
                self.t.func(params, ret)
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
            loop_scope: LoopScope::Outside,
            hints,
            new_hints: vec![],
            fallible: None,
        };
        let promotions = self.t.promotions;
        let result = match &key {
            InstKey::Fn(name, _) if name == MAIN => {
                cx.is_main = true;
                self.check_main(&mut cx)
            }
            InstKey::Fn(name, args) => self.check_fn(&mut cx, name, args),
            InstKey::Lambda(clo, args) => self.check_lambda(&mut cx, *clo, args),
            InstKey::Adapter(fty) => Ok(self.adapter_body(id, *fty)),
        };
        self.depth -= 1;
        let tfn = result?;
        if self.t.promotions != promotions {
            // A function site became a function value. Whatever was checked before saw the
            // exact function there, so everything is checked again.
            if self.t.promotions > MAX_PROMOTIONS {
                return Err(Diag::new(
                    tfn.span,
                    "too many functions meet in one place to work out their function types",
                )
                .help("write the function type where the functions are stored, e.g. `fs:[int->int]=[]`"));
            }
            for (i, s) in self.slots.iter_mut().enumerate() {
                if i != id as usize && s.state == SlotState::Done {
                    s.state = SlotState::Incomplete;
                    s.tfn = None;
                }
            }
            cx.incomplete = true;
        }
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
        // The last passes: what is still unknown is decided here. They can create new instances,
        // which need their own last pass.
        loop {
            let pending: Vec<FnId> = (0..self.slots.len() as FnId)
                .filter(|&i| self.slots[i as usize].state != SlotState::Done)
                .collect();
            if pending.is_empty() {
                return Ok(());
            }
            for id in pending {
                if self.slots[id as usize].state != SlotState::Done {
                    self.run_pass(id, false)?;
                }
            }
        }
    }

    fn check_main(&mut self, cx: &mut Cx) -> Result<TFn> {
        let main = self.main;
        let body = self.block(cx, main, false)?;
        Ok(TFn {
            name: "main".into(),
            params: vec![],
            inout: vec![],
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
        if self.v1 {
            self.set_fallible(cx, block_fallible(&def.body), def.span, name)?;
        }
        let mut body = self.block(cx, &def.body, true)?;
        self.finish_body(cx, &mut body, def.span, name)?;
        let ret = cx.ret;
        let f = TFn {
            name: mangle(name, cx.fn_id),
            params,
            inout: def.params.iter().map(|p| p.inout).collect(),
            env: None,
            ret,
            locals: cx.locals.clone(),
            body,
            span: def.span,
        };
        if self.v1 && !cx.incomplete {
            self.lost_change(def, &f, name)?;
            self.lost_store(def, &f, name)?;
        }
        Ok(f)
    }

    /// v1: a function whose last statement sets one of its own variables, or a parameter that is
    /// not `&`, loses that value: nothing can read it afterwards. (`sq(x)=y=x*x` returns nothing;
    /// a function's value is its last expression.)
    fn lost_store(&self, def: &ast::FnDef, f: &TFn, name: &str) -> Result<()> {
        let Some(last) = def.body.stmts.last() else {
            return Ok(());
        };
        if !matches!(
            last.kind,
            ast::StmtKind::Assign { .. } | ast::StmtKind::Destructure { .. }
        ) {
            return Ok(());
        }
        let Some(TStmt::Assign(pl, _) | TStmt::Compound(pl, _, _)) = f.body.stmts.last() else {
            return Ok(());
        };
        let Root::Local(l) = pl.root() else {
            return Ok(());
        };
        let var = &f.locals[l as usize].0;
        let fallible = self.t.result_parts(f.ret);
        let ok = fallible.map_or(f.ret, |(ok, _)| ok);
        match f.params.iter().position(|&p| p == l) {
            Some(i) if f.inout[i] => Ok(()),
            Some(_) => Err(Diag::new(
                last.span,
                format!("`{name}` ends by changing `{var}`, its own copy, so the change is lost when it returns"),
            )
            .help(format!(
                "to change the caller's value, declare `{name}(&{var},..)`; or end with the new value itself to return it"
            ))),
            // declared to return no value, so the store cannot be a value it meant to return:
            // `v(s):()!str=` ending with `n=int(s)?` only checks `s`
            None if def.ret.is_some() && self.t.shallow(ok) == Ty::UNIT => Ok(()),
            None => Err(Diag::new(
                last.span,
                format!("`{name}` ends by setting `{var}`, which nothing reads afterwards"),
            )
            .help(match fallible {
                Some((_, e)) => format!(
                    "drop `{var}=` to return the value (an error still returns first); or, if `{name}` only checks, declare that it returns no value: `{name}(..):()!{}=`",
                    self.t.display(e)
                ),
                None => "a function's value is its last expression: end with the value itself to return it (`sq(x)=x*x`, not `sq(x)=y=x*x`)".to_string(),
            })),
        }
    }

    /// v1: a parameter that the function changes but never reads, in a function that returns
    /// nothing, is a lost change: the caller keeps its own value. (A habit from languages where
    /// lists and objects are passed by reference.)
    fn lost_change(&self, def: &ast::FnDef, f: &TFn, name: &str) -> Result<()> {
        let ret = self.t.shallow(f.ret);
        let returns_nothing = ret == Ty::UNIT
            || self
                .t
                .result_parts(ret)
                .is_some_and(|(o, _)| self.t.shallow(o) == Ty::UNIT);
        if !returns_nothing {
            return Ok(());
        }
        for (i, &p) in f.params.iter().enumerate() {
            if f.inout[i] {
                continue;
            }
            let mine = |pl: &TPlace| pl.root() == Root::Local(p);
            let (mut changed, mut read) = (false, false);
            visit_block(&f.body, &mut |n| match n {
                Node::Expr(e) => match &e.kind {
                    TExprKind::Local(l) => read |= *l == p,
                    TExprKind::BuiltinMut(_, pl, _) => changed |= mine(pl),
                    TExprKind::Ref(pl) => changed |= mine(pl),
                    _ => {}
                },
                Node::Stmt(TStmt::Assign(pl, _) | TStmt::Compound(pl, _, _)) => changed |= mine(pl),
                _ => {}
            });
            if changed && !read {
                let param = &def.params[i];
                let pn = &param.name;
                return Err(Diag::new(
                    param.span,
                    format!(
                        "`{name}` changes `{pn}` but never reads it: `{pn}` is its own copy, so the change is lost when `{name}` returns"
                    ),
                )
                .help(format!(
                    "to change the caller's value, declare `{name}(&{pn},..)` and call `{name}(&x,..)` or `x.{name}(..)`; or return the new value"
                )));
            }
        }
        Ok(())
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
        if self.v1 {
            self.set_fallible(cx, expr_fallible(body), lambda.span, "lambda")?;
        }
        let value = self.expr(cx, body)?;
        let mut block = TBlock {
            stmts: vec![],
            value: Some(Box::new(value)),
        };
        self.finish_body(cx, &mut block, lambda.span, "lambda")?;
        Ok(TFn {
            name: format!("lambda_{}", cx.fn_id),
            inout: vec![false; ps.len()],
            params: ps,
            env: Some(clo),
            ret: cx.ret,
            locals: cx.locals.clone(),
            body: block,
            span: lambda.span,
        })
    }

    /// A function that uses `?` or returns `Err(...)` returns a result; so does one whose return
    /// type is written as `T!E`.
    fn set_fallible(&mut self, cx: &mut Cx, syntactic: bool, span: Span, name: &str) -> Result<()> {
        if syntactic {
            let (o, e) = (self.t.fresh_var(false), self.t.fresh_var(false));
            let r = self.t.result(o, e);
            if self.t.unify(cx.ret, r).is_err() {
                return Err(Diag::new(
                    span,
                    format!(
                        "`{name}` uses `?` or returns `Err(...)`, so it returns a result, not {}",
                        self.t.display(cx.ret)
                    ),
                )
                .help("write its return type as `T!E`, for example `:int!str`"));
            }
        }
        cx.fallible = self.t.result_parts(cx.ret);
        Ok(())
    }

    /// A value leaving the function through `return` or as its last expression. In a function
    /// that returns a result, a plain value is its success (`Ok`).
    fn returned(&mut self, cx: &mut Cx, te: TExpr, ctx: &str) -> Result<TExpr> {
        let ret = cx.ret;
        if let Some((ok, _)) = cx.fallible {
            let vt = self.t.shallow(te.ty);
            if vt == Ty::NEVER {
                return Ok(te);
            }
            if self.t.result_parts(vt).is_some() {
                let span = te.span;
                self.unify_at(ret, te.ty, span, ctx)?;
                return Ok(te);
            }
            if self.t.unbound_var(vt).is_some() && !self.t.is_numeric_var(vt) && cx.soft {
                // not known yet whether this is a result or a success value
                cx.incomplete = true;
                return Ok(te);
            }
            let te = if self.is_float(ok) {
                self.coerce_to(cx, ok, te, ctx)?
            } else {
                self.widen_or_keep(te, ok)
            };
            let span = te.span;
            self.unify_at(ok, te.ty, span, ctx)?;
            return Ok(self.mk(ret, span, TExprKind::MakeOk(Box::new(te))));
        }
        let te = if self.is_float(ret) {
            self.coerce_to(cx, ret, te, ctx)?
        } else {
            self.widen_or_keep(te, ret)
        };
        let span = te.span;
        self.unify_at(ret, te.ty, span, ctx)?;
        Ok(te)
    }

    /// Unify the body's fall-through value with the function's return type.
    fn finish_body(
        &mut self,
        cx: &mut Cx,
        body: &mut TBlock,
        span: Span,
        name: &str,
    ) -> Result<()> {
        if let Some((ok, _)) = cx.fallible {
            match body.value.take() {
                Some(v) => {
                    let v = self
                        .returned(cx, *v, &format!("the value of `{name}`"))
                        .map_err(|d| {
                            // `v(s):()!str=` ending with `int(s)?`, a check that returns nothing
                            if d.help.is_none() && self.t.shallow(ok) == Ty::UNIT {
                                d.help(format!("`{name}` returns no value: end it with `()`"))
                            } else {
                                d
                            }
                        })?;
                    body.value = Some(Box::new(v));
                }
                None if block_diverges(body) => {}
                None => {
                    if self.t.unify(ok, Ty::UNIT).is_err() {
                        let ret = cx.ret;
                        return Err(Diag::new(
                            span,
                            format!(
                                "`{name}` ends without a value, but it returns {}",
                                self.t.display(ret)
                            ),
                        )
                        .help("end it with its success value, or leave the success type out"));
                    }
                    let unit = self.mk(Ty::UNIT, span, TExprKind::Unit);
                    let ret = cx.ret;
                    body.value = Some(Box::new(self.mk(
                        ret,
                        span,
                        TExprKind::MakeOk(Box::new(unit)),
                    )));
                }
            }
            return Ok(());
        }
        let (ty, at) = match &body.value {
            Some(v) => (v.ty, v.span),
            None if block_diverges(body) => return Ok(()),
            None => (Ty::UNIT, span),
        };
        if self.t.unify(cx.ret, ty).is_err() {
            let d = Diag::new(
                at,
                format!(
                    "`{name}` returns {} here but {} elsewhere",
                    self.t.display(ty),
                    self.t.display(cx.ret)
                ),
            );
            let ends_with_store = body.value.is_none()
                && matches!(
                    body.stmts.last(),
                    Some(TStmt::Assign(..) | TStmt::Compound(..))
                );
            return Err(if ends_with_store {
                d.help("a function's value is its last expression: end with the value itself to return it (`sq(x)=x*x`, not `sq(x)=y=x*x`)")
            } else {
                d
            });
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
                // v1: a value that converts without loss passes too (`f(x:int)` takes a u8),
                // and so does a function where a function type is written (`f(g:int->int)`)
                let widens = self.v1
                    && (matches!(
                        (self.t.num_info(a), self.t.num_info(want)),
                        (Some(x), Some(y)) if x.fits_in(y)
                    ) || matches!(self.t.kind(self.t.shallow(a)), TyKind::Closure(_))
                        && self.t.fn_parts(want).is_some());
                if !widens && self.t.unify(a, want).is_err() {
                    let d = Diag::new(
                        span,
                        format!(
                            "argument `{}` of `{name}` must be {} but got {}",
                            p.name,
                            self.t.display(want),
                            self.shown(a)
                        ),
                    );
                    return Err(match self.conversion_help(want, a) {
                        Some(h) => d.help(h),
                        None => d,
                    });
                }
                want
            } else {
                a
            };
            self.t.default_numeric(a);
            arg_tys.push(if self.v1 {
                self.t.resolve_keeping_sites(a)
            } else {
                self.t.resolve(a)
            });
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
        if self.v1 {
            // a result decided only by literals (`zero()=0`) is an `int`, like a variable
            self.t.mark_stored(ret);
        }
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
                    arg_tys.push(if self.v1 {
                        self.t.resolve_keeping_sites(a)
                    } else {
                        self.t.resolve(a)
                    });
                }
                let key = InstKey::Lambda(clo, arg_tys);
                if let Some(&id) = self.insts.get(&key) {
                    return Ok((id, self.slots[id as usize].ret));
                }
                let ret = self.t.fresh_var(false);
                let id = self.new_slot(key, ret);
                self.run_pass(id, true)?;
                if self.v1 {
                    self.t.mark_stored(ret);
                }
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
            return Ok(Some(self.t.shallow(t)));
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

    /// Like `need_deep`, but in v1 the parameter and result types of function values may stay
    /// open: the code that gets the value (an instance, a lambda's captures) decides them by
    /// calling it. `m={"up":{_.upper}}` then `ks.map{k->m[k]("ab")}` learns `str->str` there.
    pub(crate) fn need_known(&mut self, cx: &mut Cx, ty: Ty, span: Span) -> Result<Option<Ty>> {
        if self.v1 {
            self.t.default_numeric(ty);
            let r = self.t.resolve_keeping_sites(ty);
            if self.t.is_known(r) {
                return Ok(Some(r));
            }
        }
        self.need_deep(cx, ty, span)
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
            Mismatch::Types(a, b) if self.is_function(a) && self.is_function(b) => {
                let (x, y) = (self.takes_args(a), self.takes_args(b));
                if x != y {
                    return Diag::new(
                        span,
                        format!(
                            "{ctx}: one function takes {}, the other takes {}",
                            args_count(x),
                            args_count(y)
                        ),
                    )
                    .help("functions kept in one place must take the same arguments");
                }
                Diag::new(span, format!("{ctx}: two different functions meet here")).help(
                    if self.v1 {
                        "give the place a function type to hold either, e.g. `f:int->int={_+1}`"
                    } else {
                        "each lambda has a type of its own in v0; with `--v1`, functions with the same parameter and result types can share a place"
                    },
                )
            }
            Mismatch::Types(a, b) => {
                let d = Diag::new(
                    span,
                    format!(
                        "{ctx}: expected {} but found {}",
                        self.shown(a),
                        self.shown(b)
                    ),
                );
                match self.conversion_help(a, b) {
                    Some(h) => d.help(h),
                    None => d,
                }
            }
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

    fn is_function(&self, t: Ty) -> bool {
        matches!(
            self.t.kind(self.t.shallow(t)),
            TyKind::Closure(_) | TyKind::Fn(..)
        )
    }

    /// How many arguments a function or function type takes.
    fn takes_args(&self, t: Ty) -> usize {
        match self.t.fn_parts(t) {
            Some((ps, _)) => ps.len(),
            None => self.t.arity(t).0,
        }
    }

    /// An index, count or position: an `int`, or in v1 any integer type that `int` holds.
    pub(crate) fn int_operand(&mut self, e: TExpr, ctx: &str) -> Result<TExpr> {
        if self.v1 {
            return self.coerce_plain(Ty::INT, e, ctx);
        }
        self.unify_at(Ty::INT, e.ty, e.span, ctx)?;
        Ok(e)
    }

    /// How to turn a `got` number into a `want` one, when both are numbers: only conversions that
    /// lose no value are implicit.
    pub(crate) fn conversion_help(&self, want: Ty, got: Ty) -> Option<String> {
        let number = |t| self.t.num_info(t).is_some() || self.t.is_numeric_var(t);
        if !(number(want) && number(got)) {
            return None;
        }
        let w = self.t.display(want);
        Some(if self.is_float(want) {
            format!("convert it with `{w}(x)`, which rounds to the nearest {w}")
        } else {
            format!("convert it with `{w}(x)`, which is checked at run time, or declare the variable with a type: `x:{w}=...`")
        })
    }

    /// A type as an error shows it: a stored literal that met a fixed-width type is an `int`
    /// (v0's errors still say `number` for a literal not yet decided).
    /// Whether a list, set, map or tuple type holds a result, at any depth.
    fn holds_result(&self, t: Ty) -> bool {
        match self.t.kind(self.t.shallow(t)) {
            TyKind::Result(..) => true,
            TyKind::List(e) | TyKind::Set(e) => self.holds_result(*e),
            TyKind::Map(k, v) => self.holds_result(*k) || self.holds_result(*v),
            TyKind::Tuple(items) => items.iter().any(|&i| self.holds_result(i)),
            _ => false,
        }
    }

    pub(crate) fn shown(&self, t: Ty) -> String {
        if self.t.is_stored_var(t) && !self.t.is_float_var(t) {
            "int".into()
        } else {
            self.t.display(t)
        }
    }

    pub(crate) fn unify_at(&mut self, a: Ty, b: Ty, span: Span, ctx: &str) -> Result<()> {
        self.t.unify(a, b).map_err(|m| self.mismatch(span, m, ctx))
    }

    pub(crate) fn mk(&self, ty: Ty, span: Span, kind: TExprKind) -> TExpr {
        TExpr { ty, span, kind }
    }

    fn declare_local(&mut self, cx: &mut Cx, name: &str, ty: Ty) -> LocalId {
        if self.v1 {
            // `s=0` makes an `int` (or `float`), whatever `s` later meets
            self.t.mark_stored(ty);
        }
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

    /// A float type, or a float literal's variable.
    pub(crate) fn is_float(&self, t: Ty) -> bool {
        let s = self.t.shallow(t);
        self.t.num_info(s).is_some_and(|i| i.float) || self.t.is_float_var(s)
    }

    /// An integer type, or an integer literal's variable.
    pub(crate) fn is_intlike(&self, t: Ty) -> bool {
        let s = self.t.shallow(t);
        self.t.num_info(s).is_some_and(|i| !i.float)
            || self.t.is_numeric_var(s) && !self.t.is_float_var(s)
    }

    /// v1: `e` converted to the number type `to` when that loses no value (a narrower integer to a
    /// wider one, an integer to a float, `f32` to `float`); otherwise `e` back unchanged.
    pub(crate) fn widen(&mut self, e: TExpr, to: Ty) -> std::result::Result<TExpr, TExpr> {
        let (from, to) = (self.t.shallow(e.ty), self.t.shallow(to));
        if from == to {
            return Ok(e);
        }
        match (self.t.num_info(from), self.t.num_info(to)) {
            (Some(f), Some(t)) if self.v1 && f.fits_in(t) => {
                let span = e.span;
                Ok(if to == Ty::FLOAT {
                    self.mk(Ty::FLOAT, span, TExprKind::ToFloat(Box::new(e)))
                } else {
                    self.mk(to, span, TExprKind::Convert(Box::new(e), None))
                })
            }
            _ => Err(e),
        }
    }

    fn widen_or_keep(&mut self, e: TExpr, to: Ty) -> TExpr {
        self.widen(e, to).unwrap_or_else(|e| e)
    }

    /// v1: the number type that holds the values of both `a` and `b`, binding literal variables
    /// on the way (`u8` and a literal give `u8`; a float literal and an integer give `float`, as
    /// in v0). None when neither type holds the other (`i8` and `u8`).
    fn num_join(&mut self, a: Ty, b: Ty) -> Option<Ty> {
        let (a, b) = (self.t.shallow(a), self.t.shallow(b));
        if a == b {
            return Some(a);
        }
        match (self.t.num_info(a), self.t.num_info(b)) {
            (Some(x), Some(y)) => {
                if x.fits_in(y) {
                    Some(b)
                } else if y.fits_in(x) {
                    Some(a)
                } else {
                    None
                }
            }
            (None, Some(y)) => self.join_var(a, b, y.float),
            (Some(x), None) => self.join_var(b, a, x.float),
            (None, None) => self.t.unify(a, b).ok().map(|_| self.t.shallow(a)),
        }
    }

    fn join_var(&mut self, var: Ty, ty: Ty, ty_float: bool) -> Option<Ty> {
        let float_var = self.t.is_float_var(var);
        if self.t.is_stored_var(var) || float_var && !ty_float {
            // a stored literal is an `int` or `float` (and a float literal meeting an integer is
            // a `float`), then joins like one: `s+b` with a `u8` `b` is an `int`
            let d = if float_var || ty_float {
                Ty::FLOAT
            } else {
                Ty::INT
            };
            self.t.unify(var, d).ok()?;
            return self.num_join(d, ty);
        }
        self.t.unify(var, ty).ok()?;
        Some(ty)
    }

    /// v1: the type a sum of `t` values is kept in. Integers narrower than 64 bits sum as `int`
    /// (as in numpy and Julia), so a sum of bytes does not overflow at 255.
    pub(crate) fn accumulator(&self, t: Ty) -> Ty {
        match self.t.num_info(t) {
            Some(i) if self.v1 && !i.float && i.bits < 64 => Ty::INT,
            _ => t,
        }
    }

    fn mix_error(&self, a: Ty, b: Ty, span: Span, ctx: &str) -> Diag {
        let int = self.t.num_info(Ty::INT).expect("int");
        let fit_int = |t| {
            self.t
                .num_info(t)
                .is_some_and(|i| !i.float && i.fits_in(int))
        };
        let (fa, fb) = (self.is_float(a), self.is_float(b));
        let help = if fa != fb {
            // an integer and a float type: the integer needs rounding to become that float
            let (f, i) = if fa { (a, b) } else { (b, a) };
            let (f, i) = (self.t.display(f), self.t.display(i));
            if f == "float" {
                format!("convert the {i} with `float(x)`, which rounds to the nearest float")
            } else {
                format!("convert the {i} with `{f}(x)`, which rounds to the nearest {f}, or both with `float(x)`")
            }
        } else if fit_int(a) && fit_int(b) {
            let (a, b) = (self.t.display(a), self.t.display(b));
            format!("convert both with `int(x)`, or one to the other's type with `{a}(x)` or `{b}(x)` (checked at run time)")
        } else {
            let (a, b) = (self.t.display(a), self.t.display(b));
            format!("convert one side to the other's type with `{a}(x)` or `{b}(x)` (checked at run time)")
        };
        let (a, b) = (self.t.display(a), self.t.display(b));
        Diag::new(
            span,
            format!("{ctx} mixes {a} and {b}, and neither type holds every value of the other"),
        )
        .help(help)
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
        if self.v1 && self.is_numberish(a.ty) && self.is_numberish(b.ty) {
            // different number types meet at the one that holds both
            let Some(j) = self.num_join(a.ty, b.ty) else {
                return Err(self.mix_error(a.ty, b.ty, span, ctx));
            };
            return Ok((self.widen_or_keep(a, j), self.widen_or_keep(b, j)));
        }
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

    /// Whether a value of type `v` becomes the success of a result `target` (v1): `v` is known
    /// and is not itself a result.
    fn liftable(&self, v: Ty, target: Ty) -> bool {
        let v = self.t.shallow(v);
        self.v1
            && self.t.result_parts(target).is_some()
            && self.t.result_parts(v).is_none()
            && (self.t.unbound_var(v).is_none() || self.t.is_numeric_var(v))
            && v != Ty::NEVER
    }

    /// Whether a value of type `v` could still turn out to be a result: its type is not known in
    /// this soft pass (a number literal never is one).
    fn undecided(&self, cx: &Cx, v: Ty) -> bool {
        let v = self.t.shallow(v);
        cx.soft && self.t.unbound_var(v).is_some() && !self.t.is_numeric_var(v)
    }

    /// When some of `tys` are results and others are not known yet, wait for a later pass
    /// before deciding whether the others are successes (v1).
    fn wait_for_lift(&self, cx: &mut Cx, tys: &[Ty]) -> bool {
        let any_result = tys.iter().any(|&t| self.t.result_parts(t).is_some());
        if self.v1 && any_result && tys.iter().any(|&t| self.undecided(cx, t)) {
            cx.incomplete = true;
            return true;
        }
        false
    }

    /// Wrap a plain value as the success of the result type `rty`.
    fn lift_ok(&mut self, value: TExpr, rty: Ty, ctx: &str) -> Result<TExpr> {
        let (ok, _) = self.t.result_parts(rty).expect("a result type");
        let value = if self.is_float(ok) && self.t.shallow(value.ty) == Ty::INT {
            self.promote_float(value)
        } else {
            self.widen_or_keep(value, ok)
        };
        let span = value.span;
        self.unify_at(ok, value.ty, span, ctx)?;
        Ok(self.mk(rty, span, TExprKind::MakeOk(Box::new(value))))
    }

    /// Coerce `value` to the type of an existing slot (`int` → `float` is implicit, and in v1
    /// every conversion that loses no value).
    fn coerce_to(&mut self, cx: &mut Cx, target: Ty, value: TExpr, ctx: &str) -> Result<TExpr> {
        if self.v1 {
            let (v, t) = (self.t.shallow(value.ty), self.t.shallow(target));
            if matches!(self.t.kind(v), TyKind::Closure(_)) && self.t.fn_parts(t).is_some() {
                // a function meets a function type: it becomes a function value here
                return self.box_fn(cx, value, t, ctx);
            }
        }
        self.coerce_plain(target, value, ctx)
    }

    /// `coerce_to` for targets that are never function types (numbers, keys, indexes).
    fn coerce_plain(&mut self, target: Ty, value: TExpr, ctx: &str) -> Result<TExpr> {
        if self.v1 && self.t.is_stored_var(target) {
            if let Some(i) = self.t.num_info(value.ty) {
                // `k=7;k=b` with a `u8` `b`: `k` is an `int` (or a `float`), and `b` widens
                let d = if i.float || self.t.is_float_var(target) {
                    Ty::FLOAT
                } else {
                    Ty::INT
                };
                self.t.unify(target, d).ok();
            }
        }
        if self.is_float(target) && self.t.shallow(value.ty) == Ty::INT {
            return Ok(self.promote_float(value));
        }
        let value = match self.widen(value, target) {
            Ok(v) if self.t.num_info(target).is_some() => return Ok(v),
            Ok(v) | Err(v) => v,
        };
        if self.liftable(value.ty, target) {
            return self.lift_ok(value, target, ctx);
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
            | TyKind::Num(_)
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
                    if self.v1 && self.t.result_parts(te.ty).is_some() {
                        return Err(Diag::new(
                            te.span,
                            format!("this {} can be an error, and it is not used", self.t.display(te.ty)),
                        )
                        .help("pass the error up with `x?`, give a fallback with `x??y`, or `match` it"));
                    }
                    if self.v1 && self.holds_result(te.ty) {
                        // `xs.map{f(_)}` run for its effects would drop every error
                        return Err(Diag::new(
                            te.span,
                            format!("this {} holds results that can be errors, and it is not used", self.t.display(te.ty)),
                        )
                        .help("handle each one where it is made, with `f(x)?` or `f(x)??y`, or keep the value and check it"));
                    }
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
                    let want = self.mk(Ty::INT, sp, TExprKind::Int(n as i128));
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
                // the value is computed first, then each target is assigned in order
                for (i, (target, ity)) in targets.iter().zip(items).enumerate() {
                    let span = target.span;
                    let base = Box::new(self.mk(ty, span, TExprKind::Local(tmp)));
                    let get = if is_list {
                        let idx = Box::new(self.mk(Ty::INT, span, TExprKind::Int(i as i128)));
                        self.mk(ity, span, TExprKind::Index(base, idx))
                    } else {
                        self.mk(ity, span, TExprKind::TupleGet(base, i as u32))
                    };
                    match &target.kind {
                        ExprKind::Name(name) => self.assign_name(cx, name, span, get, out)?,
                        _ => {
                            let place = self.place(cx, target)?;
                            let v = self.coerce_to(cx, place.ty, get, "assignment")?;
                            out.push(TStmt::Assign(place, v));
                        }
                    }
                }
            }
            StmtKind::While { cond, body } => {
                // The generated C evaluates the condition inside the new loop. Do not
                // accidentally resolve a jump in it to an enclosing Thorn loop instead.
                let c =
                    cx.with_loop_scope(LoopScope::WhileCondition, |cx| self.condition(cx, cond))?;
                let b = cx.with_loop_scope(LoopScope::Body, |cx| self.block(cx, body, false))?;
                out.push(TStmt::While(c, b));
            }
            StmtKind::For { vars, iter, body } => {
                let f = self.for_header(cx, vars, iter)?;
                let b = cx.with_loop_scope(LoopScope::Body, |cx| self.block(cx, body, false));
                // During inference, an unresolved iterator does not bind its item yet.
                // Defer body errors in that pass; the resolved pass checks them again.
                if let Some(f) = f {
                    out.push(TStmt::For(f, b?));
                }
            }
            StmtKind::Break | StmtKind::Continue => {
                match cx.loop_scope {
                    LoopScope::Outside => {
                        return Err(Diag::new(s.span, "`break`/`continue` outside a loop"))
                    }
                    LoopScope::WhileCondition => return Err(Diag::new(
                        s.span,
                        "`break`/`continue` cannot jump from a `while` condition",
                    )
                    .help(
                        "move the test and the jump into the loop body, or use a fallback value",
                    )),
                    LoopScope::Body => out.push(if matches!(s.kind, StmtKind::Break) {
                        TStmt::Break
                    } else {
                        TStmt::Continue
                    }),
                }
            }
            StmtKind::Return(_) if cx.is_main => {
                return Err(Diag::new(s.span, "`return` outside a function")
                    .help("use `exit(0)` to stop the program"));
            }
            StmtKind::Return(value) => {
                let v = match value {
                    Some(v) => {
                        let te = self.value_expr(cx, v)?;
                        Some(self.returned(cx, te, "return value")?)
                    }
                    None if cx.fallible.is_some() => {
                        let unit = self.mk(Ty::UNIT, s.span, TExprKind::Unit);
                        Some(self.returned(cx, unit, "return without a value")?)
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
        let v = self.coerce_to(cx, place.ty, v, "assignment")?;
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
        if let Some((module, value)) = name.rsplit_once('.') {
            // only a module's own definition sets its value (see `place`)
            if !cx.is_main || span.lo < self.main_end {
                return Err(Diag::new(
                    span,
                    format!("`{value}` is a value of module `{module}`, and a module's values are constants"),
                )
                .help("copy it into a variable of this file and change the copy"));
            }
        }
        if let Some(&id) = cx.scope.get(name) {
            let ty = cx.locals[id as usize].1;
            let v = self.coerce_to(cx, ty, v, &format!("`{name}`"))?;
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
                let v = self.coerce_to(cx, ty, v, &format!("`{name}`"))?;
                out.push(TStmt::Assign(
                    TPlace {
                        ty,
                        kind: TPlaceKind::Global(g),
                    },
                    v,
                ));
            } else {
                self.check_storable(v.ty, span)?;
                if self.v1 {
                    self.t.mark_stored(v.ty);
                }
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
            let target = if op == BinOp::Div {
                Ty::FLOAT
            } else {
                self.accumulator(v.ty)
            };
            self.unify_at(place.ty, target, span, "compound assignment")?;
        }
        if self.t.is_numeric_var(pt) && (op == BinOp::Div || self.is_float(v.ty)) {
            // an integer literal meeting a float becomes one: `t=0;t+=1.5` makes `t` a float
            self.t.unify(place.ty, Ty::FLOAT).ok();
        }
        let pty = need!(self, cx, place.ty, span);
        let vt = self.t.shallow(v.ty);
        if self.t.unbound_var(vt).is_some() && !self.t.is_numeric_var(vt) {
            // not known yet (a function value's result before its functions are checked)
            if cx.soft {
                cx.incomplete = true;
                return Ok(v);
            }
            self.unify_at(pty, vt, span, "compound assignment")?;
        }
        match op {
            BinOp::Add if pty == Ty::STR => {
                self.unify_at(Ty::STR, vt, span, "`+=` on a string")?;
                Ok(v)
            }
            BinOp::Add if matches!(self.t.kind(pty), TyKind::List(_)) => {
                self.unify_at(pty, vt, span, "`+=` on a list")?;
                Ok(v)
            }
            BinOp::Div if self.is_intlike(pty) => Err(Diag::new(
                span,
                format!(
                    "`/=` makes a float, which this {} variable cannot hold",
                    self.shown(pty)
                ),
            )
            .help("use `//=` for integer division")),
            _ if self.v1 && self.is_numberish(pty) && self.is_numberish(vt) => {
                // the place keeps its type: the value must fit in it (a literal adapts)
                let v = match self.widen(v, pty) {
                    Ok(v) => return Ok(v),
                    Err(v) => v,
                };
                if self.t.is_float_var(pty) && self.t.num_info(vt).is_some_and(|i| !i.float) {
                    // `t=0.0;t+=n`: v0 makes t a float
                    self.t.unify(pty, Ty::FLOAT).ok();
                    return Ok(self.widen_or_keep(v, Ty::FLOAT));
                }
                let var = self.t.unbound_var(pty).is_some() || self.t.unbound_var(vt).is_some();
                if var && self.t.unify(pty, vt).is_ok() {
                    return Ok(v);
                }
                let (p, x) = (self.t.display(pty), self.shown(vt));
                if self.is_intlike(pty) && self.is_float(vt) {
                    return Err(
                        Diag::new(span, format!("this {p} variable cannot take a float")).help(
                            "start it as a float, e.g. `x=0.0`, or convert the value: `int(v)`",
                        ),
                    );
                }
                let a = if x.starts_with(['i', 'a', 'e', 'o']) {
                    "an"
                } else {
                    "a"
                };
                Err(Diag::new(span, format!("this {p} cannot take {a} {x} value"))
                    .help(format!("convert the value with `{p}(...)` (checked at run time), or make the variable a wider type")))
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
                if let Some((module, value)) = n.rsplit_once('.') {
                    // Only modules' names hold a `.`. A module's own top-level statements set its
                    // values; nothing changes them after that: the main file may not, a module
                    // runs no other statements, and functions cannot change top-level variables.
                    if !cx.is_main || e.span.lo < self.main_end {
                        return Err(Diag::new(
                            e.span,
                            format!("`{value}` is a value of module `{module}`, and a module's values are constants"),
                        )
                        .help("copy it into a variable of this file and change the copy"));
                    }
                }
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
                // inside a module the name has the module's prefix (see `modules`)
                let name = short_name(name);
                if let TyKind::Record(r) = *self.t.kind(bty) {
                    if let Some(i) = self.t.records[r as usize]
                        .fields
                        .iter()
                        .position(|f| f.0 == name)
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
                        let i = self.int_operand(i, "list index")?;
                        Ok(TPlace {
                            ty: elem,
                            kind: TPlaceKind::Index(Box::new(base), Box::new(i)),
                        })
                    }
                    TyKind::Map(k, v) => {
                        let i = self.coerce_plain(k, i, "map key")?;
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
            if short_name(name) == "range" && !shadowed(self, name) && (1..=3).contains(&args.len())
            {
                if vars.len() != 1 {
                    return Err(Diag::new(iter.span, "a range yields one value per step"));
                }
                let mut a = Vec::new();
                for x in args {
                    let te = self.expr(cx, x)?;
                    a.push(self.int_operand(te, "range bound")?);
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
            let short = short_name(name);
            if (short == "enumerate" || short == "items") && !self.fns.contains_key(name.as_str()) {
                let src = self.expr(cx, recv)?;
                let sty = match self.need(cx, src.ty, src.span)? {
                    Some(t) => t,
                    None => return Ok(None),
                };
                match (short, self.t.kind(sty).clone()) {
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
                        // `items` and `enumerate` can also be ordinary record fields.
                        // The fast paths above must not change plain field lookup.
                        let e = if let Some((index, ty)) = self.record_field(sty, short) {
                            self.mk(ty, iter.span, TExprKind::Field(Box::new(src), index))
                        } else {
                            self.method_on(cx, src, name, None, iter.span, iter.span)?
                        };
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
        let mut tels = match els {
            Some(b) => Some(self.block(cx, b, want_value)?),
            None => None,
        };
        if want_value && tels.is_some() {
            let mut else_block = tels.take().expect("checked above");
            let mut blocks: Vec<&mut TBlock> = tarms
                .iter_mut()
                .map(|a| &mut a.1)
                .chain(std::iter::once(&mut else_block))
                .collect();
            if let Some(ty) = self.join_blocks(cx, &mut blocks)? {
                return Ok(Ok(self.mk(ty, span, TExprKind::If(tarms, else_block))));
            }
            return Ok(Err(TStmt::If(tarms, Some(else_block))));
        }
        Ok(Err(TStmt::If(tarms, tels)))
    }

    /// The common type of value-producing blocks, or None if they do not all produce one value.
    /// When some blocks produce a result and others a plain value, the plain values become its
    /// successes (v1).
    fn join_blocks(&mut self, cx: &mut Cx, blocks: &mut [&mut TBlock]) -> Result<Option<Ty>> {
        let tys: Vec<Ty> = blocks
            .iter()
            .filter_map(|b| b.value.as_ref().map(|v| v.ty))
            .collect();
        if self.wait_for_lift(cx, &tys) {
            // a value of unknown type for now; the next pass decides
            return Ok(Some(self.t.fresh_var(false)));
        }
        let rty = blocks.iter().find_map(|b| {
            b.value
                .as_ref()
                .map(|v| self.t.shallow(v.ty))
                .filter(|&t| self.t.result_parts(t).is_some())
        });
        if let Some(rty) = rty {
            for b in blocks.iter_mut() {
                if let Some(v) = b.value.take() {
                    let v = if self.liftable(v.ty, rty) {
                        self.lift_ok(*v, rty, "a branch")?
                    } else {
                        *v
                    };
                    b.value = Some(Box::new(v));
                }
            }
        }
        Ok(self.join_types(blocks))
    }

    fn join_types(&mut self, blocks: &[&mut TBlock]) -> Option<Ty> {
        // A numeric join may widen values, but cannot invent a value for a branch
        // that falls through after a statement. Diverging branches need no value.
        if blocks
            .iter()
            .any(|b| b.value.is_none() && !block_diverges(b))
        {
            return None;
        }
        if self.v1 {
            // numbers of different types meet at the type that holds them all
            let tys: Vec<Ty> = blocks
                .iter()
                .filter_map(|b| b.value.as_ref().map(|v| self.t.shallow(v.ty)))
                .filter(|&t| t != Ty::NEVER)
                .collect();
            if tys.len() > 1 && tys.iter().all(|&t| self.is_numberish(t)) {
                let mut j = tys[0];
                for &t in &tys[1..] {
                    j = self.num_join(j, t)?;
                }
                // a block whose value is narrower is converted when it is stored (as in C)
                return Some(j);
            }
        }
        let mut ty: Option<Ty> = None;
        let mut any_float = false;
        let mut all_numeric = true;
        for b in blocks {
            if let Some(v) = &b.value {
                let vt = self.t.shallow(v.ty);
                if vt == Ty::UNIT {
                    return None;
                }
                any_float |= vt == Ty::FLOAT;
                all_numeric &= self.is_numberish(vt) || vt == Ty::NEVER;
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
        // v1: `match int(s):` with `Ok`/`Err` arms catches bad data as `?` and `??` do
        let s = if self.v1 && arms.iter().any(|a| matches_result(&a.pat)) {
            self.fallible_value(cx, scrut, "match")?
        } else {
            self.expr(cx, scrut)?
        };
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
            let mut blocks: Vec<&mut TBlock> = tarms.iter_mut().map(|a| &mut a.body).collect();
            if let Some(ty) = self.join_blocks(cx, &mut blocks)? {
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
                if matches!(self.t.kind(ty), TyKind::Unit) {
                    // e.g. `Ok(c)` on a `()!str`, such as the result of `write`
                    return Err(Diag::new(
                        *span,
                        format!("`{n}` would hold no value: this part of the value is `()`"),
                    )
                    .help(format!("write `_` instead of `{n}`, as in `Ok(_)`")));
                }
                if let Some(&id) = cx.scope.get(n.as_str()) {
                    let lt = cx.locals[id as usize].1;
                    self.unify_at(lt, ty, *span, &format!("pattern variable `{n}`"))?;
                    TPat::Bind(id)
                } else if cx.is_main && self.global_names.contains(n) {
                    // as for a loop variable: a second, hidden `n` would take every later store,
                    // and the function would go on reading the first
                    return Err(Diag::new(
                        *span,
                        format!(
                            "pattern variable `{n}` is also read by a function; rename one of them"
                        ),
                    ));
                } else {
                    TPat::Bind(self.declare_local(cx, n, ty))
                }
            }
            Pattern::Int(v, span) => {
                // v1: the literal takes the integer type it is matched against
                if !(self.v1 && self.t.num_info(ty).is_some_and(|i| !i.float)) {
                    self.unify_at(ty, Ty::INT, *span, "pattern")?;
                }
                lit_fits(&self.t, *v, ty, *span)?;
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
            Pattern::Variant(name, subs, span) if self.v1 && (name == "Ok" || name == "Err") => {
                let (o, e) = (self.t.fresh_var(false), self.t.fresh_var(false));
                let rty = self.t.result(o, e);
                self.unify_at(ty, rty, *span, &format!("pattern `{name}`"))?;
                if subs.len() > 1 {
                    return Err(Diag::new(
                        *span,
                        format!("`{name}` patterns hold one pattern: `{name}(x)`"),
                    ));
                }
                let sub = match subs.first() {
                    Some(sp) => self.pattern(cx, sp, if name == "Ok" { o } else { e })?,
                    None => TPat::Wild,
                };
                if name == "Ok" {
                    TPat::Ok(Box::new(sub))
                } else {
                    TPat::Err(Box::new(sub))
                }
            }
            Pattern::Variant(name, subs, span) => {
                // a variant of the matched value's enum, from whichever module defines it
                // `geo.Circle` (v1) must be exactly that variant; a bare `Circle` is the variant
                // of that name in whichever module defines the matched value's type
                let qualified = self.v1 && name.contains('.');
                let own = match *self.t.kind(self.t.shallow(ty)) {
                    TyKind::Enum(eid) => self.t.enums[eid as usize]
                        .variants
                        .iter()
                        .position(|v| {
                            if qualified {
                                v.name == *name
                            } else {
                                short_name(&v.name) == short_name(name)
                            }
                        })
                        .map(|i| (self.t.shallow(ty), i as u32)),
                    _ => None,
                };
                let Some((ety, idx)) = own.or_else(|| self.variant_by_name.get(name).copied())
                else {
                    let d = Diag::new(*span, format!("unknown variant `{}`", short_name(name)));
                    return Err(match self.module_name_hint(name, *span) {
                        Some(help) => d.help(help),
                        None => d,
                    });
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
                    .map(|v| short_name(&v.name).to_string())
                    .filter(|v| !covered.contains(v))
                    .collect();
                if missing.is_empty() {
                    return Ok(());
                }
                Err(
                    Diag::new(span, format!("match does not cover {}", missing.join(", ")))
                        .help("add the missing arms or a `_:` arm"),
                )
            }
            TyKind::Result(..) => {
                let mut covered = HashSet::new();
                for a in arms {
                    covers(&a.pat, &mut covered);
                }
                let missing: Vec<&str> = ["Ok", "Err"]
                    .into_iter()
                    .filter(|v| !covered.contains(*v))
                    .collect();
                if missing.is_empty() {
                    return Ok(());
                }
                Err(
                    Diag::new(span, format!("match does not cover {}", missing.join(", ")))
                        .help("add `Ok(v):` and `Err(e):` arms, or a `_:` arm"),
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
        let v = self.expr_here(cx, e)?;
        // every expression that gives an exact function is a site where it can become a
        // function value
        self.site(cx, e.id, v)
    }

    fn expr_here(&mut self, cx: &mut Cx, e: &'p Expr) -> Result<TExpr> {
        let span = e.span;
        match &e.kind {
            ExprKind::Int(n) => {
                let ty = self.t.fresh_var(true);
                Ok(self.mk(ty, span, TExprKind::Int(*n)))
            }
            ExprKind::Float(f) => {
                // v1: a float literal takes the float type it meets (`x:f32=0.5`)
                let ty = if self.v1 {
                    if !f.is_finite() {
                        return Err(float_too_big(span, "float"));
                    }
                    self.t.fresh_float_var()
                } else {
                    Ty::FLOAT
                };
                Ok(self.mk(ty, span, TExprKind::Float(*f)))
            }
            ExprKind::Bool(b) => Ok(self.mk(Ty::BOOL, span, TExprKind::Bool(*b))),
            ExprKind::Unit => Ok(self.mk(Ty::UNIT, span, TExprKind::Unit)),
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
                // v1: a literal number key keeps its type open, as a list element does, so a
                // parameter's declared type can still give it one (`h({1:2})` for
                // `h(m:{u8:int})`); every number type can be a key
                if !(self.v1 && self.t.is_numeric_var(kt)) {
                    let kt_known = need!(self, cx, kt, span);
                    if !self.t.supports_hash(kt_known) && self.t.is_concrete(kt_known) {
                        return Err(Diag::new(
                            span,
                            format!("{} cannot be a map key", self.t.display(kt_known)),
                        ));
                    }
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
                if self.t.num_info(v.ty).is_some_and(|i| !i.signed) {
                    let ty = self.t.display(v.ty);
                    return Err(Diag::new(span, format!("{ty} has no negative values"))
                        .help("to wrap around, subtract from zero with `0-%x`; to get a negative number, convert first: `int(x)`"));
                }
                Ok(self.mk(v.ty, span, TExprKind::Unary(UnOp::Neg, Box::new(v))))
            }
            ExprKind::Binary(op, a, b) => self.binary(cx, *op, a, b, span),
            ExprKind::Cond(c, a, b) => {
                let c = self.condition(cx, c)?;
                let mut a = self.expr(cx, a)?;
                let mut b = self.expr(cx, b)?;
                // `b==0?Err("zero"):a/b` is a result: the plain side is its success
                if self.wait_for_lift(cx, &[a.ty, b.ty]) {
                    return Ok(self.unknown(span));
                }
                if self.liftable(a.ty, b.ty) {
                    a = self.lift_ok(a, b.ty, "both sides of `?:`")?;
                } else if self.liftable(b.ty, a.ty) {
                    b = self.lift_ok(b, a.ty, "both sides of `?:`")?;
                }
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
                self.coerce_to(cx, ty, v, "the annotated value")
            }
            ExprKind::Apply { callee, args } => {
                let c = self.expr(cx, callee)?;
                self.call_value(cx, c, "this", args, span)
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
                        let i = self.int_operand(i, "list index")?;
                        Ok(self.mk(elem, span, TExprKind::Index(Box::new(b), Box::new(i))))
                    }
                    TyKind::Str => {
                        let i = self.expr(cx, idx)?;
                        let i = self.int_operand(i, "string index")?;
                        Ok(self.mk(Ty::STR, span, TExprKind::Index(Box::new(b), Box::new(i))))
                    }
                    TyKind::Map(k, v) => {
                        let i = self.expr(cx, idx)?;
                        let i = self.coerce_plain(k, i, "map key")?;
                        Ok(self.mk(v, span, TExprKind::Index(Box::new(b), Box::new(i))))
                    }
                    TyKind::Tuple(items) => {
                        let ExprKind::Int(n) = idx.kind else {
                            return Err(Diag::new(
                                idx.span,
                                "tuple index must be a literal number",
                            ));
                        };
                        let n = if n < 0 { n + items.len() as i128 } else { n };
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
                                let v = c.int_operand(v, "slice bound")?;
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
            ExprKind::Try(inner) => {
                let v = self.fallible_value(cx, inner, "?")?;
                let Some((ok, err)) = self.t.result_parts(v.ty) else {
                    return Ok(self.unknown(span));
                };
                if !cx.is_main {
                    let Some((_, ferr)) = cx.fallible else {
                        return Err(Diag::new(span, "`?` cannot pass an error up from here"));
                    };
                    if self.t.unify(ferr, err).is_err() {
                        return Err(Diag::new(
                            span,
                            format!(
                                "`?` passes up a {} error, but this function's errors are {}",
                                self.t.display(err),
                                self.t.display(ferr)
                            ),
                        )
                        .help("turn it into this function's error: `x??return Err(...)`"));
                    }
                }
                Ok(self.mk(ok, span, TExprKind::Try(Box::new(v))))
            }
            ExprKind::OrElse(value, fallback) => {
                let v = self.fallible_value(cx, value, "??")?;
                let Some((ok, _)) = self.t.result_parts(v.ty) else {
                    return Ok(self.unknown(span));
                };
                let mut fb = self.block(cx, fallback, true)?;
                match fb.value.take() {
                    Some(fv) => {
                        let fv = if self.is_float(ok) && self.t.shallow(fv.ty) == Ty::INT {
                            self.promote_float(*fv)
                        } else {
                            *fv
                        };
                        let fspan = fv.span;
                        let stored = matches!(v.kind, TExprKind::Index(..));
                        self.unify_at(ok, fv.ty, fspan, "the fallback after `??`")
                            .map_err(|d| {
                                // `m[k]??Err("missing")` on a map of results
                                if stored && d.help.is_none() && self.t.result_parts(fv.ty).is_some() {
                                    d.help("the value is a result stored in the collection, so `??` replaces its error with a success value, and a missing key or index still panics: test `k in m` or `i<len(xs)` first")
                                } else {
                                    d
                                }
                            })?;
                        fb.value = Some(Box::new(fv));
                    }
                    None if block_diverges(&fb) => {}
                    None => return Err(Diag::new(
                        span,
                        "the fallback after `??` must be a value, `break`, `continue` or `return`",
                    )),
                }
                Ok(self.mk(ok, span, TExprKind::OrElse(Box::new(v), fb)))
            }
            ExprKind::Ref(_) => Err(Diag::new(
                span,
                "`&` marks an argument that the called function changes, as in `f(&x)`",
            )),
        }
    }

    /// The operand of `?`, `??` or a `match` on `Ok`/`Err`: a result, or a builtin call or index
    /// that then reports bad data as a `T!str` error instead of panicking (`int(s)`, `float(s)`,
    /// `u8(x)`, `read(p)`, `write(p,s)`, `xs[i]`, `m[k]`, `s[i]`). Every conversion call counts,
    /// even one that cannot fail for its argument's type (`int(n)` of an int), so the same code
    /// works for every type a generic function is called with.
    fn fallible_value(&mut self, cx: &mut Cx, e: &'p Expr, op: &str) -> Result<TExpr> {
        let v = self.expr(cx, e)?;
        if cx.soft && matches!(v.kind, TExprKind::Index(..)) {
            let t = self.t.shallow(v.ty);
            if self.t.unbound_var(t).is_some() && !self.t.is_numeric_var(t) {
                // the element may still turn out to be a result, which changes what this
                // operator acts on: decide in a later pass, once later code has said
                cx.incomplete = true;
                return Ok(self.unknown(v.span));
            }
        }
        // A value that is already a result is what `?`, `??` and `match` act on, even when the
        // operation that produced it can fail too (`rs[i]` on a list of results): that operation
        // then panics, as it does without them. An element type that no code decides (`xs=[]`
        // and nothing more) keeps the operation catchable, so a fallback can decide the type.
        let recoverable = self.t.result_parts(v.ty).is_none()
            && matches!(
                &v.kind,
                TExprKind::Builtin(
                    Builtin::ToInt
                        | Builtin::ParseIntBase
                        | Builtin::ToFloatB
                        | Builtin::ReadFile
                        | Builtin::WriteFile,
                    _,
                ) | TExprKind::Index(..)
                    | TExprKind::Convert(..)
            );
        if recoverable {
            let rty = self.t.result(v.ty, Ty::STR);
            let span = v.span;
            return Ok(self.mk(rty, span, TExprKind::Recover(Box::new(v))));
        }
        let ty = need!(self, cx, v.ty, e.span);
        if self.t.result_parts(ty).is_none() {
            return Err(Diag::new(
                e.span,
                format!("`{op}` needs something that can fail, but this is {}", self.t.display(ty)),
            )
            .help(if self.v1 {
                "only results (`T!E`), conversions such as `int(s)` and `u8(x)`, `read` `write`, and `xs[i]` `m[k]` can fail; `?`, `??` and `match` catch the failure of the operation they follow, not of those inside it"
            } else {
                "`?` and `??` apply to results (`T!E`), to `int` `float` `read` `write`, and to `xs[i]` `m[k]`"
            }));
        }
        Ok(v)
    }

    fn hinted_var(&mut self, cx: &mut Cx, node: NodeId) -> Ty {
        if let Some(&h) = cx.hints.get(&node) {
            // kept for every later pass of this instance, so what a pass learns stays learned
            cx.new_hints.push((node, h));
            return h;
        }
        let v = self.t.fresh_var(false);
        cx.new_hints.push((node, v));
        v
    }

    /// Unify the types of a list of expressions (promoting ints to float if any item is a float).
    fn unify_all(&mut self, items: &mut [TExpr], ctx: &str) -> Result<Ty> {
        if self.v1 && items.iter().all(|i| self.is_numberish(i.ty)) {
            // the number type that holds every item
            let mut j = items[0].ty;
            for it in items.iter().skip(1) {
                j = match self.num_join(j, it.ty) {
                    Some(t) => t,
                    None => return Err(self.mix_error(j, it.ty, it.span, ctx)),
                };
            }
            for it in items.iter_mut() {
                let e = std::mem::replace(
                    it,
                    TExpr {
                        ty: Ty::UNIT,
                        span: Span::default(),
                        kind: TExprKind::Unit,
                    },
                );
                *it = self.widen_or_keep(e, j);
            }
            return Ok(j);
        }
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
            TyKind::Closure(_) | TyKind::Fn(..) | TyKind::Unit | TyKind::Never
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
        if let Some(def) = self.fns.get(n) {
            if def.params.iter().any(|p| p.inout) {
                return Err(Diag::new(
                    span,
                    format!("`{n}` changes its `&` parameters, so it cannot be used as a value"),
                )
                .help("call it directly"));
            }
            let arity = (def.params.len(), false);
            let ty = self
                .t
                .closure(ClosureOrigin::Func(n.to_string()), vec![], arity);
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
        if BUILTIN_VALUES.contains(&short_name(n)) {
            return self
                .builtin_call(cx, short_name(n), None, &[], span)
                .map(|o| o.unwrap());
        }
        if self.global_names.contains(n) && !cx.is_main {
            return Err(Diag::new(
                span,
                format!("top-level variable `{n}` is used here before the program assigns it"),
            )
            .help("assign it before the first call of this function"));
        }
        let full = n;
        let n = short_name(n);
        if cx.is_main && self.top_names.contains(full) {
            return Err(
                Diag::new(span, format!("`{n}` is used here before it is set"))
                    .help("statements run in order: set it on an earlier line"),
            );
        }
        if !cx.is_main {
            if let Some(binding) = top_pattern_binding(self.main, full) {
                return Err(Diag::new(binding, format!(
                    "top-level pattern variable `{n}` cannot be read directly by a function"
                )).help(format!("pass `{n}` to the function as an argument, or assign it to a separate top-level variable")));
            }
        }
        let mut candidates: Vec<&str> = cx.scope.keys().map(|s| s.as_str()).collect();
        candidates.extend(visible(self.fns.keys().copied(), module_of(full)));
        candidates.extend(crate::check_builtins::BUILTIN_NAMES.iter().copied());
        let mut d = Diag::new(span, format!("unknown name `{n}`"));
        if let Some(help) = self.module_name_hint(full, span) {
            d = d.help(help);
        } else if let Some(help) = crate::check_builtins::python_alias(n, self.v1) {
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
            let ty = match self.need_known(cx, te.ty, e.span)? {
                Some(t) => t,
                None => return Ok(self.unknown(e.span)),
            };
            captures.push((n, ty));
            values.push(TExpr { ty, ..te });
        }
        let named = params.as_ref().map(|p| p.len());
        let arity = match named {
            Some(n) => (n, false),
            None if uses_placeholder(body) => (1, false),
            None => (0, true),
        };
        let ty = self.t.closure(ClosureOrigin::Lambda(e.id), captures, arity);
        Ok(self.mk(ty, e.span, TExprKind::MakeClosure(values)))
    }

    /// v1: `v`, an exact function made or read at `node`, seen through that site's variable. Two
    /// different functions that meet (in a list, a field, a variable, the branches of `?:`) turn
    /// their sites into one function type, and from then on each site makes a function value
    /// (see `VarState::site`). A function that meets no other stays exact: free to pass and call.
    fn site(&mut self, cx: &mut Cx, node: NodeId, v: TExpr) -> Result<TExpr> {
        let clo = self.t.shallow(v.ty);
        if !self.v1 || !matches!(self.t.kind(clo), TyKind::Closure(_)) {
            return Ok(v);
        }
        let key = node + SITE_HINT;
        let site = match cx.hints.get(&key) {
            // a site lasts as long as its instance (other hints last one pass)
            Some(&s) => {
                cx.new_hints.push((key, s));
                s
            }
            None => {
                let s = self.t.site_var(clo);
                cx.hints.insert(key, s);
                cx.new_hints.push((key, s));
                s
            }
        };
        let now = self.t.shallow(site);
        if self.t.fn_parts(now).is_some() {
            return self.box_fn(cx, v, now, "");
        }
        if now != clo {
            // the same site, with captured values whose types are now known better
            self.t.rebind_site(site, clo);
        }
        Ok(TExpr { ty: site, ..v })
    }

    /// v1: the exact function `v` as a value of the function type `fty`: an instance of it for
    /// those parameter types, whose result must be the function type's result. `ctx` names the
    /// place that holds it, if any.
    fn box_fn(&mut self, cx: &mut Cx, v: TExpr, fty: Ty, ctx: &str) -> Result<TExpr> {
        let (params, ret) = self.t.fn_parts(fty).expect("a function type");
        let clo = self.t.shallow(v.ty);
        let (arity, flex) = self.t.arity(clo);
        let at = if ctx.is_empty() {
            String::new()
        } else {
            format!("{ctx}: ")
        };
        if !(arity == params.len() || flex && params.len() == 1) {
            return Err(Diag::new(
                v.span,
                format!(
                    "{at}this function takes {}, but it is used as {}, which takes {}",
                    args_count(arity),
                    self.t.display(fty),
                    args_count(params.len())
                ),
            ));
        }
        let mut tys = Vec::new();
        for p in params {
            self.t.default_numeric(p);
            let r = self.t.resolve(p);
            if !self.t.is_concrete(r) {
                if cx.soft {
                    cx.incomplete = true;
                    return Ok(self.mk(fty, v.span, TExprKind::MakeFn(FnId::MAX, Box::new(v))));
                }
                return Err(Diag::new(
                    v.span,
                    "cannot infer the parameter types of this function value",
                )
                .help("write the type where the functions are kept, e.g. `fs:[int->int]=[]` or `type B(on:str->())`"));
            }
            tys.push(r);
        }
        let (fid, r) = self.call_closure(clo, &tys, v.span)?;
        if self.t.unify(ret, r).is_err() {
            return Err(Diag::new(
                v.span,
                format!(
                    "{at}this function returns {}, but it is used as {}, which returns {}",
                    self.shown(r),
                    self.t.display(fty),
                    self.shown(ret)
                ),
            ));
        }
        Ok(self.mk(fty, v.span, TExprKind::MakeFn(fid, Box::new(v))))
    }

    /// v1: the instance that calls a function value of type `fty` held as its environment, for
    /// builtins that call a lambda they get (`xs.map(f)` with a function value `f`).
    pub(crate) fn fn_adapter(&mut self, fty: Ty) -> (FnId, Ty) {
        let fty = self.t.resolve(fty);
        let key = InstKey::Adapter(fty);
        let ret = self.t.fn_parts(fty).expect("a function type").1;
        if let Some(&id) = self.insts.get(&key) {
            return (id, ret);
        }
        let id = self.new_slot(key, ret);
        let tfn = self.adapter_body(id, fty);
        let slot = &mut self.slots[id as usize];
        slot.state = SlotState::Done;
        slot.tfn = Some(tfn);
        (id, ret)
    }

    fn adapter_body(&mut self, id: FnId, fty: Ty) -> TFn {
        let (params, ret) = self.t.fn_parts(fty).expect("a function type");
        let span = Span::default();
        let locals: Vec<(String, Ty)> = params
            .iter()
            .enumerate()
            .map(|(i, &p)| (format!("a{i}"), p))
            .collect();
        let args = (0..params.len())
            .map(|i| self.mk(params[i], span, TExprKind::Local(i as LocalId)))
            .collect();
        let callee = self.mk(fty, span, TExprKind::EnvSelf);
        let call = self.mk(ret, span, TExprKind::CallFn(Box::new(callee), args));
        TFn {
            name: format!("fncall_{id}"),
            params: (0..params.len() as LocalId).collect(),
            inout: vec![false; params.len()],
            env: Some(fty),
            ret,
            locals,
            body: TBlock {
                stmts: vec![],
                value: Some(Box::new(call)),
            },
            span,
        }
    }

    /// Call the function value `callee` (an exact function or a function value) with `args`.
    fn call_value(
        &mut self,
        cx: &mut Cx,
        callee: TExpr,
        what: &str,
        args: &'p [Expr],
        span: Span,
    ) -> Result<TExpr> {
        let fty = need!(self, cx, callee.ty, callee.span);
        if let Some((params, ret)) = self.t.fn_parts(fty) {
            if params.len() != args.len() {
                return Err(Diag::new(
                    span,
                    format!(
                        "{what} takes {} but is called with {}",
                        args_count(params.len()),
                        args.len()
                    ),
                ));
            }
            let targs = self.args(cx, args)?;
            let mut out = Vec::new();
            for (i, (a, p)) in targs.into_iter().zip(params).enumerate() {
                out.push(self.coerce_to(cx, p, a, &format!("argument {} of {what}", i + 1))?);
            }
            return Ok(self.mk(ret, span, TExprKind::CallFn(Box::new(callee), out)));
        }
        if !matches!(self.t.kind(fty), TyKind::Closure(_)) {
            return Err(Diag::new(
                callee.span,
                format!("{what} is a {}, not a function", self.t.display(fty)),
            ));
        }
        let targs = self.args(cx, args)?;
        let tys = match self.arg_types(cx, &targs, span)? {
            Some(t) => t,
            None => return Ok(self.unknown(span)),
        };
        let (fid, ret) = self.call_closure(fty, &tys, span)?;
        Ok(self.mk(
            ret,
            span,
            TExprKind::CallClosure(fid, Box::new(callee), targs),
        ))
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
                        let x = self.coerce_to(cx, elem, x, "`in`")?;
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
            BitAnd | BitOr | BitXor | Shl | Shr | WAdd | WSub | WMul | WShl if self.v1 => {
                let sym = op.symbol();
                for v in [&x, &y] {
                    if !self.is_intlike(v.ty) {
                        let t = need!(self, cx, v.ty, v.span);
                        return Err(Diag::new(
                            v.span,
                            format!("`{sym}` needs integers, not {}", self.t.display(t)),
                        ));
                    }
                }
                if matches!(op, Shl | Shr | WShl) {
                    // the result has the left side's type; the count is any integer
                    self.t.default_numeric(y.ty);
                    let ty = x.ty;
                    return Ok(bin(self, ty, x, y));
                }
                let (x, y) = self.promote(x, y, span, &format!("`{sym}`"))?;
                let ty = x.ty;
                Ok(bin(self, ty, x, y))
            }
            BitAnd | BitOr | BitXor | Shl | Shr | WAdd | WSub | WMul | WShl => {
                self.unify_at(Ty::INT, x.ty, x.span, &format!("`{}`", op.symbol()))?;
                self.unify_at(Ty::INT, y.ty, y.span, &format!("`{}`", op.symbol()))?;
                Ok(bin(self, Ty::INT, x, y))
            }
            Add | Sub | Mul | Div | FloorDiv | Mod | Pow => {
                let (xt, yt) = (self.t.shallow(x.ty), self.t.shallow(y.ty));
                if self.v1 && self.is_numberish(xt) && self.is_numberish(yt) {
                    let (x, y) = self.promote(x, y, span, &format!("`{}`", op.symbol()))?;
                    // `/` on integers gives a float; on a float type, that type
                    if op == Div && !self.is_float(x.ty) {
                        let (x, y) = (self.promote_float(x), self.promote_float(y));
                        return Ok(bin(self, Ty::FLOAT, x, y));
                    }
                    let ty = x.ty;
                    return Ok(bin(self, ty, x, y));
                }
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
                        let y = self.int_operand(y, "repetition count")?;
                        Ok(bin(self, xt, x, y))
                    }
                    (Mul, _, TyKind::Str | TyKind::List(_)) if self.is_intlike(xt) => {
                        self.t.default_numeric(xt);
                        let x = self.int_operand(x, "repetition count")?;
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
            let callee = self.mk(fty, name_span, kind);
            return self.call_value(cx, callee, &format!("`{name}`"), args, span);
        }
        if self.fns.contains_key(name) {
            let targs = self.fn_args(cx, args)?;
            return self.call_fn(cx, name, targs, span);
        }
        if let Some((index, b)) = self
            .bindings
            .iter()
            .enumerate()
            .find(|(_, b)| b.primitive == name)
        {
            if b.args.len() != args.len() {
                return Err(Diag::new(span, "wrong native argument count"));
            }
            let mut typed = Vec::new();
            for (a, abi) in args.iter().zip(&b.args) {
                let v = self.expr(cx, a)?;
                typed.push(self.coerce_to(cx, abi.scalar(), v, "native argument")?);
            }
            let ret = if b.output == crate::native::Abi::TextResult {
                self.t.result(Ty::STR, Ty::STR)
            } else {
                b.output.scalar()
            };
            return Ok(self.mk(
                ret,
                span,
                TExprKind::Builtin(
                    Builtin::Native(
                        u32::try_from(index).map_err(|_| Diag::new(span, "too many C bindings"))?,
                    ),
                    typed,
                ),
            ));
        }
        // Only bundled project modules can name these intrinsics. A plain
        // --v1 file with a coincidentally named local module is not a project.
        if self.bindings.iter().any(|b| b.host)
            && matches!(
                name,
                "std.tasks._map"
                    | "std.http._serve"
                    | "std.tasks._cancelled"
                    | "std.tasks._cancel"
                    | "std.tasks._drain"
                    | "std.tasks._worker"
                    | "std.tasks._wait"
            )
        {
            let typed = self.args(cx, args)?;
            return self
                .builtin_typed(cx, name, typed, span)?
                .ok_or_else(|| Diag::new(span, "unknown task primitive"));
        }
        // inside a module, `geo.len` is the module's own `len` or else the builtin `len`
        let full = name;
        let name = short_name(name);
        if self.v1 && (name == "Ok" || name == "Err") {
            if args.len() != 1 {
                return Err(Diag::new(
                    span,
                    format!("`{name}` takes one value: `{name}(x)`"),
                ));
            }
            let v = self.expr(cx, &args[0])?;
            let other = self.t.fresh_var(false);
            let (ty, kind) = if name == "Ok" {
                (self.t.result(v.ty, other), TExprKind::MakeOk(Box::new(v)))
            } else {
                (self.t.result(other, v.ty), TExprKind::MakeErr(Box::new(v)))
            };
            return Ok(self.mk(ty, span, kind));
        }
        if let Some(&rty) = self.type_by_name.get(full) {
            let name = full;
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
                vals.push(self.coerce_to(cx, fty, v, &format!("field `{fname}` of `{name}`"))?);
            }
            return Ok(self.mk(rty, span, TExprKind::Record(vals)));
        }
        if let Some(&(ety, idx)) = self.variant_by_name.get(full) {
            let name = full;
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
                vals.push(self.coerce_to(cx, fty, v, &format!("field `{fname}` of `{name}`"))?);
            }
            return Ok(self.mk(ety, span, TExprKind::Variant(idx, vals)));
        }
        if let Some(e) = self.builtin_call(cx, name, None, args, span)? {
            return Ok(e);
        }
        let mut candidates = visible(self.fns.keys().copied(), module_of(full));
        candidates.extend(crate::check_builtins::BUILTIN_NAMES.iter().copied());
        let mut d = Diag::new(name_span, format!("unknown function `{name}`"));
        if let Some(help) = self.module_name_hint(full, name_span) {
            d = d.help(help);
        } else if let Some(help) = crate::check_builtins::python_alias(name, self.v1) {
            d = d.help(help);
        } else if let Some(best) = closest(name, &candidates) {
            d = d.help(format!("did you mean `{best}`?"));
        }
        Err(d)
    }

    pub(crate) fn args(&mut self, cx: &mut Cx, args: &'p [Expr]) -> Result<Vec<TExpr>> {
        args.iter().map(|a| self.expr(cx, a)).collect()
    }

    /// Arguments of a call to a top-level function, where `&place` (v1) passes a place that the
    /// function changes.
    fn fn_args(&mut self, cx: &mut Cx, args: &'p [Expr]) -> Result<Vec<TExpr>> {
        args.iter()
            .map(|a| match &a.kind {
                ExprKind::Ref(inner) => self.ref_arg(cx, inner, a.span),
                _ => self.expr(cx, a),
            })
            .collect()
    }

    fn ref_arg(&mut self, cx: &mut Cx, inner: &'p Expr, span: Span) -> Result<TExpr> {
        if !matches!(
            inner.kind,
            ExprKind::Name(_) | ExprKind::Index(..) | ExprKind::Method { args: None, .. }
        ) {
            return Err(Diag::new(
                inner.span,
                "`&` needs a variable or a part of one (`&x`, `&x.field`, `&xs[i]`)",
            )
            .help("to pass a value that is not stored anywhere, store it in a variable first"));
        }
        let p = self.place(cx, inner)?;
        Ok(self.mk(p.ty, span, TExprKind::Ref(Box::new(p))))
    }

    /// v1: `&` arguments go exactly to `&` parameters, and no two of them share a variable.
    fn check_refs(&self, cx: &Cx, name: &str, targs: &[TExpr]) -> Result<()> {
        let def = self.fns[name];
        let mut roots: Vec<(Root, Span)> = Vec::new();
        for (p, a) in def.params.iter().zip(targs) {
            match (&a.kind, p.inout) {
                (TExprKind::Ref(pl), true) => {
                    let root = pl.root();
                    if let Some((_, first)) = roots.iter().find(|(r, _)| *r == root) {
                        let _ = first;
                        let rn = match root {
                            Root::Local(l) => cx.locals[l as usize].0.clone(),
                            Root::Global(g) => self.globals[g as usize].0.clone(),
                        };
                        return Err(Diag::new(
                            a.span,
                            format!("`{rn}` is passed with `&` twice: `{name}` cannot change one variable through two parameters"),
                        )
                        .help("pass it once, or copy one part into a new variable first"));
                    }
                    roots.push((root, a.span));
                }
                (TExprKind::Ref(_), false) => {
                    return Err(Diag::new(
                        a.span,
                        format!("`{name}` does not change `{}`, so it takes no `&`", p.name),
                    )
                    .help(format!(
                        "remove the `&`, or declare the parameter as `&{}` so that `{name}` can change it",
                        p.name
                    )))
                }
                (_, true) => {
                    return Err(Diag::new(
                        a.span,
                        format!("`{name}` changes its argument `{}` in place: pass it with `&`", p.name),
                    )
                    .help(format!("write `{name}(&x,..)` or `x.{name}(..)`, where `x` is a variable")))
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn arg_types(&mut self, cx: &mut Cx, args: &[TExpr], span: Span) -> Result<Option<Vec<Ty>>> {
        let mut tys = Vec::new();
        for a in args {
            match self.need_known(cx, a.ty, span)? {
                Some(t) => tys.push(t),
                None => return Ok(None),
            }
        }
        Ok(Some(tys))
    }

    /// Argument types for a top-level function's instance. In v1's last pass, the parts of an
    /// argument that are still unknown (the elements of an empty `[]` or `{}`) stay open, so the
    /// function's body decides them: `m={}` then `count(&m,k)` learns `m`'s types from `m[k]`.
    fn call_arg_types(
        &mut self,
        cx: &mut Cx,
        args: &[TExpr],
        span: Span,
    ) -> Result<Option<Vec<Ty>>> {
        if cx.soft || !self.v1 {
            return self.arg_types(cx, args, span);
        }
        let mut tys = Vec::new();
        for a in args {
            self.t.default_numeric(a.ty);
            let r = self.t.resolve_keeping_sites(a.ty);
            let shaped = self.t.unbound_var(self.t.shallow(r)).is_none();
            if shaped && !self.t.is_concrete(r) {
                tys.push(r);
                continue;
            }
            match self.need_known(cx, a.ty, span)? {
                Some(t) => tys.push(t),
                None => return Ok(None),
            }
        }
        Ok(Some(tys))
    }

    /// v1: give each literal number in an argument the number type that the parameter declares at
    /// the same place: `h(5)` and `h([1,2])` for `h(x:u8)` and `h(xs:[u8])`. Literals stored in a
    /// variable first are not touched, so a variable is never narrowed.
    fn literals_take(&mut self, arg: Ty, want: Ty) {
        let (arg, want) = (self.t.shallow(arg), self.t.shallow(want));
        if self.t.is_numeric_var(arg) {
            if !self.t.is_stored_var(arg) && self.t.num_info(want).is_some() {
                let _ = self.t.unify(arg, want);
            }
            return;
        }
        match (self.t.kind(arg).clone(), self.t.kind(want).clone()) {
            (TyKind::List(a), TyKind::List(w)) | (TyKind::Set(a), TyKind::Set(w)) => {
                self.literals_take(a, w)
            }
            (TyKind::Map(ak, av), TyKind::Map(wk, wv))
            | (TyKind::Result(ak, av), TyKind::Result(wk, wv)) => {
                self.literals_take(ak, wk);
                self.literals_take(av, wv);
            }
            (TyKind::Tuple(a), TyKind::Tuple(w)) if a.len() == w.len() => {
                for (x, y) in a.into_iter().zip(w) {
                    self.literals_take(x, y);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn call_fn(
        &mut self,
        cx: &mut Cx,
        name: &str,
        targs: Vec<TExpr>,
        span: Span,
    ) -> Result<TExpr> {
        if self.v1 {
            // a literal argument takes the number type its parameter declares (`f(x:u8)` called
            // as `f(5)`), as a literal does wherever it meets a type; one stored in a variable
            // first is an `int`, as everywhere
            let def = self.fns[name];
            for (p, a) in def.params.iter().zip(&targs) {
                if let (Some(te), false) = (&p.ty, p.inout) {
                    let want = self.type_expr(te)?;
                    self.literals_take(a.ty, want);
                }
            }
        }
        let tys = match self.call_arg_types(cx, &targs, span)? {
            Some(t) => t,
            None => return Ok(self.unknown(span)),
        };
        let (fid, ret) = self.instantiate_fn(name, &tys, span)?;
        if self.v1 {
            self.check_refs(cx, name, &targs)?;
        }
        // annotated float parameters accept ints (and in v1, every value that converts without
        // loss)
        let def = self.fns[name];
        let mut out = Vec::new();
        for (p, a) in def.params.iter().zip(targs) {
            if self.v1 {
                let a = match &p.ty {
                    Some(pt) => {
                        let want = self.type_expr(pt)?;
                        if p.inout && self.t.num_info(self.t.shallow(want)).is_some() {
                            // the function writes a value of the parameter's type back into the
                            // caller's place, so the place must have exactly that type
                            let at = self.t.shallow(a.ty);
                            if self.t.num_info(at).is_some() && at != self.t.shallow(want) {
                                return Err(Diag::new(
                                    a.span,
                                    format!(
                                        "`{name}` changes its `&{}` parameter as {}, so the variable passed must be {} too, not {}",
                                        p.name,
                                        self.shown(want),
                                        self.shown(want),
                                        self.shown(at)
                                    ),
                                )
                                .help(format!(
                                    "a `&` argument is not converted: give the variable the type {} where it is made",
                                    self.shown(want)
                                )));
                            }
                        }
                        let exact = matches!(self.t.kind(self.t.shallow(a.ty)), TyKind::Closure(_));
                        if exact && self.t.fn_parts(want).is_some() {
                            self.box_fn(cx, a, want, &format!("argument `{}` of `{name}`", p.name))?
                        } else {
                            self.widen_or_keep(a, want)
                        }
                    }
                    None => a,
                };
                out.push(a);
                continue;
            }
            let int_arg = self.t.shallow(a.ty) == Ty::INT;
            if let Some(pt) = p.ty.as_ref().filter(|_| int_arg) {
                let want = self.type_expr(pt)?;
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
        // the function `x.f` calls: this module's own `f`, or `f` in the module of the type of
        // `x` when that type is known before `x` is checked (for `&` receivers and builtins)
        let short = short_name(name);
        let peeked = self.peek_type(cx, recv);
        let user = self.method_fn(name, peeked, name_span)?;
        if let (true, Some(a), Some(t)) = (self.v1, args, peeked) {
            // `b.on(x)` calls the function held in field `on`: a field comes first, as in `b.on`
            if let Some(i) = self.fn_field(t, short) {
                self.field_or_function(&user, t, short, a.len(), name_span)?;
                let r = self.expr(cx, recv)?;
                let fty = self.field_type(t, i);
                let callee = self.mk(fty, name_span, TExprKind::Field(Box::new(r), i));
                return self.call_value(cx, callee, &format!("field `{short}`"), a, span);
            }
        }
        if crate::check_builtins::MUTATING.contains(&short) && user.is_none() {
            if let Some(e) = self.builtin_call(cx, short, Some(recv), args.unwrap_or(&[]), span)? {
                return Ok(e);
            }
        }
        // `x.f(..)` where `f(&p,..)` changes its first parameter: `x` is passed as `&x`
        let changes_recv = user
            .as_ref()
            .is_some_and(|u| self.fns[u.as_str()].params.first().is_some_and(|p| p.inout));
        if changes_recv {
            let name = user.expect("checked above");
            let name = name.as_str();
            let r = self.ref_arg(cx, recv, recv.span).map_err(|d| {
                d.help(format!(
                    "`{name}` changes its first argument, so the value before `.{name}` must be a variable or a part of one"
                ))
            })?;
            let mut all = vec![r];
            all.extend(self.fn_args(cx, args.unwrap_or(&[]))?);
            return self.call_fn(cx, name, all, span);
        }
        let r = self.expr(cx, recv)?;
        if let (true, Some(a)) = (self.v1, args) {
            // `b.on(x)` calls the function held in field `on` of `b`
            if let TyKind::Record(rid) = *self.t.kind(self.t.shallow(r.ty)) {
                let rec = &self.t.records[rid as usize];
                if let Some(i) = rec.fields.iter().position(|f| f.0 == short) {
                    let fty = rec.fields[i].1;
                    let ft = self.t.shallow(fty);
                    if self.t.unbound_var(ft).is_some() && !self.t.is_numeric_var(ft) && cx.soft {
                        cx.incomplete = true;
                        return Ok(self.unknown(span));
                    }
                    if matches!(self.t.kind(ft), TyKind::Closure(_) | TyKind::Fn(..)) {
                        self.field_or_function(&user, r.ty, short, a.len(), name_span)?;
                        let callee =
                            self.mk(fty, name_span, TExprKind::Field(Box::new(r), i as u32));
                        return self.call_value(cx, callee, &format!("field `{short}`"), a, span);
                    }
                    if user.is_none() && !self.fns.contains_key(name) {
                        return Err(Diag::new(
                            name_span,
                            format!(
                                "field `{short}` of `{}` holds {}, not a function",
                                self.t.display(r.ty),
                                self.shown(fty)
                            ),
                        )
                        .help(format!("read it without parentheses: `.{short}`")));
                    }
                }
            }
        }
        if args.is_none() {
            if let Some(rty) = self.need(cx, r.ty, recv.span)? {
                if let Some((index, ty)) = self.record_field(rty, short) {
                    return Ok(self.mk(ty, span, TExprKind::Field(Box::new(r), index)));
                }
            } else {
                return Ok(self.unknown(span));
            }
        }
        let targs = match args {
            Some(a) if user.is_some() || self.fns.contains_key(name) => self.fn_args(cx, a)?,
            Some(a) => self.args(cx, a)?,
            None => vec![],
        };
        self.method_on(cx, r, name, Some(targs), name_span, span)
    }

    /// v1: `b.on(x)` calls the function in field `on`, so a function `on` that `b.on(x)` could
    /// also mean (v0's reading) makes the call ambiguous.
    fn field_or_function(
        &self,
        user: &Option<String>,
        t: Ty,
        field: &str,
        nargs: usize,
        span: Span,
    ) -> Result<()> {
        let Some(f) = user
            .as_ref()
            .filter(|f| self.fns[f.as_str()].params.len() == nargs + 1)
        else {
            return Ok(());
        };
        let ty = self.t.display(t);
        Err(Diag::new(
            span,
            format!("`.{field}(..)` could call the function in field `{field}` of `{ty}` or the function `{f}`"),
        )
        .help(format!("write `(x.{field})(..)` to call the field or `{f}(x,..)` to call the function, or rename one of them")))
    }

    /// The index of record field `name` of type `t`, when it holds a function.
    fn fn_field(&self, t: Ty, name: &str) -> Option<u32> {
        let TyKind::Record(rid) = *self.t.kind(self.t.shallow(t)) else {
            return None;
        };
        let rec = &self.t.records[rid as usize];
        let i = rec.fields.iter().position(|f| f.0 == name)?;
        self.is_function(rec.fields[i].1).then_some(i as u32)
    }

    fn record_field(&self, t: Ty, name: &str) -> Option<(u32, Ty)> {
        let TyKind::Record(rid) = *self.t.kind(self.t.shallow(t)) else {
            return None;
        };
        self.t.records[rid as usize]
            .fields
            .iter()
            .enumerate()
            .find(|(_, f)| f.0 == name)
            .map(|(index, field)| (index as u32, field.1))
    }

    fn field_type(&self, t: Ty, i: u32) -> Ty {
        let TyKind::Record(rid) = *self.t.kind(self.t.shallow(t)) else {
            unreachable!("a record")
        };
        self.t.records[rid as usize].fields[i as usize].1
    }

    /// Look in the file that actually produced the diagnostic, not the main file and not
    /// a transitive import. Two aliases for the same import are equivalent; use the first.
    fn module_alias(&self, path: &str, at: Span) -> Option<&str> {
        let i = self
            .module_uses
            .partition_point(|(start, _)| *start <= at.lo);
        let uses = i
            .checked_sub(1)
            .map_or(self.main_uses, |j| self.module_uses[j].1.as_slice());
        uses.iter()
            .find(|u| u.path == path)
            .map(|u| u.alias.as_str())
    }

    /// For an unknown bare name that a module defines: `area` after `use geo` is `geo.area`,
    /// and so for its values, types and variants (`geo.Circle`).
    fn module_name_hint(&self, full: &str, at: Span) -> Option<String> {
        let (site, short) = (module_of(full), short_name(full));
        if short.starts_with('_') {
            return None;
        }
        let found = self
            .fns
            .keys()
            .copied()
            .chain(self.top_names.iter().map(String::as_str))
            .chain(self.type_by_name.keys().map(String::as_str))
            .chain(self.variant_by_name.keys().map(String::as_str))
            .filter(|k| short_name(k) == short && !module_of(k).is_empty() && module_of(k) != site)
            .min_by_key(|k| (self.module_alias(module_of(k), at).is_none(), *k))?;
        let path = module_of(found);
        Some(match self.module_alias(path, at) {
            Some(alias) => format!("`{short}` belongs to module `{path}`: write `{alias}.{short}`"),
            None => format!(
                "`{short}` belongs to module `{path}`, which this file does not use: add `use {path}`, then write `{}.{short}`",
                path.rsplit('.').next().unwrap_or(path)
            ),
        })
    }

    /// The user function `x.name(..)` calls: this file's own `name`, else `name` of the module
    /// that defines the type of `x` (`recv`, when known). In v1 a function whose first parameter
    /// has a written type is a method of that type only, so `s.items.push(x)` still reaches the
    /// builtin in a file that defines `push(&s:Stack,x)`.
    fn method_fn(&mut self, name: &str, recv: Option<Ty>, span: Span) -> Result<Option<String>> {
        if self.fns.contains_key(name) && self.first_param_fits(name, recv)? {
            // the module that defines the receiver's type may have a function of this name too
            if let Some(t) = recv {
                if let Ok(Some(f)) = self.type_method(t, name, span) {
                    if self.first_param_fits(&f, recv)? {
                        let (fmod, short) = (module_of(&f), short_name(&f));
                        let here = match module_of(name) {
                            "" => "this file".to_string(),
                            m => format!("module `{m}`"),
                        };
                        let qualified = match self.module_alias(fmod, span) {
                            Some(alias) => format!("`{alias}.{short}(x)`"),
                            None => format!(
                                "add `use {fmod}` and call `{}.{short}(x)`",
                                short_name(fmod)
                            ),
                        };
                        let tn = self.t.display(t);
                        return Err(Diag::new(
                            span,
                            format!("`.{short}` could call the `{short}` of {here} or of module `{fmod}`, which defines `{}`", short_name(&tn)),
                        )
                        .help(format!("call the one you mean as a function: `{short}(x)`, or {qualified} for the module's")));
                    }
                }
            }
            return Ok(Some(name.to_string()));
        }
        match recv {
            Some(t) => match self.type_method(t, name, span)? {
                Some(f) if self.first_param_fits(&f, recv)? => Ok(Some(f)),
                _ => Ok(None),
            },
            None => Ok(None),
        }
    }

    /// Whether a receiver of type `recv` fits the first parameter of `f`: always in v0, and
    /// whenever either type is not written or not known yet.
    fn first_param_fits(&mut self, f: &str, recv: Option<Ty>) -> Result<bool> {
        let (Some(recv), true) = (recv, self.v1) else {
            return Ok(true);
        };
        let Some(te) = self.fns[f].params.first().and_then(|p| p.ty.as_ref()) else {
            return Ok(true);
        };
        let want = self.type_expr(te)?;
        let r = self.t.shallow(recv);
        if self.t.unbound_var(r).is_some() {
            return Ok(true);
        }
        if let (Some(a), Some(b)) = (self.t.num_info(r), self.t.num_info(want)) {
            return Ok(a.fits_in(b));
        }
        Ok(self.t.resolve(r) == self.t.resolve(want))
    }

    /// The type of `e` when it can be known without checking `e`: a variable, or fields and
    /// elements of one.
    fn peek_type(&mut self, cx: &mut Cx, e: &Expr) -> Option<Ty> {
        let t = match &e.kind {
            ExprKind::Name(n) => {
                if let Some(&id) = cx.scope.get(n) {
                    cx.locals[id as usize].1
                } else if let Some(i) = cx.captures.iter().position(|(c, _)| c == n) {
                    cx.captures[i].1
                } else {
                    self.globals[*self.global_ids.get(n)? as usize].1
                }
            }
            ExprKind::Placeholder => cx.locals[cx.placeholder? as usize].1,
            ExprKind::Method {
                recv,
                name,
                args: None,
                ..
            } => {
                let r = self.peek_type(cx, recv)?;
                let TyKind::Record(rid) = *self.t.kind(self.t.shallow(r)) else {
                    return None;
                };
                let rec = &self.t.records[rid as usize];
                rec.fields.iter().find(|f| f.0 == short_name(name))?.1
            }
            ExprKind::Index(x, _) => {
                let r = self.peek_type(cx, x)?;
                match self.t.kind(self.t.shallow(r)) {
                    TyKind::List(e) => *e,
                    TyKind::Map(_, v) => *v,
                    _ => return None,
                }
            }
            _ => return None,
        };
        Some(self.t.shallow(t))
    }

    /// v1 modules: the function `x.name(..)` calls through the type of `x`, which is `f` of the
    /// module that defines that type. `name` carries the module of the call (`geo.f` inside the
    /// module `geo`, plain `f` in the main file), which may use the module's private names.
    fn type_method(&self, ty: Ty, name: &str, span: Span) -> Result<Option<String>> {
        let type_name = match self.t.kind(self.t.shallow(ty)) {
            TyKind::Record(r) => &self.t.records[*r as usize].name,
            TyKind::Enum(e) => &self.t.enums[*e as usize].name,
            _ => return Ok(None),
        };
        let (home, short) = (module_of(type_name), short_name(name));
        let key = if home.is_empty() {
            short.to_string()
        } else {
            format!("{home}.{short}")
        };
        if key == name || !self.fns.contains_key(key.as_str()) {
            return Ok(None);
        }
        if short.starts_with('_') && home != module_of(name) {
            return Err(
                Diag::new(span, format!("`{short}` is private to module `{home}`"))
                    .help("names starting with `_` can only be used inside their own module"),
            );
        }
        Ok(Some(key))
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
        if let Some(f) = self.method_fn(name, Some(recv_ty), name_span)? {
            return self.call_fn(cx, &f, all, span);
        }
        let full = name;
        let name = short_name(name);
        if crate::check_builtins::BUILTIN_NAMES.contains(&name) || !self.fns.contains_key(full) {
            if let Some(e) = self.builtin_typed(cx, name, all, span)? {
                return Ok(e);
            }
        } else {
            // this file's `f` whose first parameter does not fit: its own error says why
            return self.call_fn(cx, full, all, span);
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
        let mut candidates = visible(self.fns.keys().copied(), module_of(full));
        candidates.extend(crate::check_builtins::BUILTIN_NAMES.iter().copied());
        if self.t.result_parts(rty).is_some() {
            d = d.help("a result has no methods: `r?` passes its error up, `r??d` falls back to `d`, and a `match` with `Ok(v)` and `Err(e)` arms handles both");
        } else if let Some(help) = crate::check_builtins::python_alias(name, self.v1) {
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
        // a lambda may capture a function value whose types its body decided (see `need_known`)
        for c in 0..self.t.closures.len() {
            for i in 0..self.t.closures[c].captures.len() {
                let ty = self.t.closures[c].captures[i].1;
                self.t.default_numeric(ty);
                let ty = self.t.resolve(ty);
                self.t.default_all(ty);
                self.t.closures[c].captures[i].1 = self.t.resolve(ty);
            }
        }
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
        let mut zonker = Zonk {
            t: &mut self.t,
            errs: Vec::new(),
            no_value: Vec::new(),
        };
        for slot in self.slots.iter_mut() {
            let mut f = slot
                .tfn
                .take()
                .expect("all instances are complete after solve");
            zonker.tfn(&mut f);
            fns.push(f);
        }
        let first = |ds: Vec<Diag>| ds.into_iter().min_by_key(|d| d.span.lo);
        if let Some(e) = first(zonker.no_value).or_else(|| first(zonker.errs)) {
            return Err(e);
        }
        let mut zonker = Zonk {
            t: &mut self.t,
            errs: Vec::new(),
            no_value: Vec::new(),
        };
        let globals: Vec<(String, Ty)> = self
            .globals
            .iter()
            .map(|(n, t)| (n.clone(), zonker.ty(*t)))
            .collect();
        if self.v1 {
            check_global_refs(&fns, &globals)?;
            crate::task_check::check(&self.t, &fns)?;
        }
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
            // Both variants are stored inline, unlike heap-backed enum payloads.
            TyKind::Result(ok, err) => {
                self.contains_by_value(*ok, target, seen, false)
                    || self.contains_by_value(*err, target, seen, false)
            }
            _ => false,
        }
    }
}

/// "1 argument", "2 arguments".
fn args_count(n: usize) -> String {
    if n == 1 {
        "1 argument".into()
    } else {
        format!("{n} arguments")
    }
}

/// v1: a float literal beyond the largest value of its type, which would be infinity.
fn float_too_big(span: Span, ty: &str) -> Diag {
    let max = if ty == "f32" {
        "3.4028235e38"
    } else {
        "1.7976931348623157e308"
    };
    Diag::new(
        span,
        format!("this literal is too large for {ty} (the largest is {max})"),
    )
    .help("for infinity write `float(\"inf\")`; a literal takes the type of the value it meets")
}

/// Whether the integer literal `n` fits the number type `ty` it got.
pub(crate) fn lit_fits(t: &TypeTable, n: i128, ty: Ty, span: Span) -> Result<()> {
    let Some(info) = t.num_info(ty).filter(|i| !i.float) else {
        return Ok(());
    };
    let (lo, hi) = info.range();
    if (lo..=hi).contains(&n) {
        return Ok(());
    }
    let name = t.display(ty);
    let d = Diag::new(span, format!("{n} does not fit in {name} ({lo} to {hi})"));
    Err(if n < 0 && !info.signed {
        d.help(format!(
            "{name} has no negative values; to wrap around, write `0-%{}`",
            -n
        ))
    } else if ty == Ty::INT {
        d.help("int is 64-bit; v1's u64 holds values up to 18446744073709551615")
    } else {
        d.help(format!(
            "a literal takes the type of the value it meets; make that value wider, e.g. `int(x)`, or declare a wider type than {name}"
        ))
    })
}

/// v1: `&g` hands a top-level variable to a function to change. Functions can also read top-level
/// variables, so the function must not read `g` itself, directly or through anything it calls:
/// it would see `g` half-changed.
fn check_global_refs(fns: &[TFn], globals: &[(String, Ty)]) -> Result<()> {
    let n = fns.len();
    let mut direct: Vec<HashSet<GlobalId>> = vec![HashSet::new(); n];
    // what each function can run, and whether only through a function value
    let mut calls: Vec<Vec<(FnId, bool)>> = vec![Vec::new(); n];
    let mut refs: Vec<(FnId, GlobalId, Span)> = Vec::new();
    let mut boxed: Vec<FnId> = Vec::new();
    let mut dynamic = vec![false; n];
    for (i, f) in fns.iter().enumerate() {
        visit_block(&f.body, &mut |node| {
            let Node::Expr(e) = node else { return };
            match &e.kind {
                TExprKind::Global(g) => {
                    direct[i].insert(*g);
                }
                TExprKind::Call(fid, args) => {
                    calls[i].push((*fid, false));
                    for a in args {
                        if let TExprKind::Ref(p) = &a.kind {
                            if let Root::Global(g) = p.root() {
                                refs.push((*fid, g, a.span));
                            }
                        }
                    }
                }
                TExprKind::CallClosure(fid, ..) => calls[i].push((*fid, false)),
                // a function value can run any function made into one
                TExprKind::MakeFn(fid, _) => boxed.push(*fid),
                TExprKind::CallFn(..) => dynamic[i] = true,
                TExprKind::Builtin(b, _) => calls[i].extend(b.lambda().map(|f| (f, false))),
                _ => {}
            }
        });
    }
    for (i, d) in dynamic.into_iter().enumerate() {
        if d {
            calls[i].extend(boxed.iter().map(|&f| (f, true)));
        }
    }
    for (callee, g, span) in refs {
        // how each function was reached: from which one, and whether through a function value
        let mut from: Vec<Option<(FnId, bool)>> = vec![None; n];
        let mut seen = vec![false; n];
        let mut stack = vec![callee];
        while let Some(f) = stack.pop() {
            if std::mem::replace(&mut seen[f as usize], true) {
                continue;
            }
            if direct[f as usize].contains(&g) {
                let gn = &globals[g as usize].0;
                let cn = source_name(&fns[callee as usize].name);
                let mut through_value = false;
                let mut at = f;
                while let Some((prev, dynamic)) = from[at as usize] {
                    through_value |= dynamic;
                    at = prev;
                }
                let msg = if f == callee {
                    format!("`{cn}` reads the top-level variable `{gn}` itself, so `&{gn}` would let it see `{gn}` half-changed")
                } else {
                    let rn = source_name(&fns[f as usize].name);
                    let how = if through_value {
                        " through a function value"
                    } else {
                        ""
                    };
                    format!("`{cn}` can run `{rn}`{how}, and `{rn}` reads the top-level variable `{gn}`, so `&{gn}` would let it see `{gn}` half-changed")
                };
                return Err(Diag::new(span, msg).help(format!(
                    "pass `{gn}` as an argument to the functions that read it, or return the new value: `{gn}=f({gn})`"
                )));
            }
            for &(next, dynamic) in &calls[f as usize] {
                if !seen[next as usize] && from[next as usize].is_none() && next != callee {
                    from[next as usize] = Some((f, dynamic));
                }
                stack.push(next);
            }
        }
    }
    Ok(())
}

/// The name a function instance has in the source (`f_name_3` → `name`).
fn source_name(mangled: &str) -> &str {
    mangled
        .strip_prefix("f_")
        .and_then(|s| s.rsplit_once('_'))
        .map_or(mangled, |(n, _)| n)
}

// ==================================================================== zonking

/// Replaces every type in a function with its fully resolved form.
struct Zonk<'a> {
    t: &'a mut TypeTable,
    /// Literals that do not fit the type they got, and values that would hold `()`.
    errs: Vec<Diag>,
    /// Arguments that produce no value: reported first, as the cause of a value holding `()`.
    no_value: Vec<Diag>,
}

impl Zonk<'_> {
    /// What kind of value `t` is when it holds `()` directly (a list of `()`, a tuple with a `()`
    /// item, a record with a `()` field): such values cannot be built. A result `()!E` is fine.
    fn holds_unit(&mut self, t: Ty) -> Option<&'static str> {
        let (what, parts): (&'static str, Vec<Ty>) = match self.t.kind(self.t.shallow(t)) {
            TyKind::List(e) => ("a list", vec![*e]),
            TyKind::Set(e) => ("a set", vec![*e]),
            TyKind::Map(k, v) => ("a map", vec![*k, *v]),
            TyKind::Tuple(items) => ("a tuple", items.clone()),
            TyKind::Record(r) => (
                "a record",
                self.t.records[*r as usize]
                    .fields
                    .iter()
                    .map(|f| f.1)
                    .collect(),
            ),
            TyKind::Enum(en) => (
                "an enum",
                self.t.enums[*en as usize]
                    .variants
                    .iter()
                    .flat_map(|v| v.fields.iter().map(|f| f.1))
                    .collect(),
            ),
            _ => return None,
        };
        parts
            .into_iter()
            .any(|p| self.t.resolve(p) == Ty::UNIT)
            .then_some(what)
    }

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
        if let Some(what) = self.holds_unit(e.ty) {
            self.errs.push(
                Diag::new(e.span, format!("{what} cannot hold `()`, which is no value"))
                    .help("a call such as `print(..)` or `xs.push(..)` produces no value; store or pass a value instead"),
            );
        }
        if let TExprKind::Call(_, args)
        | TExprKind::CallClosure(_, _, args)
        | TExprKind::CallFn(_, args) = &e.kind
        {
            for a in args.iter().filter(|a| self.t.resolve(a.ty) == Ty::UNIT) {
                self.no_value.push(
                    Diag::new(a.span, "this argument produces no value").help(
                        "pass a value; calls such as `print(..)` or `xs.push(..)` produce none",
                    ),
                );
            }
        }
        match &mut e.kind {
            TExprKind::Int(n) => {
                if let Err(d) = lit_fits(self.t, *n, e.ty, e.span) {
                    self.errs.push(d);
                }
            }
            TExprKind::Float(f) => {
                // only v1 has f32; `float` literals were checked when read
                let f32 = self
                    .t
                    .num_info(e.ty)
                    .is_some_and(|i| i.float && i.bits == 32);
                if f32 && (*f as f32).is_infinite() {
                    self.errs.push(float_too_big(e.span, "f32"));
                }
            }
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
            | TExprKind::Convert(b, None)
            | TExprKind::Truthy(b) => self.expr(b),
            TExprKind::Convert(a, Some(b)) => {
                self.expr(a);
                self.expr(b);
            }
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
            TExprKind::CallClosure(_, c, args) | TExprKind::CallFn(c, args) => {
                self.expr(c);
                args.iter_mut().for_each(|i| self.expr(i));
            }
            TExprKind::MakeFn(_, x) => self.expr(x),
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
            TExprKind::MakeOk(x)
            | TExprKind::MakeErr(x)
            | TExprKind::Recover(x)
            | TExprKind::Try(x) => self.expr(x),
            TExprKind::OrElse(x, b) => {
                self.expr(x);
                self.block(b);
            }
            TExprKind::Ref(p) => self.place(p),
            _ => {}
        }
    }
}

// ==================================================================== AST utilities

/// The last part of a module's name for something: `area` for `lib.geo.area` (v1 modules).
pub(crate) fn short_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// The module part of a name: `lib.geo` for `lib.geo.area`, empty for the main file's names.
pub(crate) fn module_of(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(m, _)| m)
}

/// Candidates for "did you mean": the names visible from the module `site`, shortened.
fn visible<'a>(names: impl Iterator<Item = &'a str>, site: &str) -> Vec<&'a str> {
    names
        .filter(|n| module_of(n) == site)
        .map(short_name)
        .collect()
}

fn mangle(name: &str, id: FnId) -> String {
    // a module's names have dots (`geo.area`); the id keeps the C name unique
    format!("f_{}_{id}", name.replace('.', "_"))
}

/// Whether a match pattern is `Ok(..)` or `Err(..)` (or an `|` of them).
fn matches_result(p: &ast::Pattern) -> bool {
    match p {
        ast::Pattern::Variant(n, _, _) => n == "Ok" || n == "Err",
        ast::Pattern::Or(ps, _) => ps.iter().any(matches_result),
        _ => false,
    }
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
        // by short name: a pattern names a variant of the matched value's enum, from any module
        Pattern::Variant(name, subs, _) if subs.iter().all(irrefutable) => {
            out.insert(short_name(name).to_string());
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
        StmtKind::Destructure { targets, value } => {
            targets.iter().for_each(|t| visit_expr(t, f));
            visit_expr(value, f);
        }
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
        ExprKind::OrElse(_, b) => b.stmts.iter().for_each(|s| visit_stmt(s, f)),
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
        ExprKind::Try(x) | ExprKind::Ref(x) | ExprKind::OrElse(x, _) => f(x),
        _ => {}
    }
}

/// Visit the expressions of a block, entering `if`/`match`/`??` blocks but not lambdas.
fn visit_block_nolambda<'e>(
    b: &'e ast::Block,
    f: &mut dyn FnMut(&'e Expr),
    s: &mut dyn FnMut(&'e ast::Stmt),
) {
    for st in &b.stmts {
        s(st);
        let mut ex = |e: &'e Expr| visit_expr_nolambda(e, f, s);
        match &st.kind {
            StmtKind::Expr(e) | StmtKind::Return(Some(e)) => ex(e),
            StmtKind::Assign { target, value, .. } => {
                ex(target);
                ex(value);
            }
            StmtKind::Destructure { targets, value } => {
                targets.iter().for_each(&mut ex);
                ex(value);
            }
            StmtKind::While { cond, body } => {
                ex(cond);
                visit_block_nolambda(body, f, s);
            }
            StmtKind::For { iter, body, .. } => {
                ex(iter);
                visit_block_nolambda(body, f, s);
            }
            _ => {}
        }
    }
}

fn visit_expr_nolambda<'e>(
    e: &'e Expr,
    f: &mut dyn FnMut(&'e Expr),
    s: &mut dyn FnMut(&'e ast::Stmt),
) {
    f(e);
    if matches!(e.kind, ExprKind::Lambda { .. }) {
        return;
    }
    for_each_child(e, &mut |c| visit_expr_nolambda(c, f, s));
    match &e.kind {
        ExprKind::If { arms, els } => {
            for (_, b) in arms {
                visit_block_nolambda(b, f, s);
            }
            if let Some(b) = els {
                visit_block_nolambda(b, f, s);
            }
        }
        ExprKind::Match { arms, .. } => arms
            .iter()
            .for_each(|a| visit_block_nolambda(&a.body, f, s)),
        ExprKind::OrElse(_, b) => visit_block_nolambda(b, f, s),
        _ => {}
    }
}

fn is_err_call(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Call { name, args, .. } if short_name(name) == "Err" && args.len() == 1)
}

/// A function body that uses `?` or returns `Err(...)` (outside nested lambdas) returns a result.
pub(crate) fn block_fallible(b: &ast::Block) -> bool {
    let mut found = false;
    let mut tries = false;
    visit_block_nolambda(
        b,
        &mut |e| tries |= matches!(e.kind, ExprKind::Try(_)),
        &mut |st| found |= matches!(&st.kind, StmtKind::Return(Some(e)) if tail_err(e)),
    );
    found
        || tries
        || b.stmts
            .last()
            .is_some_and(|st| matches!(&st.kind, StmtKind::Expr(e) if tail_err(e)))
}

/// A lambda body (an expression) that uses `?` or is `Err(...)` returns a result.
pub(crate) fn expr_fallible(e: &Expr) -> bool {
    let mut tries = false;
    visit_expr_nolambda(
        e,
        &mut |x| tries |= matches!(x.kind, ExprKind::Try(_)),
        &mut |_| {},
    );
    tries || tail_err(e)
}

/// Whether a value expression can produce `Err(...)` directly: `Err(x)`, or a conditional,
/// `if` or `match` with such a branch.
fn tail_err(e: &Expr) -> bool {
    let last = |b: &ast::Block| {
        b.stmts
            .last()
            .is_some_and(|st| matches!(&st.kind, StmtKind::Expr(x) if tail_err(x)))
    };
    match &e.kind {
        _ if is_err_call(e) => true,
        ExprKind::Cond(_, a, b) => tail_err(a) || tail_err(b),
        ExprKind::If { arms, els } => {
            arms.iter().any(|(_, b)| last(b)) || els.as_ref().is_some_and(last)
        }
        ExprKind::Match { arms, .. } => arms.iter().any(|a| last(&a.body)),
        _ => false,
    }
}

/// Names a lambda body reads that it does not bind itself, in first-use order.
fn free_names(e: &Expr, bound: &mut HashSet<String>, out: &mut Vec<String>) {
    match &e.kind {
        ExprKind::Name(n) | ExprKind::Call { name: n, .. }
            if !bound.contains(n) && !out.contains(n) =>
        {
            out.push(n.clone());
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
                    visit_pattern_names(&a.pat, &mut |name, _| {
                        bound.insert(name.to_owned());
                    });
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
                ExprKind::OrElse(_, b) => vec![&**b],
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
            StmtKind::Destructure { targets, value } => {
                targets.iter().for_each(|t| expr(t, bound, out));
                expr(value, bound, out);
            }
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

// This is only needed to explain a failed lookup. Keep pattern locals out of the table of
// global slots: adding them there would change which valid programs the compiler accepts.
fn top_pattern_binding(block: &ast::Block, name: &str) -> Option<Span> {
    let mut span = None;
    visit_block_nolambda(
        block,
        &mut |e| {
            if let ExprKind::Match { arms, .. } = &e.kind {
                for arm in arms {
                    visit_pattern_names(&arm.pat, &mut |n, s| {
                        if n == name && span.is_none() {
                            span = Some(s);
                        }
                    });
                }
            }
        },
        &mut |_| {},
    );
    span
}

fn visit_pattern_names(p: &Pattern, f: &mut impl FnMut(&str, Span)) {
    match p {
        Pattern::Bind(n, span) => f(n, *span),
        Pattern::Variant(_, subs, _)
        | Pattern::Tuple(subs, _)
        | Pattern::List(subs, _)
        | Pattern::Or(subs, _) => subs.iter().for_each(|s| visit_pattern_names(s, f)),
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
            for t in targets {
                if let ExprKind::Name(n) = &t.kind {
                    out.insert(n.clone());
                }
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
