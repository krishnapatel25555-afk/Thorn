//! Modules (v1).
//!
//! `use geo` loads `geo.th` from the main file's folder, and `use lib.geo` loads `lib/geo.th`.
//! A module defines functions, types and top-level values, and runs nothing else. Its names
//! become `lib.geo.name`; this pass writes the full names into every definition and reference
//! and merges the files into one program, so the checker and the backend see a single file.
//!
//! A file names another module's things as `geo.name`, where `geo` is the last part of the path
//! or the name after `as`. Names starting with `_` are private to their module. The main file's
//! own names are left as they are, so a program of one file means exactly what it did before.
//!
//! Inside a module every free name gets the module's prefix, its own or not: the checker
//! resolves `geo.x` to the module's own `x` or else to the builtin `x`, and never to a name of
//! the main file. A method call `x.f()` also finds `f` in the module that defines the type of
//! `x`; the checker does that part, because it needs the type, and the prefix of the method's
//! name tells it which module the call is in.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::diag::{Diag, DiagnosticCode, Result, Source, Span};
use crate::parser;

/// Type names every file can use.
const BUILTIN_TYPES: [&str; 14] = [
    "int", "float", "bool", "str", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "f32",
    "f64",
];

/// The names a file defines at its top level.
#[derive(Default)]
struct Defs {
    fns: HashSet<String>,
    types: HashSet<String>,
    variants: HashSet<String>,
    /// Top-level variables.
    values: HashSet<String>,
}

impl Defs {
    fn of(prog: &Program) -> Defs {
        let mut d = Defs::default();
        d.fns.extend(prog.fns.iter().map(|f| f.name.clone()));
        for t in &prog.types {
            d.types.insert(t.name.clone());
            if let TypeDefKind::Enum(vs) = &t.kind {
                d.variants.extend(vs.iter().map(|v| v.name.clone()));
            }
        }
        for s in &prog.main.stmts {
            if let Some((n, _)) = assigned_name(s) {
                d.values.insert(n.to_string());
            }
        }
        d
    }

    fn has(&self, n: &str) -> bool {
        self.fns.contains(n)
            || self.types.contains(n)
            || self.variants.contains(n)
            || self.values.contains(n)
    }

    /// What kind of name `n` is, for messages.
    fn what(&self, n: &str) -> &'static str {
        if self.fns.contains(n) {
            "function"
        } else if self.types.contains(n) {
            "type"
        } else if self.variants.contains(n) {
            "variant"
        } else {
            "top-level variable"
        }
    }

    /// The public names, sorted, for the help of an unknown-name error.
    fn public(&self) -> Vec<&str> {
        let mut v: Vec<&str> = (self.fns.iter())
            .chain(&self.types)
            .chain(&self.variants)
            .chain(&self.values)
            .map(String::as_str)
            .filter(|n| !n.starts_with('_'))
            .collect();
        v.sort_unstable();
        v
    }
}

/// `name=...` or `name:T=...`: the name a top-level statement assigns.
fn assigned_name(s: &Stmt) -> Option<(&str, Span)> {
    let StmtKind::Assign {
        target, op: None, ..
    } = &s.kind
    else {
        return None;
    };
    match &target.kind {
        ExprKind::Name(n) => Some((n, target.span)),
        ExprKind::Annotate(x, _) => match &x.kind {
            ExprKind::Name(n) => Some((n, x.span)),
            _ => None,
        },
        _ => None,
    }
}

struct File {
    start: u32,
    /// `lib.geo`; empty for the main file.
    path: String,
    prog: Program,
}

struct Loader<'s> {
    src: &'s mut Source,
    next_id: NodeId,
    v1: bool,
    /// Loaded modules, each after the modules it uses.
    files: Vec<File>,
    loaded: HashSet<String>,
    /// The modules being loaded, outermost first: a path already here is a cycle.
    stack: Vec<String>,
}

/// Parse the main file of `src` and every module it uses, and merge them into one program.
/// Syntax errors are `Parse` diagnostics; a missing module or a wrong name is a `Type` one.
pub fn load(src: &mut Source, v1: bool) -> std::result::Result<Program, (DiagnosticCode, Diag)> {
    let mut next_id = 0;
    let text = src.main().text.clone();
    let main =
        parser::parse_file(&text, 0, &mut next_id, v1).map_err(|d| (DiagnosticCode::Parse, d))?;
    if main.uses.is_empty() {
        return Ok(main);
    }
    let mut l = Loader {
        src,
        next_id,
        v1,
        files: Vec::new(),
        loaded: HashSet::new(),
        stack: vec![String::new()],
    };
    for u in &main.uses {
        l.load_module(&u.path, u.span)?;
    }
    l.files.push(File {
        start: 0,
        path: String::new(),
        prog: main,
    });
    let mut prog = merge(l.files).map_err(|d| (DiagnosticCode::Type, d))?;
    // the main file starts at offset 0, and each module one byte after the file before it
    if let Some(project) = &src.project {
        prog.bindings = project.bindings.clone();
    }
    prog.main_end = text.len() as u32 + 1;
    Ok(prog)
}

impl Loader<'_> {
    fn load_module(
        &mut self,
        path: &str,
        at: Span,
    ) -> std::result::Result<(), (DiagnosticCode, Diag)> {
        let ty = |d: Diag| (DiagnosticCode::Type, d);
        if let Some(project) = &self.src.project {
            let from = self.stack.last().unwrap();
            let owner = from
                .strip_prefix("pkg.")
                .and_then(|p| p.split('.').next())
                .unwrap_or("");
            if !owner.is_empty() && path == "native" {
                return Err(ty(Diag::new(at, "only the application can import native")));
            }
            if let Some(tail) = path.strip_prefix("pkg.") {
                let name = tail.split('.').next().unwrap();
                let own = !owner.is_empty() && name == owner;
                if !own
                    && (tail.contains('.')
                        || !project
                            .package_deps
                            .get(owner)
                            .is_some_and(|deps| deps.contains(name)))
                {
                    return Err(ty(Diag::new(
                        at,
                        format!("use only declared package roots; cannot import {path}"),
                    )));
                }
            }
            if path == "std._host" && !self.stack.last().unwrap().starts_with("std.") {
                return Err(ty(Diag::new(
                    at,
                    "std._host is private; import a standard library module",
                )));
            }
            self.src
                .imports
                .push((self.stack.last().unwrap().clone(), path.to_owned()));
        }
        if self.loaded.contains(path) {
            return Ok(());
        }
        if let Some(i) = self.stack.iter().position(|p| p == path) {
            let names: Vec<&str> = self.stack[i..]
                .iter()
                .map(|p| if p.is_empty() { "the main file" } else { p })
                .chain([path])
                .collect();
            return Err(ty(Diag::new(
                at,
                format!("modules use each other: {}", names.join(" uses ")),
            )
            .help("move what they share into a module that both use")));
        }
        let (shown, disk_path, text) = if let Some(project) = &self.src.project {
            let input = project.modules.get(path).ok_or_else(|| {
                ty(Diag::new(at, format!("cannot find project module {path}"))
                    .help("project imports start in src/; check the module name and dependencies"))
            })?;
            if input.path == self.src.main().disk_path {
                return Err(ty(Diag::new(
                    at,
                    "a project cannot import its own entry file",
                )));
            }
            (
                input.path.display().to_string().replace('\\', "/"),
                input.path.clone(),
                input.text.clone(),
            )
        } else {
            let rel = format!("{}.th", path.replace('.', "/"));
            let shown = {
                let main = std::path::Path::new(&self.src.main().path);
                let p = main
                    .parent()
                    .map(|d| d.join(&rel))
                    .unwrap_or(rel.clone().into());
                p.display().to_string().replace('\\', "/")
            };
            let disk_path = self.src.dir.join(&rel);
            let text = std::fs::read_to_string(&disk_path).map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    ty(Diag::new(
                        at,
                        format!("cannot find module `{path}`: there is no file {shown}"),
                    )
                    .help("`use a.b` loads the file a/b.th in the main file's folder"))
                } else {
                    ty(Diag::new(
                        at,
                        format!("cannot read module `{path}` from {shown}: {error}"),
                    ))
                }
            })?;
            let text = text.replace("\r\n", "\n");
            (shown, disk_path, text)
        };
        let base = self.src.add_at(shown, disk_path, text.clone());
        let mut prog = parser::parse_file(&text, base, &mut self.next_id, self.v1)
            .map_err(|d| (DiagnosticCode::Parse, d))?;
        // Resolve a package's ordinary imports within its own src directory.
        // Keep the alias written in the source, and do this before recursion
        // so that both the cycle detector and the rewriter see canonical IDs.
        if self.src.project.is_some() {
            if let Some(owner) = path
                .strip_prefix("pkg.")
                .and_then(|rest| rest.split('.').next())
            {
                for u in &mut prog.uses {
                    if !u.path.starts_with("std.")
                        && !u.path.starts_with("pkg.")
                        && u.path != "native"
                    {
                        u.path = if u.path == "lib" {
                            format!("pkg.{owner}")
                        } else {
                            format!("pkg.{owner}.{}", u.path)
                        };
                    }
                }
            }
        }
        self.stack.push(path.to_string());
        for u in &prog.uses {
            self.load_module(&u.path, u.span)?;
        }
        self.stack.pop();
        self.loaded.insert(path.to_string());
        self.files.push(File {
            start: base,
            path: path.to_string(),
            prog,
        });
        Ok(())
    }
}

fn merge(mut files: Vec<File>) -> Result<Program> {
    let defs: HashMap<String, Defs> = files
        .iter()
        .map(|f| (f.path.clone(), Defs::of(&f.prog)))
        .collect();
    let mut out = Program::default();
    for f in &mut files {
        let module = !f.path.is_empty();
        if module {
            check_module_body(&f.prog.main)?;
        }
        let mut aliases: HashMap<String, String> = HashMap::new();
        let own = &defs[&f.path];
        for u in &f.prog.uses {
            if aliases.insert(u.alias.clone(), u.path.clone()).is_some() {
                return Err(Diag::new(
                    u.span,
                    format!("this file already uses a module called `{}`", u.alias),
                )
                .help(format!("give one another name: `use {} as other`", u.path)));
            }
            if own.has(&u.alias) {
                return Err(Diag::new(
                    u.span,
                    format!(
                        "`{}` names both a module used here and a {} defined here",
                        u.alias,
                        own.what(&u.alias)
                    ),
                )
                .help(format!("rename one, or write `use {} as other`", u.path)));
            }
        }
        let mut rw = Rewriter {
            prefix: if module {
                format!("{}.", f.path)
            } else {
                String::new()
            },
            module,
            own,
            all: &defs,
            aliases: &aliases,
            locals: HashSet::new(),
        };
        rw.program(&mut f.prog)?;
    }
    for f in files {
        if f.path.is_empty() {
            // kept so that errors in the main file can name a module the way the file does
            out.uses = f.prog.uses;
        } else {
            out.module_uses.push((f.start, f.prog.uses));
        }
        out.types.extend(f.prog.types);
        out.fns.extend(f.prog.fns);
        // a module's top-level values are set before the main file runs, each module after the
        // modules it uses
        out.main.stmts.extend(f.prog.main.stmts);
    }
    out.module_uses.sort_by_key(|(start, _)| *start);
    Ok(out)
}

/// A module only defines things: its top-level statements may only set top-level values.
fn check_module_body(main: &Block) -> Result<()> {
    for s in &main.stmts {
        if assigned_name(s).is_none() {
            return Err(Diag::new(
                s.span,
                "a module only defines functions, types and top-level values",
            )
            .help("move this statement into a function, or into the main file"));
        }
    }
    Ok(())
}

struct Rewriter<'a> {
    /// `lib.geo.` for a module, empty for the main file.
    prefix: String,
    /// Whether this file is a module, whose own names get the prefix.
    module: bool,
    own: &'a Defs,
    all: &'a HashMap<String, Defs>,
    /// The modules this file uses, by the name it uses for them.
    aliases: &'a HashMap<String, String>,
    /// Every name bound inside the function being rewritten.
    locals: HashSet<String>,
}

impl Rewriter<'_> {
    fn program(&mut self, prog: &mut Program) -> Result<()> {
        for t in &mut prog.types {
            if self.module {
                t.name = format!("{}{}", self.prefix, t.name);
            }
            match &mut t.kind {
                TypeDefKind::Record(fields) => self.fields(fields)?,
                TypeDefKind::Enum(variants) => {
                    for v in variants {
                        if self.module {
                            v.name = format!("{}{}", self.prefix, v.name);
                        }
                        self.fields(&mut v.fields)?;
                    }
                }
            }
        }
        for f in &mut prog.fns {
            let params: Vec<(String, Span)> =
                f.params.iter().map(|p| (p.name.clone(), p.span)).collect();
            let mut bound = Vec::new();
            block_bindings(&f.body, &mut bound);
            self.enter(&params, &bound, false)?;
            for p in &mut f.params {
                if let Some(t) = &mut p.ty {
                    self.ty(t)?;
                }
            }
            if let Some(t) = &mut f.ret {
                self.ty(t)?;
            }
            self.block(&mut f.body)?;
            if self.module {
                f.name = format!("{}{}", self.prefix, f.name);
            }
        }
        // the top level: in a module, assignments to its own values
        let mut bound = Vec::new();
        block_bindings(&prog.main, &mut bound);
        self.enter(&[], &bound, true)?;
        for s in &mut prog.main.stmts {
            if self.module {
                if let StmtKind::Assign { target, .. } = &mut s.kind {
                    let t = match &mut target.kind {
                        ExprKind::Annotate(x, _) => x,
                        _ => target,
                    };
                    if let ExprKind::Name(n) = &mut t.kind {
                        *n = format!("{}{n}", self.prefix);
                    }
                }
            }
            self.stmt(s)?;
        }
        Ok(())
    }

    fn fields(&mut self, fields: &mut [FieldDef]) -> Result<()> {
        for f in fields {
            if let Some(t) = &mut f.ty {
                self.ty(t)?;
            }
        }
        Ok(())
    }

    /// Start a function (or the top level) with these parameters and other bound names.
    fn enter(
        &mut self,
        params: &[(String, Span)],
        bound: &[(String, Span)],
        top: bool,
    ) -> Result<()> {
        self.locals.clear();
        for (i, (n, span)) in params.iter().chain(bound).enumerate() {
            let param = i < params.len();
            if self.aliases.contains_key(n) {
                return Err(
                    Diag::new(*span, format!("`{n}` is a module used by this file"))
                        .help("give the variable another name"),
                );
            }
            if top && self.module && self.own.values.contains(n) {
                // the module's own top-level values, not locals
                continue;
            }
            if self.module && self.own.has(n) {
                return Err(if self.own.values.contains(n) && !param {
                    Diag::new(
                        *span,
                        format!("cannot assign the top-level variable `{n}` inside a function"),
                    )
                    .help("pass it in and return the new value instead")
                } else {
                    Diag::new(
                        *span,
                        format!(
                            "`{n}` is a {} of this module, so a variable cannot have that name",
                            self.own.what(n)
                        ),
                    )
                    .help("give the variable another name")
                });
            }
            self.locals.insert(n.clone());
        }
        Ok(())
    }

    /// The full name of `name` in the module `alias` refers to.
    fn qualified(&self, alias: &str, name: &str, span: Span) -> Result<String> {
        let path = &self.aliases[alias];
        let defs = &self.all[path];
        if !defs.has(name) {
            let names = defs.public();
            let shown = if names.len() > 12 {
                format!("{}, ...", names[..12].join(", "))
            } else {
                names.join(", ")
            };
            return Err(
                Diag::new(span, format!("module `{alias}` has no `{name}`")).help(
                    if names.is_empty() {
                        format!("`{path}` has no public names")
                    } else {
                        format!("its public names are {shown}")
                    },
                ),
            );
        }
        if name.starts_with('_') {
            return Err(
                Diag::new(span, format!("`{name}` is private to module `{alias}`"))
                    .help("names starting with `_` can only be used inside their own module"),
            );
        }
        Ok(format!("{path}.{name}"))
    }

    /// A free name: in a module, its own name or a builtin's, never the main file's.
    fn own_name(&self, n: &mut String) {
        if self.module && !self.locals.contains(n.as_str()) {
            *n = format!("{}{n}", self.prefix);
        }
    }

    fn block(&mut self, b: &mut Block) -> Result<()> {
        for s in &mut b.stmts {
            self.stmt(s)?;
        }
        Ok(())
    }

    fn stmt(&mut self, s: &mut Stmt) -> Result<()> {
        match &mut s.kind {
            StmtKind::Expr(e) => self.expr(e),
            StmtKind::Assign { target, value, .. } => {
                self.expr(value)?;
                if let ExprKind::Method { recv, name, .. } = &target.kind {
                    if let ExprKind::Name(a) = &recv.kind {
                        if self.is_alias(a) {
                            return Err(Diag::new(
                                target.span,
                                format!("`{name}` is a value of module `{}`, and a module's values are constants", self.aliases[a.as_str()]),
                            )
                            .help(format!("copy it into a variable of this file and change the copy: `x={a}.{name}`")));
                        }
                    }
                }
                match &mut target.kind {
                    // a plain name is bound here (or is a module's own top-level value)
                    ExprKind::Name(_) => Ok(()),
                    ExprKind::Annotate(x, t) => {
                        self.ty(t)?;
                        match &mut x.kind {
                            ExprKind::Name(_) => Ok(()),
                            _ => self.expr(x),
                        }
                    }
                    _ => self.expr(target),
                }
            }
            StmtKind::Destructure { targets, value } => {
                for t in targets.iter_mut() {
                    if !matches!(t.kind, ExprKind::Name(_)) {
                        self.expr(t)?;
                    }
                }
                self.expr(value)
            }
            StmtKind::While { cond, body } => {
                self.expr(cond)?;
                self.block(body)
            }
            StmtKind::For { iter, body, .. } => {
                self.expr(iter)?;
                self.block(body)
            }
            StmtKind::Return(Some(e)) => self.expr(e),
            StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue => Ok(()),
        }
    }

    fn is_alias(&self, n: &str) -> bool {
        !self.locals.contains(n) && self.aliases.contains_key(n)
    }

    fn expr(&mut self, e: &mut Expr) -> Result<()> {
        // `geo.f(..)` and `geo.X`: a name of a module this file uses
        if let ExprKind::Method {
            recv,
            name,
            name_span,
            args,
        } = &mut e.kind
        {
            if let ExprKind::Name(a) = &recv.kind {
                if self.is_alias(a) {
                    let full = self.qualified(a, name, *name_span)?;
                    e.kind = match args.take() {
                        Some(mut args) => {
                            for x in &mut args {
                                self.expr(x)?;
                            }
                            ExprKind::Call {
                                name: full,
                                name_span: *name_span,
                                args,
                            }
                        }
                        None => ExprKind::Name(full),
                    };
                    return Ok(());
                }
            }
        }
        match &mut e.kind {
            ExprKind::Name(n) => {
                if self.is_alias(n) {
                    return Err(Diag::new(e.span, format!("`{n}` is a module, not a value"))
                        .help(format!("use one of its names, such as `{n}.f(...)`")));
                }
                self.own_name(n);
            }
            ExprKind::Call { name, args, .. } => {
                if self.is_alias(name) {
                    return Err(
                        Diag::new(e.span, format!("`{name}` is a module, not a function")).help(
                            format!("call one of its functions, such as `{name}.f(...)`"),
                        ),
                    );
                }
                self.own_name(name);
                for a in args {
                    self.expr(a)?;
                }
            }
            ExprKind::Method {
                recv, name, args, ..
            } => {
                self.expr(recv)?;
                for a in args.iter_mut().flatten() {
                    self.expr(a)?;
                }
                // in a module, `x.f()` names the module it is in: the checker looks for a field
                // `f`, then the module's own `f`, then `f` in the module of the type of `x`, then
                // the builtin `f`
                if self.module {
                    *name = format!("{}{name}", self.prefix);
                }
            }
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Bool(_)
            | ExprKind::Unit
            | ExprKind::Placeholder => {}
            ExprKind::Str(pieces) => {
                for p in pieces {
                    if let StrPiece::Expr(x, _) = p {
                        self.expr(x)?;
                    }
                }
            }
            ExprKind::List(xs) | ExprKind::Tuple(xs) => {
                for x in xs {
                    self.expr(x)?;
                }
            }
            ExprKind::Map(pairs) => {
                for (k, v) in pairs {
                    self.expr(k)?;
                    self.expr(v)?;
                }
            }
            ExprKind::Unary(_, x)
            | ExprKind::Try(x)
            | ExprKind::Ref(x)
            | ExprKind::Lambda { body: x, .. } => self.expr(x)?,
            ExprKind::Binary(_, x, y) | ExprKind::Index(x, y) => {
                self.expr(x)?;
                self.expr(y)?;
            }
            ExprKind::Cond(c, x, y) => {
                self.expr(c)?;
                self.expr(x)?;
                self.expr(y)?;
            }
            ExprKind::Annotate(x, t) => {
                self.expr(x)?;
                self.ty(t)?;
            }
            ExprKind::Apply { callee, args } => {
                self.expr(callee)?;
                for a in args {
                    self.expr(a)?;
                }
            }
            ExprKind::Slice(x, lo, hi) => {
                self.expr(x)?;
                for b in [lo, hi].into_iter().flatten() {
                    self.expr(b)?;
                }
            }
            ExprKind::If { arms, els } => {
                for (c, b) in arms {
                    self.expr(c)?;
                    self.block(b)?;
                }
                if let Some(b) = els {
                    self.block(b)?;
                }
            }
            ExprKind::Match { scrut, arms } => {
                self.expr(scrut)?;
                for arm in arms {
                    self.pat(&mut arm.pat)?;
                    self.block(&mut arm.body)?;
                }
            }
            ExprKind::OrElse(x, b) => {
                self.expr(x)?;
                self.block(b)?;
            }
        }
        Ok(())
    }

    fn pat(&mut self, p: &mut Pattern) -> Result<()> {
        match p {
            // a bare variant of another module's enum is found through the matched value's type
            Pattern::Variant(n, subs, span) => {
                if let Some((alias, v)) = n.split_once('.') {
                    if !self.is_alias(alias) {
                        return Err(Diag::new(
                            *span,
                            format!("`{alias}` in `{n}` is not a module this file uses"),
                        )
                        .help("add `use` for the module, or write the variant alone: `match` finds it through the value's type"));
                    }
                    *n = self.qualified(alias, v, *span)?;
                } else if self.module && self.own.variants.contains(n.as_str()) {
                    *n = format!("{}{n}", self.prefix);
                }
                for s in subs {
                    self.pat(s)?;
                }
            }
            Pattern::Tuple(ps, _) | Pattern::List(ps, _) | Pattern::Or(ps, _) => {
                for s in ps {
                    self.pat(s)?;
                }
            }
            Pattern::Wild(_)
            | Pattern::Bind(..)
            | Pattern::Int(..)
            | Pattern::Str(..)
            | Pattern::Bool(..) => {}
        }
        Ok(())
    }

    fn ty(&mut self, t: &mut TypeExpr) -> Result<()> {
        match t {
            TypeExpr::Named(n, span) => {
                if let Some((a, name)) = n.split_once('.') {
                    if !self.aliases.contains_key(a) {
                        return Err(Diag::new(*span, format!("unknown module `{a}`"))
                            .help(format!("load it first with `use {a}`")));
                    }
                    let full = self.qualified(a, name, *span)?;
                    let path = &self.aliases[a];
                    if !self.all[path].types.contains(name) {
                        return Err(Diag::new(
                            *span,
                            format!(
                                "`{a}.{name}` is a {}, not a type",
                                self.all[path].what(name)
                            ),
                        ));
                    }
                    *n = full;
                } else if self.module && self.own.types.contains(n.as_str()) {
                    *n = format!("{}{n}", self.prefix);
                } else if self.module && !BUILTIN_TYPES.contains(&n.as_str()) {
                    return Err(Diag::new(*span, format!("unknown type `{n}`")).help(
                        "a type from another module is written `geo.T` after `use geo`; a module cannot use the main file's types",
                    ));
                }
                Ok(())
            }
            TypeExpr::List(e) | TypeExpr::Set(e) => self.ty(e),
            TypeExpr::Map(k, v) | TypeExpr::Result(k, v) => {
                self.ty(k)?;
                self.ty(v)
            }
            TypeExpr::Tuple(items) => {
                for i in items {
                    self.ty(i)?;
                }
                Ok(())
            }
            TypeExpr::Fn(params, ret) => {
                for p in params {
                    self.ty(p)?;
                }
                self.ty(ret)
            }
        }
    }
}

/// Every name a block binds, with where: assignments, loop variables, lambda parameters and
/// pattern bindings, nested blocks and lambdas included.
fn block_bindings(b: &Block, out: &mut Vec<(String, Span)>) {
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Expr(e) => expr_bindings(e, out),
            StmtKind::Assign { target, value, .. } => {
                match &target.kind {
                    ExprKind::Name(n) => out.push((n.clone(), target.span)),
                    ExprKind::Annotate(x, _) => {
                        if let ExprKind::Name(n) = &x.kind {
                            out.push((n.clone(), x.span));
                        }
                    }
                    _ => expr_bindings(target, out),
                }
                expr_bindings(value, out);
            }
            StmtKind::Destructure { targets, value } => {
                for t in targets {
                    match &t.kind {
                        ExprKind::Name(n) => out.push((n.clone(), t.span)),
                        _ => expr_bindings(t, out),
                    }
                }
                expr_bindings(value, out);
            }
            StmtKind::While { cond, body } => {
                expr_bindings(cond, out);
                block_bindings(body, out);
            }
            StmtKind::For { vars, iter, body } => {
                out.extend(vars.iter().cloned());
                expr_bindings(iter, out);
                block_bindings(body, out);
            }
            StmtKind::Return(Some(e)) => expr_bindings(e, out),
            StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

fn expr_bindings(e: &Expr, out: &mut Vec<(String, Span)>) {
    match &e.kind {
        ExprKind::Lambda { params, body } => {
            out.extend(params.iter().flatten().cloned());
            expr_bindings(body, out);
        }
        ExprKind::Match { scrut, arms } => {
            expr_bindings(scrut, out);
            for arm in arms {
                pat_bindings(&arm.pat, out);
                block_bindings(&arm.body, out);
            }
        }
        ExprKind::If { arms, els } => {
            for (c, b) in arms {
                expr_bindings(c, out);
                block_bindings(b, out);
            }
            if let Some(b) = els {
                block_bindings(b, out);
            }
        }
        ExprKind::OrElse(x, b) => {
            expr_bindings(x, out);
            block_bindings(b, out);
        }
        ExprKind::Str(pieces) => {
            for p in pieces {
                if let StrPiece::Expr(x, _) = p {
                    expr_bindings(x, out);
                }
            }
        }
        ExprKind::List(xs) | ExprKind::Tuple(xs) => xs.iter().for_each(|x| expr_bindings(x, out)),
        ExprKind::Map(pairs) => pairs.iter().for_each(|(k, v)| {
            expr_bindings(k, out);
            expr_bindings(v, out);
        }),
        ExprKind::Call { args, .. } => args.iter().for_each(|x| expr_bindings(x, out)),
        ExprKind::Apply { callee, args } => {
            expr_bindings(callee, out);
            args.iter().for_each(|x| expr_bindings(x, out));
        }
        ExprKind::Method { recv, args, .. } => {
            expr_bindings(recv, out);
            args.iter().flatten().for_each(|x| expr_bindings(x, out));
        }
        ExprKind::Unary(_, x) | ExprKind::Try(x) | ExprKind::Ref(x) | ExprKind::Annotate(x, _) => {
            expr_bindings(x, out)
        }
        ExprKind::Binary(_, x, y) | ExprKind::Index(x, y) => {
            expr_bindings(x, out);
            expr_bindings(y, out);
        }
        ExprKind::Cond(c, x, y) => {
            expr_bindings(c, out);
            expr_bindings(x, out);
            expr_bindings(y, out);
        }
        ExprKind::Slice(x, lo, hi) => {
            expr_bindings(x, out);
            for b in [lo, hi].into_iter().flatten() {
                expr_bindings(b, out);
            }
        }
        ExprKind::Int(_)
        | ExprKind::Float(_)
        | ExprKind::Bool(_)
        | ExprKind::Name(_)
        | ExprKind::Unit
        | ExprKind::Placeholder => {}
    }
}

fn pat_bindings(p: &Pattern, out: &mut Vec<(String, Span)>) {
    match p {
        Pattern::Bind(n, span) => out.push((n.clone(), *span)),
        Pattern::Variant(_, subs, _)
        | Pattern::Tuple(subs, _)
        | Pattern::List(subs, _)
        | Pattern::Or(subs, _) => subs.iter().for_each(|s| pat_bindings(s, out)),
        Pattern::Wild(_) | Pattern::Int(..) | Pattern::Str(..) | Pattern::Bool(..) => {}
    }
}
