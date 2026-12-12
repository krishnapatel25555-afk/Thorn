//! C code generation from the typed IR.
//!
//! Ownership model in the generated C: every variable, field and container slot owns one reference
//! to its value. Expression results are either *borrowed* (a reference someone else owns) or
//! *owned* (+1, held in a temporary that is released at the end of the statement unless it is moved
//! into a slot). Temporaries are declared at the top of the function, zeroed after release, and
//! released on every exit path, so no path leaks or double-frees.

mod contraction;
mod filtered_mirror;
mod folds;
mod guarded;
mod narrow;
mod packed_heap;
mod score_fold;
mod split_prefix;
mod stencil;
mod tasks;
mod templates;

use crate::ast::{BinOp, UnOp};
use crate::check::block_diverges;
use crate::diag::Source;
use crate::tir::*;
use crate::types::{ClosureOrigin, Num, Ty, TyKind, TypeTable};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use templates::fill;

pub const TASK_MARKER: &str = "#define THORN_TASKS 1\n";
pub const RUNTIME: &str = include_str!("../../runtime/thorn_rt.h");

pub fn generate(p: TProgram, src: &Source) -> String {
    // Parameters a function changes are passed with a reference of their own (+1), which the
    // function releases; it can then change them in place when the caller held the only one.
    let consumed = p
        .fns
        .iter()
        .map(|f| {
            let assigned = assigned_locals(f);
            f.params
                .iter()
                .zip(&f.inout)
                .map(|(&l, &inout)| {
                    !inout && assigned.contains(&l) && p.types.is_managed(f.locals[l as usize].1)
                })
                .collect()
        })
        .collect();
    let consts = constant_globals(&p.fns, p.main, &p.globals, &p.types);
    let mut g = Gen {
        t: p.types,
        consumed,
        fns: &p.fns,
        globals: &p.globals,
        src,
        fwd: String::new(),
        structs: String::new(),
        bodies: String::new(),
        protos: String::new(),
        helpers: String::new(),
        code: String::new(),
        emitted: HashSet::new(),
        struct_done: HashSet::new(),
        sortperm_done: HashSet::new(),
        lazy_done: HashSet::new(),
        lits: Vec::new(),
        lit_ids: HashMap::new(),
        specs: String::new(),
        spec_count: 0,
        stencil_done: HashSet::new(),
        fnvals: String::new(),
        tasks: false,
        score_types: None,
        stream: streamed_stdin(&p.fns, p.main),
        stdin_once: stdin_once(&p.fns, p.main),
        consts,
    };
    g.run(p.main)
}

/// The loop that may read standard input in blocks instead of whole: the program's only use of
/// `stdin`, as `for x in stdin.lines` or `for x in stdin.split` (or either from a constant
/// slice such as `stdin.lines[1:]`), at the top level of the main
/// program and outside every loop. It runs at most once and nothing else sees the input, so the
/// pieces it walks are the same either way.
fn streamed_stdin(fns: &[TFn], main: FnId) -> Option<&TExpr> {
    fn find(b: &TBlock) -> Option<&TExpr> {
        b.stmts.iter().find_map(|s| match s {
            TStmt::For(
                TFor::List {
                    vars: ForVars::One(_),
                    list,
                },
                _,
            ) => stream_source(list).map(|_| list),
            TStmt::If(arms, els) => arms
                .iter()
                .find_map(|(_, b)| find(b))
                .or_else(|| els.as_ref().and_then(find)),
            TStmt::Match(_, arms) => arms.iter().find_map(|a| find(&a.body)),
            _ => None,
        })
    }
    let mut uses = 0;
    for f in fns {
        visit_block(&f.body, &mut |n| {
            if let Node::Expr(e) = n {
                uses += usize::from(is_stdin(e));
            }
        });
    }
    if uses != 1 {
        return None;
    }
    find(&fns[main as usize].body)
}

/// Whether the program reads `stdin` once: its one use is in the main program, outside every
/// loop, so it runs at most once. The input is then handed over instead of kept, so that it can
/// change in place (`stdin.lower`) and be freed when the program no longer needs it.
fn stdin_once(fns: &[TFn], main: FnId) -> bool {
    let count = |n: Node| usize::from(matches!(n, Node::Expr(e) if is_stdin(e)));
    let mut uses = 0;
    for f in fns {
        visit_block(&f.body, &mut |n| uses += count(n));
    }
    let (mut in_main, mut in_loops) = (0, 0);
    visit_block(&fns[main as usize].body, &mut |n| {
        in_main += count(n);
        if let Node::Stmt(s @ (TStmt::For(..) | TStmt::While(..))) = n {
            visit_stmt(s, &mut |m| in_loops += count(m));
        }
    });
    uses == 1 && in_main == 1 && in_loops == 0
}

/// Top-level numbers that are constants: assigned a literal (`B=1000000000`) by a statement of the
/// main program that runs before anything could read them, and assigned nowhere else, not even
/// through `&`. Every read of one is then its literal, so the C compiler sees the value (a
/// division by it becomes a multiplication). Only statements that read no top-level variable and
/// run no function or lambda of the program may come before the assignment.
fn constant_globals<'a>(
    fns: &'a [TFn],
    main: FnId,
    globals: &[(String, Ty)],
    t: &TypeTable,
) -> HashMap<GlobalId, &'a TExpr> {
    let mut writes = vec![0usize; globals.len()];
    for f in fns {
        visit_block(&f.body, &mut |n| {
            if let Node::Place(TPlace {
                kind: TPlaceKind::Global(g),
                ..
            }) = n
            {
                writes[*g as usize] += 1;
            }
        });
    }
    let literal = |e: &TExpr| match &e.kind {
        TExprKind::Int(_) | TExprKind::Float(_) | TExprKind::Bool(_) => true,
        TExprKind::Unary(UnOp::Neg, x) => matches!(x.kind, TExprKind::Int(_) | TExprKind::Float(_)),
        _ => false,
    };
    let scalar = |ty: Ty| {
        matches!(
            t.kind(t.shallow(ty)),
            TyKind::Int | TyKind::Float | TyKind::Bool
        )
    };
    let mut out = HashMap::new();
    for st in &fns[main as usize].body.stmts {
        if let TStmt::Assign(
            TPlace {
                kind: TPlaceKind::Global(g),
                ..
            },
            v,
        ) = st
        {
            if literal(v) && writes[*g as usize] == 1 && scalar(globals[*g as usize].1) {
                out.insert(*g, v);
                continue;
            }
        }
        // Anything that might read a top-level variable ends the statements that may come first:
        // a read, a call, a function value or a lambda that a builtin runs.
        let mut harmless = true;
        visit_stmt(st, &mut |n| {
            if let Node::Expr(e) = n {
                harmless &= !matches!(
                    e.kind,
                    TExprKind::Global(_)
                        | TExprKind::Call(..)
                        | TExprKind::CallClosure(..)
                        | TExprKind::CallFn(..)
                        | TExprKind::MakeClosure(..)
                        | TExprKind::MakeFn(..)
                ) && !matches!(&e.kind, TExprKind::Builtin(b, _) | TExprKind::BuiltinMut(b, ..)
                    if b.lambda().is_some());
            }
        });
        if !harmless {
            break;
        }
    }
    out
}

fn is_stdin(e: &TExpr) -> bool {
    matches!(e.kind, TExprKind::Builtin(Builtin::Stdin, _))
}

/// What a streamed loop reads: `stdin.lines` or `stdin.split`, as the kind of piece, and how many
/// pieces to skip first when it is sliced from a constant (`stdin.lines[1:]`).
fn stream_source(list: &TExpr) -> Option<(&'static str, i64)> {
    let (base, skip) = match &list.kind {
        TExprKind::Slice(b, Some(lo), None) => match lo.kind {
            TExprKind::Int(k) if k >= 0 => (b.as_ref(), i64::try_from(k).ok()?),
            _ => return None,
        },
        _ => (list, 0),
    };
    match &base.kind {
        TExprKind::Builtin(Builtin::Lines, a) if is_stdin(&a[0]) => Some(("line", skip)),
        TExprKind::Builtin(Builtin::Split, a) if is_stdin(&a[0]) => Some(("ws", skip)),
        _ => None,
    }
}

/// How many times a range loop runs, when that is a small constant and the body is small, so
/// that the C compiler may unroll it completely, as it does on its own only when that does not
/// grow the code: `range(3)`, `range(1,4)`, or `range(r-1,r+2)` with the same variable on both
/// sides (checked arithmetic panics rather than wrap, so the bounds differ by the constants), with
/// no step or a constant positive one. The neighbours of a cell in a grid are the usual case.
fn unroll_count(start: &TExpr, end: &TExpr, step: Option<&TExpr>, body: &TBlock) -> Option<i128> {
    #[derive(PartialEq, Clone, Copy)]
    enum Base {
        Constant,
        Local(LocalId),
        Global(GlobalId),
    }
    /// The expression as a variable (or nothing) plus a constant.
    fn parts(e: &TExpr) -> Option<(Base, i128)> {
        match &e.kind {
            TExprKind::Int(k) => Some((Base::Constant, *k)),
            TExprKind::Local(l) => Some((Base::Local(*l), 0)),
            TExprKind::Global(g) => Some((Base::Global(*g), 0)),
            TExprKind::Binary(BinOp::Add, a, b) => match (&a.kind, &b.kind) {
                (_, TExprKind::Int(k)) => parts(a).and_then(|(v, c)| Some((v, c.checked_add(*k)?))),
                (TExprKind::Int(k), _) => parts(b).and_then(|(v, c)| Some((v, c.checked_add(*k)?))),
                _ => None,
            },
            TExprKind::Binary(BinOp::Sub, a, b) => match &b.kind {
                TExprKind::Int(k) => parts(a).and_then(|(v, c)| Some((v, c.checked_sub(*k)?))),
                _ => None,
            },
            _ => None,
        }
    }
    let by = match step.map(|s| &s.kind) {
        None => 1,
        Some(TExprKind::Int(k)) if *k > 0 => *k,
        _ => return None,
    };
    let ((from, lo), (to, hi)) = (parts(start)?, parts(end)?);
    if from != to {
        return None;
    }
    let span = hi.checked_sub(lo)?;
    let trips = if span <= 0 { 0 } else { (span + by - 1) / by };
    let mut nodes = 0i128;
    visit_block(body, &mut |_| nodes += 1);
    // Up to four times: a 3x3 neighbourhood gained a fifth of its run time, while unrolling the
    // five bodies of n-body five times gained nothing and cost 7% more build time.
    ((2..=4).contains(&trips) && nodes * trips <= 512).then_some(trips)
}

struct Gen<'a> {
    t: TypeTable,
    /// Per function, per parameter: whether callers pass it +1 (see `generate`).
    consumed: Vec<Vec<bool>>,
    fns: &'a [TFn],
    globals: &'a [(String, Ty)],
    src: &'a Source,
    fwd: String,
    structs: String,
    bodies: String,
    protos: String,
    helpers: String,
    code: String,
    emitted: HashSet<Ty>,
    struct_done: HashSet<Ty>,
    sortperm_done: HashSet<Ty>,
    /// Helpers generated on first use, by name.
    lazy_done: HashSet<String>,
    lits: Vec<String>,
    lit_ids: HashMap<String, usize>,
    specs: String,
    spec_count: usize,
    stencil_done: HashSet<FnId>,
    /// Function values' wrappers and makers (v1): they call instances, so they follow the
    /// instances' prototypes.
    fnvals: String,
    tasks: bool,
    score_types: Option<ScoreTypes>,
    /// The `stdin.lines` or `stdin.split` loop that streams its input (see `streamed_stdin`).
    stream: Option<&'a TExpr>,
    /// The program reads `stdin` once (see `stdin_once`).
    stdin_once: bool,
    /// Top-level numbers that never change, with the literal each holds (see `constant_globals`).
    consts: HashMap<GlobalId, &'a TExpr>,
}

/// What a list-consuming builtin walks: a list value (C expression and type), a range of ints,
/// or the pieces of a string (`s.lines`, `s.split`, `s.split(sep)`, `s.words`, `s.chars`) made
/// one at a time by the runtime's `str_next_KIND`, each released at the end of its iteration.
enum Seq {
    List(String, Ty),
    /// `xs.rev`, walked from the end of `xs` instead of building the reversed copy.
    ListRev(String, Ty),
    /// `xs[i:j]`: the held list and the bounds `slice_bounds` gave, walked in place.
    Slice {
        list: String,
        lo: String,
        hi: String,
    },
    Range {
        lo: String,
        hi: String,
        step: String,
    },
    Pieces {
        kind: &'static str,
        src: String,
        sep: Option<String>,
    },
}

/// A string builtin whose list result can be walked one piece at a time: the runtime cursor
/// kind, the string, and the separator of `split(sep)`.
/// The bytes of a non-empty ASCII literal as two C masks, for bytes below 64 and from 64 to 127.
fn ascii_masks(lit: &str) -> Option<(String, String)> {
    if lit.is_empty() || !lit.is_ascii() {
        return None;
    }
    let (mut lo, mut hi) = (0u64, 0u64);
    for b in lit.bytes() {
        if b < 64 {
            lo |= 1 << b;
        } else {
            hi |= 1 << (b - 64);
        }
    }
    Some((format!("UINT64_C({lo:#x})"), format!("UINT64_C({hi:#x})")))
}

/// Loop variables that walk the characters of a string: `for c in s` or `for c in s.chars`.
fn char_locals(f: &TFn) -> HashSet<LocalId> {
    let mut out = HashSet::new();
    visit_block(&f.body, &mut |n| match n {
        Node::Stmt(TStmt::For(TFor::Str { var, .. }, _)) => {
            out.insert(*var);
        }
        Node::Stmt(TStmt::For(
            TFor::List {
                vars: ForVars::One(var),
                list,
            },
            _,
        )) if matches!(list.kind, TExprKind::Builtin(Builtin::Chars, _)) => {
            out.insert(*var);
        }
        _ => {}
    });
    out
}

/// Local strings that a statement appends to: `s+=t`, `s=s+t` or `s=t+s`.
fn appended_strings(f: &TFn, t: &TypeTable) -> HashSet<LocalId> {
    let mut out = HashSet::new();
    visit_block(&f.body, &mut |n| {
        let Node::Stmt(st) = n else { return };
        let (place, l) = match st {
            TStmt::Compound(p, BinOp::Add, _) => match p.kind {
                TPlaceKind::Local(l) => (p, l),
                _ => return,
            },
            TStmt::Assign(p, v) => match (&p.kind, &v.kind) {
                (&TPlaceKind::Local(l), TExprKind::Binary(BinOp::Add, a, b))
                    if [a, b]
                        .iter()
                        .any(|e| matches!(e.kind, TExprKind::Local(x) if x == l)) =>
                {
                    (p, l)
                }
                _ => return,
            },
            _ => return,
        };
        if matches!(t.kind(t.shallow(place.ty)), TyKind::Str) {
            out.insert(l);
        }
    });
    out
}

/// A one-byte string literal, as a C `char` expression: a separator the byte splitters take.
fn byte_literal(e: &TExpr) -> Option<String> {
    match &e.kind {
        TExprKind::Str(s) if s.len() == 1 => Some(format!("(char){}", s.as_bytes()[0])),
        _ => None,
    }
}

/// `k` when an index is `var + k`, `var - k`, `k + var` or `var` itself.
fn offset_of(idx: &TExpr, var: LocalId) -> Option<i64> {
    let at = |e: &TExpr| matches!(e.kind, TExprKind::Local(l) if l == var);
    let int = |e: &TExpr| match e.kind {
        TExprKind::Int(k) => i64::try_from(k).ok(),
        _ => None,
    };
    match &idx.kind {
        TExprKind::Local(l) if *l == var => Some(0),
        TExprKind::Binary(BinOp::Add, a, b) if at(a) => int(b),
        TExprKind::Binary(BinOp::Add, a, b) if at(b) => int(a),
        TExprKind::Binary(BinOp::Sub, a, b) if at(a) => int(b)?.checked_neg(),
        _ => None,
    }
}

fn is_ws_pieces(seq: &Seq) -> bool {
    matches!(
        seq,
        Seq::Pieces {
            kind: "ws",
            sep: None,
            ..
        }
    )
}

fn string_pieces(e: &TExpr) -> Option<(&'static str, &TExpr, Option<&TExpr>)> {
    let TExprKind::Builtin(b, a) = &e.kind else {
        return None;
    };
    match b {
        Builtin::Lines => Some(("line", &a[0], None)),
        Builtin::Split => Some(("ws", &a[0], None)),
        Builtin::SplitSep => Some(("sep", &a[0], Some(&a[1]))),
        Builtin::Words => Some(("word", &a[0], None)),
        Builtin::Chars => Some(("char", &a[0], None)),
        _ => None,
    }
}

/// Where each suffix property last occurs. No suffix includes the first item.
struct OperandTail {
    last_mutation: Option<usize>,
    last_impure: Option<usize>,
}

impl OperandTail {
    fn of(items: &[TExpr]) -> Self {
        let later = items.iter().enumerate().skip(1);
        Self {
            last_mutation: later
                .clone()
                .rfind(|(_, e)| contains_mutation(e))
                .map(|(i, _)| i),
            last_impure: later.clone().rfind(|(_, e)| !is_pure(e)).map(|(i, _)| i),
        }
    }

    fn after(&self, i: usize) -> (bool, bool) {
        (
            self.last_mutation.is_some_and(|j| i < j),
            self.last_impure.is_some_and(|j| i < j),
        )
    }
}

/// A C expression and whether it carries an owned (+1) reference held in a temporary.
#[derive(Clone)]
struct Val {
    c: String,
    owned: bool,
}

impl Val {
    fn b(c: impl Into<String>) -> Val {
        Val {
            c: c.into(),
            owned: false,
        }
    }
}

/// The C variables holding a folded list's measures (see `folds.rs`).
struct FoldVars {
    len: String,
    sum: String,
    bad: String,
    bad_el: String,
}

#[derive(Clone)]
struct SplitVars {
    src: String,
    bytes: String,
    len: String,
    cut1: String,
    cut2: String,
    first: String,
    second: String,
    first_ready: String,
    second_ready: String,
    sep: u8,
}

struct Contraction<'f> {
    header: &'f TFor,
    ready: String,
    column: LocalId,
    dest: LocalId,
    scalar: LocalId,
    source: LocalId,
}

#[derive(Clone, Copy)]
struct ScoreTypes {
    map: Ty,
    items: Ty,
}

struct Fx<'f> {
    score_map: Option<score_fold::Plan<'f>>,
    score_param: Option<LocalId>,
    contraction: Option<Contraction<'f>>,
    versioned: bool,
    /// Lists that the guarded version of a loop indexes without checks (see `guarded.rs`).
    guarded: Vec<LocalId>,
    /// Elements a guarded loop carries in a variable: list, loop variable, offsets read and
    /// written, and the variable.
    carried: Vec<(LocalId, LocalId, i64, i64, String)>,
    f: &'f TFn,
    out: String,
    decls: Vec<String>,
    ntmp: u32,
    frames: Vec<Vec<(String, Ty)>>,
    loops: Vec<usize>,
    /// Locals (and owned parameters) released when the function exits.
    owned_locals: Vec<LocalId>,
    indent: usize,
    /// The program body: `?` there ends the program instead of returning.
    is_main: bool,
    /// `&` parameters: C pointers to the caller's places.
    inout: HashSet<LocalId>,
    /// `x=f(..x..)`: the local being moved into `f`'s changed parameter.
    moving: Option<LocalId>,
    /// Locals kept as narrow tables (see `narrow.rs`).
    narrow: HashSet<LocalId>,
    packed_heaps: HashSet<LocalId>,
    /// Lists that are only measured, so never built (see `folds.rs`): the measures each needs,
    /// the C variables holding them once its assignment has run, and the assignment being
    /// emitted (the local, and the arguments of its `filter` or `map`).
    folds: HashMap<LocalId, folds::Uses>,
    fold_vars: HashMap<LocalId, FoldVars>,
    fold_sink: Option<(LocalId, usize)>,
    /// Local strings that a statement appends to (see `appended_strings`).
    appended: HashSet<LocalId>,
    /// Loop variables that walk the characters of a string (see `char_locals`).
    char_locals: HashSet<LocalId>,
    /// `xs.sort{key}[:k]` with a literal k: the arguments of that `sort` call, and k. The sort
    /// keeps only its first k elements, found without sorting the rest.
    top_k: Option<(usize, i64)>,
    /// `print(xs.join(sep))`: the arguments of that `join` call, which prints its pieces instead
    /// of building the string.
    print_join: Option<usize>,
    split_vars: HashMap<LocalId, SplitVars>,
    /// Keys of the place being walked that are plain locals may be read where they are, without
    /// a held copy: nothing evaluated before the place is used can change a variable.
    borrow_keys: bool,
    stencil_fallback: bool,
    /// Precomputed filtered equality results remain visible across nested statement emission.
    filtered_equality: Vec<(&'f TExpr, String)>,
    /// Open `switch` statements of integer matches: the loop depth each was opened at, the label
    /// a `break` of that loop jumps to (a C `break` would only leave the switch), and whether one
    /// did.
    switches: Vec<(usize, String, bool)>,
    labels: usize,
}

impl<'a> Gen<'a> {
    // ============================================================ types

    fn kind(&self, t: Ty) -> TyKind {
        self.t.kind(self.t.shallow(t)).clone()
    }

    /// A list literal of numbers or booleans, such as `[2,3,5,7]`, and its element type.
    fn number_literal<'e>(&self, list: &'e TExpr) -> Option<(&'e [TExpr], Ty)> {
        let TExprKind::List(elems) = &list.kind else {
            return None;
        };
        let TyKind::List(elem) = self.kind(list.ty) else {
            return None;
        };
        let number = matches!(
            self.kind(elem),
            TyKind::Int | TyKind::Float | TyKind::Bool | TyKind::Num(_)
        );
        (number && !elems.is_empty()).then_some((elems.as_slice(), elem))
    }

    fn cty(&self, t: Ty) -> String {
        match self.kind(t) {
            TyKind::Int => "int64_t".into(),
            TyKind::Float => "double".into(),
            TyKind::Num(k) => k.c().into(),
            TyKind::Bool => "bool".into(),
            TyKind::Str => "Str".into(),
            TyKind::Unit | TyKind::Never => "void".into(),
            _ => format!("T{}", self.t.shallow(t).0),
        }
    }

    fn key(&self, t: Ty) -> String {
        match self.kind(t) {
            TyKind::Int => "int".into(),
            TyKind::Float => "float".into(),
            TyKind::Num(k) => k.name().into(),
            TyKind::Bool => "bool".into(),
            TyKind::Str => "str".into(),
            _ => format!("T{}", self.t.shallow(t).0),
        }
    }

    fn managed(&self, t: Ty) -> bool {
        self.t.is_managed(t)
    }

    fn is_void(&self, t: Ty) -> bool {
        matches!(self.kind(t), TyKind::Unit | TyKind::Never)
    }

    /// Emit declarations and helpers for `t` and everything it contains.
    fn ensure(&mut self, t: Ty) {
        let t = self.t.shallow(t);
        if !self.emitted.insert(t) {
            return;
        }
        let kind = self.kind(t);
        match &kind {
            TyKind::Int
            | TyKind::Float
            | TyKind::Num(_)
            | TyKind::Bool
            | TyKind::Str
            | TyKind::Unit
            | TyKind::Never
            | TyKind::Var(_) => return,
            TyKind::List(e) | TyKind::Set(e) => self.ensure(*e),
            TyKind::Map(k, v) => {
                self.ensure(*k);
                self.ensure(*v);
            }
            TyKind::Tuple(items) => items.iter().for_each(|&i| self.ensure(i)),
            TyKind::Result(o, e) => {
                self.ensure(*o);
                self.ensure(*e);
            }
            TyKind::Fn(ps, r) => {
                ps.iter().for_each(|&p| self.ensure(p));
                self.ensure(*r);
            }
            TyKind::Record(r) => {
                let fields: Vec<Ty> = self.t.records[*r as usize]
                    .fields
                    .iter()
                    .map(|f| f.1)
                    .collect();
                fields.into_iter().for_each(|f| self.ensure(f));
            }
            TyKind::Enum(e) => {
                let fields: Vec<Ty> = self.t.enums[*e as usize]
                    .variants
                    .iter()
                    .flat_map(|v| v.fields.iter().map(|f| f.1))
                    .collect();
                // forward-declare first: enum payloads may refer back to the enum itself
                let c = self.cty(t);
                writeln!(self.fwd, "typedef struct {c}_box {c}_box;\ntypedef struct {{ int32_t tag; {c}_box *box; }} {c};").unwrap();
                fields.into_iter().for_each(|f| self.ensure(f));
            }
            TyKind::Closure(c) => {
                let caps: Vec<Ty> = self.t.closures[*c as usize]
                    .captures
                    .iter()
                    .map(|f| f.1)
                    .collect();
                caps.into_iter().for_each(|f| self.ensure(f));
            }
        }
        let (c, k) = (self.cty(t), self.key(t));
        match kind {
            TyKind::List(e) => {
                writeln!(self.fwd, "typedef struct {c}_ *{c};").unwrap();
                let (ec, ek) = (self.cty(e), self.key(e));
                let pairs = [
                    ("$L", c.as_str()),
                    ("$K", k.as_str()),
                    ("$E", ec.as_str()),
                    ("$EK", ek.as_str()),
                ];
                self.bodies += &fill(templates::LIST_STRUCT, &pairs);
                self.protos += &fill(templates::LIST_PROTOS, &pairs);
                self.helpers += &fill(templates::LIST_BODY, &pairs);
                if self.t.supports_eq(e) {
                    self.protos += &fill(templates::LIST_EQ_PROTOS, &pairs);
                    self.helpers += &fill(templates::LIST_EQ_BODY, &pairs);
                }
                if self.t.supports_hash(e) {
                    writeln!(self.protos, "static uint64_t hash_{k}({c} a);").unwrap();
                    self.helpers += &fill(templates::LIST_HASH, &pairs);
                }
                if self.t.supports_ord(e) {
                    self.protos += &fill(templates::LIST_ORD_PROTOS, &pairs);
                    self.helpers += &fill(templates::LIST_ORD_BODY, &pairs);
                }
                if e == Ty::STR {
                    writeln!(self.protos, "static {c} from_strs_{k}(RtStrs v);").unwrap();
                    self.helpers += &fill(templates::LIST_FROM_STRS, &pairs);
                    self.protos += &fill(templates::LIST_PIECES_PROTOS, &pairs);
                    self.helpers += &fill(templates::LIST_PIECES, &pairs);
                }
            }
            TyKind::Map(kt, vt) => self.emit_map(t, kt, Some(vt)),
            TyKind::Set(e) => self.emit_map(t, e, None),
            TyKind::Tuple(_) | TyKind::Record(_) | TyKind::Closure(_) | TyKind::Result(..) => {
                writeln!(self.fwd, "typedef struct {c} {c};").unwrap();
                self.emit_struct(t);
            }
            TyKind::Enum(e) => self.emit_enum(t, e),
            TyKind::Fn(..) => {
                writeln!(self.fwd, "typedef struct {c} {c};").unwrap();
                self.emit_fn_type(t);
            }
            _ => {}
        }
    }

    /// A function value (v1): the code to run and what it captured. Calls pass the environment
    /// first, then the arguments, borrowed.
    fn emit_fn_type(&mut self, t: Ty) {
        if !self.struct_done.insert(t) {
            return;
        }
        let (c, k) = (self.cty(t), self.key(t));
        let TyKind::Fn(ps, r) = self.kind(t) else {
            unreachable!()
        };
        let mut params = vec!["RtFnEnv *".to_string()];
        params.extend(ps.iter().map(|&p| self.cty(p)));
        writeln!(
            self.structs,
            "struct {c} {{ {} (*fn)({}); RtFnEnv *env; }};",
            self.cty(r),
            params.join(", ")
        )
        .unwrap();
        writeln!(
            self.protos,
            "static inline {c} retain_{k}({c} x) {{ rt_fn_retain(x.env); return x; }}\nstatic inline void release_{k}({c} x) {{ rt_fn_release(x.env); }}\nstatic inline void repr_{k}(Str *sb, {c} x) {{ (void)x; sb_adds(sb, \"<function>\"); }}\nstatic inline void str_{k}(Str *sb, {c} x) {{ repr_{k}(sb, x); }}"
        )
        .unwrap();
    }

    /// The code a function value made from instance `fid` (of the exact function `clo`) runs:
    /// it unpacks the captured values and calls the instance. Values that the instance keeps get
    /// a reference of their own, since a function value's arguments are borrowed.
    fn ensure_fn_wrapper(&mut self, fid: FnId, clo: Ty, fty: Ty) {
        if !self.lazy_done.insert(format!("fnwrap{fid}")) {
            return;
        }
        let f = &self.fns[fid as usize];
        let ncaps = match self.kind(clo) {
            TyKind::Closure(c) => self.t.closures[c as usize].captures.len(),
            _ => 0,
        };
        let (cc, ck, fc) = (self.cty(clo), self.key(clo), self.cty(fty));
        let mut params = vec!["RtFnEnv *e".to_string()];
        let mut args = Vec::new();
        let mut pre = String::new();
        if f.env.is_some() {
            if ncaps > 0 {
                args.push(format!("&((fnbox_{ck} *)e)->env"));
            } else {
                pre = format!(" (void)e; {cc} env0 = {{0}};");
                args.push("&env0".into());
            }
        } else {
            pre = " (void)e;".into();
        }
        for (i, &p) in f.params.iter().enumerate() {
            let ty = f.locals[p as usize].1;
            params.push(format!("{} a{i}", self.cty(ty)));
            args.push(if self.consumed[fid as usize][i] {
                format!("retain_{}(a{i})", self.key(ty))
            } else {
                format!("a{i}")
            });
        }
        let call = format!("{}({})", f.name, args.join(", "));
        let body = if self.is_void(f.ret) {
            format!("{call};")
        } else {
            format!("return {call};")
        };
        writeln!(
            self.fnvals,
            "static {} fnwrap_{fid}({}) {{{pre} {body} }}",
            self.cty(f.ret),
            params.join(", ")
        )
        .unwrap();
        if ncaps > 0 {
            if self.lazy_done.insert(format!("fnbox{ck}")) {
                writeln!(
                    self.helpers,
                    "typedef struct {{ RtFnEnv h; {cc} env; }} fnbox_{ck};\nstatic void fndrop_{ck}(RtFnEnv *e) {{ release_{ck}(((fnbox_{ck} *)e)->env); }}"
                )
                .unwrap();
            }
            writeln!(
                self.fnvals,
                "static {fc} fnmake_{fid}({cc} env) {{ fnbox_{ck} *b = (fnbox_{ck} *)rt_alloc(sizeof *b); b->h.rc = 1; b->h.drop = fndrop_{ck}; b->env = env; return ({fc}){{fnwrap_{fid}, &b->h}}; }}"
            )
            .unwrap();
        }
    }

    fn fields_of(&self, t: Ty) -> Vec<(String, Ty)> {
        match self.kind(t) {
            TyKind::Tuple(items) => items
                .iter()
                .enumerate()
                .map(|(i, &ty)| (format!("f{i}"), ty))
                .collect(),
            TyKind::Record(r) => self.t.records[r as usize]
                .fields
                .iter()
                .enumerate()
                .map(|(i, f)| (format!("f{i}"), f.1))
                .collect(),
            TyKind::Closure(c) => self.t.closures[c as usize]
                .captures
                .iter()
                .enumerate()
                .map(|(i, f)| (format!("c{i}"), f.1))
                .collect(),
            _ => vec![],
        }
    }

    /// By-value struct (tuple, record, closure environment, result) plus its helpers.
    fn emit_struct(&mut self, t: Ty) {
        if !self.struct_done.insert(t) {
            return;
        }
        if let TyKind::Result(o, e) = self.kind(t) {
            return self.emit_result(t, o, e);
        }
        let fields = self.fields_of(t);
        // fields held by value must be complete types first
        for (_, ft) in &fields {
            self.emit_by_value(*ft);
        }
        let (c, k) = (self.cty(t), self.key(t));
        let mut s = format!("struct {c} {{");
        if fields.is_empty() {
            s += " char unused;";
        }
        for (n, ft) in &fields {
            write!(s, " {} {n};", self.cty(*ft)).unwrap();
        }
        s += " };\n";
        self.structs += &s;
        let kind = self.kind(t);
        let mut retain = format!("static inline {c} retain_{k}({c} x) {{");
        let mut release = format!("static inline void release_{k}({c} x) {{");
        for (n, ft) in &fields {
            if self.managed(*ft) {
                write!(retain, " retain_{}(x.{n});", self.key(*ft)).unwrap();
                write!(release, " release_{}(x.{n});", self.key(*ft)).unwrap();
            }
        }
        retain += " return x; }\n";
        release += " (void)x; }\n";
        writeln!(
            self.protos,
            "static inline {c} retain_{k}({c} x);\nstatic inline void release_{k}({c} x);"
        )
        .unwrap();
        self.helpers += &retain;
        self.helpers += &release;
        if matches!(kind, TyKind::Closure(_)) {
            // containers of functions still get a printer (list helpers refer to it)
            writeln!(
                self.protos,
                "static inline void repr_{k}(Str *sb, {c} x) {{ (void)x; sb_adds(sb, \"<function>\"); }}\nstatic inline void str_{k}(Str *sb, {c} x) {{ repr_{k}(sb, x); }}"
            )
            .unwrap();
            return;
        }
        if self.t.supports_eq(t) {
            let cmp: Vec<String> = fields
                .iter()
                .map(|(n, ft)| format!("eq_{}(a.{n}, b.{n})", self.key(*ft)))
                .collect();
            writeln!(self.protos, "static bool eq_{k}({c} a, {c} b);").unwrap();
            writeln!(
                self.helpers,
                "static bool eq_{k}({c} a, {c} b) {{ return {}; }}",
                if cmp.is_empty() {
                    "true".into()
                } else {
                    cmp.join(" && ")
                }
            )
            .unwrap();
        }
        if self.t.supports_hash(t) {
            let mut h =
                format!("static uint64_t hash_{k}({c} x) {{ uint64_t h = 0x3c6ef372fe94f82bULL;");
            for (n, ft) in &fields {
                write!(h, " h = rt_combine(h, hash_{}(x.{n}));", self.key(*ft)).unwrap();
            }
            h += " return h; }\n";
            writeln!(self.protos, "static uint64_t hash_{k}({c} x);").unwrap();
            self.helpers += &h;
        }
        if self.t.supports_ord(t) {
            let mut s = format!("static int cmp_{k}({c} a, {c} b) {{ int c;");
            for (n, ft) in &fields {
                write!(
                    s,
                    " if ((c = cmp_{}(a.{n}, b.{n}))) return c;",
                    self.key(*ft)
                )
                .unwrap();
            }
            s += " return 0; }\n";
            writeln!(self.protos, "static int cmp_{k}({c} a, {c} b);").unwrap();
            self.helpers += &s;
        }
        // repr: tuples as (a, b), records as Name(x=1, y=2)
        let mut r = format!("static void repr_{k}(Str *sb, {c} x) {{");
        match &kind {
            TyKind::Record(rid) => {
                let rec = self.t.records[*rid as usize].clone();
                // a module's `geo.Circle` prints as `Circle(...)`, as Python prints a dataclass
                let shown = crate::check::short_name(&rec.name);
                write!(r, " sb_adds(sb, \"{shown}(\");").unwrap();
                for (i, (fname, ft)) in rec.fields.iter().enumerate() {
                    let sep = if i > 0 { ", " } else { "" };
                    write!(
                        r,
                        " sb_adds(sb, \"{sep}{fname}=\"); repr_{}(sb, x.f{i});",
                        self.key(*ft)
                    )
                    .unwrap();
                }
                r += " sb_addc(sb, ')'); }\n";
            }
            _ => {
                r += " sb_addc(sb, '(');";
                for (i, (n, ft)) in fields.iter().enumerate() {
                    if i > 0 {
                        r += " sb_add(sb, \", \", 2);";
                    }
                    write!(r, " repr_{}(sb, x.{n});", self.key(*ft)).unwrap();
                }
                if fields.len() == 1 {
                    r += " sb_addc(sb, ',');";
                }
                r += " sb_addc(sb, ')'); }\n";
            }
        }
        writeln!(self.protos, "static void repr_{k}(Str *sb, {c} x);\nstatic inline void str_{k}(Str *sb, {c} x) {{ repr_{k}(sb, x); }}").unwrap();
        self.helpers += &r;
    }

    /// A struct type that `t` holds by value must be complete before `t`.
    fn emit_by_value(&mut self, t: Ty) {
        match self.kind(t) {
            TyKind::Tuple(_) | TyKind::Record(_) | TyKind::Closure(_) | TyKind::Result(..) => {
                self.emit_struct(t)
            }
            TyKind::Fn(..) => self.emit_fn_type(t),
            _ => {}
        }
    }

    /// The alignment in bytes of `t`'s C type on a 64-bit target.
    fn c_align(&self, t: Ty) -> u32 {
        match self.kind(t) {
            TyKind::Bool | TyKind::Unit | TyKind::Never => 1,
            TyKind::Num(Num::I8 | Num::U8) => 1,
            TyKind::Num(Num::I16 | Num::U16) => 2,
            TyKind::Num(Num::I32 | Num::U32 | Num::F32) => 4,
            TyKind::Tuple(_) | TyKind::Record(_) | TyKind::Closure(_) => self
                .fields_of(t)
                .iter()
                .map(|f| self.c_align(f.1))
                .fold(1, u32::max),
            TyKind::Result(o, e) => self.c_align(o).max(self.c_align(e)),
            // 64-bit numbers, and pointers: strings, collections, enums, function values
            _ => 8,
        }
    }

    /// `T!E` is held by value: `{ tag ok; union { T v; E e; } u; }`. A zeroed result is an error
    /// whose payload is all zero bits, which releases nothing, like every other zeroed value.
    ///
    /// The tag is as wide as the union's alignment, so the struct has no padding. With a one-byte
    /// tag and padding after it, GCC keeps results in memory and reads the tag back as part of
    /// a wider word, a store-forwarding stall that made `?` several times slower than returning
    /// a sentinel; without padding the struct lives in registers.
    fn emit_result(&mut self, t: Ty, o: Ty, e: Ty) {
        self.emit_by_value(o);
        self.emit_by_value(e);
        let (c, k) = (self.cty(t), self.key(t));
        let (ov, ev) = (!self.is_void(o), !self.is_void(e));
        let tag = match self.c_align(t) {
            1 => "uint8_t",
            2 => "uint16_t",
            4 => "uint32_t",
            _ => "uint64_t",
        };
        let mut s = format!("struct {c} {{ {tag} ok; union {{ char unused;");
        if ov {
            write!(s, " {} v;", self.cty(o)).unwrap();
        }
        if ev {
            write!(s, " {} e;", self.cty(e)).unwrap();
        }
        s += " } u; };
";
        self.structs += &s;
        let (ok, ek) = (self.key(o), self.key(e));
        let side = |g: &Self, f: &str, x: &str| -> (String, String) {
            let a = if ov && g.managed(o) {
                format!("{f}_{ok}({x}.u.v);")
            } else {
                String::new()
            };
            let b = if ev && g.managed(e) {
                format!("{f}_{ek}({x}.u.e);")
            } else {
                String::new()
            };
            (a, b)
        };
        let (ra, rb) = side(self, "retain", "x");
        let (la, lb) = side(self, "release", "x");
        writeln!(
            self.protos,
            "static inline {c} retain_{k}({c} x);
static inline void release_{k}({c} x);"
        )
        .unwrap();
        writeln!(
            self.helpers,
            "static inline {c} retain_{k}({c} x) {{ if (x.ok) {{ {ra} }} else {{ {rb} }} return x; }}
static inline void release_{k}({c} x) {{ if (x.ok) {{ {la} }} else {{ {lb} }} }}"
        )
        .unwrap();
        let payload = |g: &Self, f: &str, args: &str, unit: &str| -> (String, String) {
            let a = if ov {
                format!("{f}_{ok}({})", args.replace('#', "v"))
            } else {
                unit.to_string()
            };
            let b = if ev {
                format!("{f}_{ek}({})", args.replace('#', "e"))
            } else {
                unit.to_string()
            };
            let _ = g;
            (a, b)
        };
        if self.t.supports_eq(t) {
            let (a, b) = payload(self, "eq", "a.u.#, b.u.#", "true");
            writeln!(self.protos, "static bool eq_{k}({c} a, {c} b);").unwrap();
            writeln!(
                self.helpers,
                "static bool eq_{k}({c} a, {c} b) {{ return a.ok == b.ok && (a.ok ? {a} : {b}); }}"
            )
            .unwrap();
        }
        if self.t.supports_hash(t) {
            let (a, b) = payload(self, "hash", "x.u.#", "0");
            writeln!(self.protos, "static uint64_t hash_{k}({c} x);").unwrap();
            writeln!(
                self.helpers,
                "static uint64_t hash_{k}({c} x) {{ return rt_combine(hash_bool(x.ok), x.ok ? {a} : {b}); }}"
            )
            .unwrap();
        }
        // a side without a value shows as `()`, as it is written: `Ok(())`
        let shown = |on: bool, key: &str, m: &str| {
            if on {
                format!(" repr_{key}(sb, x.u.{m});")
            } else {
                " sb_adds(sb, \"()\");".to_string()
            }
        };
        writeln!(
            self.protos,
            "static void repr_{k}(Str *sb, {c} x);
static inline void str_{k}(Str *sb, {c} x) {{ repr_{k}(sb, x); }}"
        )
        .unwrap();
        writeln!(
            self.helpers,
            "static void repr_{k}(Str *sb, {c} x) {{ if (x.ok) {{ sb_adds(sb, \"Ok(\");{} }} else {{ sb_adds(sb, \"Err(\");{} }} sb_addc(sb, ')'); }}",
            shown(ov, &ok, "v"),
            shown(ev, &ek, "e")
        )
        .unwrap();
    }

    fn emit_enum(&mut self, t: Ty, eid: u32) {
        let (c, k) = (self.cty(t), self.key(t));
        let en = self.t.enums[eid as usize].clone();
        let mut body = format!("struct {c}_box {{ int64_t rc; union {{ char unused;");
        for (vi, v) in en.variants.iter().enumerate() {
            if v.fields.is_empty() {
                continue;
            }
            body += " struct {";
            for (fi, (_, ft)) in v.fields.iter().enumerate() {
                write!(body, " {} f{fi};", self.cty(*ft)).unwrap();
            }
            write!(body, " }} v{vi};").unwrap();
        }
        body += " } u; };\n";
        self.bodies += &body;
        let mut h = String::new();
        writeln!(
            h,
            "static inline {c} retain_{k}({c} x) {{ if (x.box) {{ RT_CHECK_LIVE(x.box->rc); x.box->rc++; }} return x; }}"
        )
        .unwrap();
        let mut rel = format!("static void release_{k}({c} x) {{\n    if (!x.box) return;\n    RT_CHECK_LIVE(x.box->rc);\n    if (--x.box->rc == 0) {{\n        switch (x.tag) {{");
        for (vi, v) in en.variants.iter().enumerate() {
            let parts: Vec<String> = v
                .fields
                .iter()
                .enumerate()
                .filter(|(_, (_, ft))| self.managed(*ft))
                .map(|(fi, (_, ft))| format!("release_{}(x.box->u.v{vi}.f{fi});", self.key(*ft)))
                .collect();
            if !parts.is_empty() {
                write!(rel, " case {vi}: {} break;", parts.join(" ")).unwrap();
            }
        }
        rel += " default: break; }\n        rt_free(x.box);\n    }\n}\n";
        h += &rel;
        writeln!(
            self.protos,
            "static inline {c} retain_{k}({c} x);\nstatic void release_{k}({c} x);"
        )
        .unwrap();
        // constructors
        for (vi, v) in en.variants.iter().enumerate() {
            if v.fields.is_empty() {
                continue;
            }
            let params: Vec<String> = v
                .fields
                .iter()
                .enumerate()
                .map(|(fi, (_, ft))| format!("{} a{fi}", self.cty(*ft)))
                .collect();
            writeln!(
                self.protos,
                "static {c} mk_{k}_{vi}({});",
                params.join(", ")
            )
            .unwrap();
            let mut m = format!("static {c} mk_{k}_{vi}({}) {{ {c} x; x.tag = {vi}; x.box = ({c}_box *)rt_alloc(sizeof({c}_box)); x.box->rc = 1;", params.join(", "));
            for fi in 0..v.fields.len() {
                write!(m, " x.box->u.v{vi}.f{fi} = a{fi};").unwrap();
            }
            m += " return x; }\n";
            h += &m;
        }
        if self.t.supports_eq(t) {
            let mut e = format!("static bool eq_{k}({c} a, {c} b) {{ if (a.tag != b.tag) return false; if (a.box == b.box) return true; switch (a.tag) {{");
            for (vi, v) in en.variants.iter().enumerate() {
                if v.fields.is_empty() {
                    continue;
                }
                let parts: Vec<String> = v
                    .fields
                    .iter()
                    .enumerate()
                    .map(|(fi, (_, ft))| {
                        format!(
                            "eq_{}(a.box->u.v{vi}.f{fi}, b.box->u.v{vi}.f{fi})",
                            self.key(*ft)
                        )
                    })
                    .collect();
                write!(e, " case {vi}: return {};", parts.join(" && ")).unwrap();
            }
            e += " default: return true; } }\n";
            writeln!(self.protos, "static bool eq_{k}({c} a, {c} b);").unwrap();
            h += &e;
        }
        if self.t.supports_hash(t) {
            let mut e = format!("static uint64_t hash_{k}({c} x) {{ uint64_t h = hash_int(x.tag); switch (x.tag) {{");
            for (vi, v) in en.variants.iter().enumerate() {
                if v.fields.is_empty() {
                    continue;
                }
                let parts: String = v
                    .fields
                    .iter()
                    .enumerate()
                    .map(|(fi, (_, ft))| {
                        format!(
                            " h = rt_combine(h, hash_{}(x.box->u.v{vi}.f{fi}));",
                            self.key(*ft)
                        )
                    })
                    .collect();
                write!(e, " case {vi}:{parts} break;").unwrap();
            }
            e += " default: break; } return h; }\n";
            writeln!(self.protos, "static uint64_t hash_{k}({c} x);").unwrap();
            h += &e;
        }
        let mut r = format!("static void repr_{k}(Str *sb, {c} x) {{ switch (x.tag) {{");
        for (vi, v) in en.variants.iter().enumerate() {
            let shown = crate::check::short_name(&v.name);
            write!(r, " case {vi}: sb_adds(sb, \"{shown}\");").unwrap();
            if !v.fields.is_empty() {
                r += " sb_addc(sb, '(');";
                for (fi, (fname, ft)) in v.fields.iter().enumerate() {
                    let sep = if fi > 0 { ", " } else { "" };
                    write!(
                        r,
                        " sb_adds(sb, \"{sep}{fname}=\"); repr_{}(sb, x.box->u.v{vi}.f{fi});",
                        self.key(*ft)
                    )
                    .unwrap();
                }
                r += " sb_addc(sb, ')');";
            }
            r += " break;";
        }
        r += " default: break; } }\n";
        writeln!(self.protos, "static void repr_{k}(Str *sb, {c} x);\nstatic inline void str_{k}(Str *sb, {c} x) {{ repr_{k}(sb, x); }}").unwrap();
        h += &r;
        self.helpers += &h;
    }

    fn emit_map(&mut self, t: Ty, kt: Ty, vt: Option<Ty>) {
        let (c, k) = (self.cty(t), self.key(t));
        writeln!(self.fwd, "typedef struct {c}_ *{c};").unwrap();
        let (ktc, kk) = (self.cty(kt), self.key(kt));
        let (vtc, vk) = match vt {
            Some(v) => (self.cty(v), self.key(v)),
            None => ("uint8_t".to_string(), "u8".to_string()),
        };
        let text_keys = self.kind(kt) == TyKind::Str;
        let mut pairs = vec![
            ("$M", c.as_str()),
            ("$K", k.as_str()),
            ("$KT", ktc.as_str()),
            ("$KK", kk.as_str()),
            ("$VT", vtc.as_str()),
            ("$VK", vk.as_str()),
        ];
        // Text keys keep a table for one-byte keys; `$CTREB` rebuilds it when entries move.
        for (p, code) in templates::MAP_CTAB {
            pairs.push((p, if text_keys { code } else { "" }));
        }
        pairs.push((
            "$CTREB",
            if text_keys {
                "\n    if (m->ctab && !ctab_$K(m)) { rt_free(m->ctab); m->ctab = NULL; }"
            } else {
                ""
            },
        ));
        let entry_bytes = if self.score_types.is_some_and(|p| p.map == t) {
            format!("rt_array_bytes(0, (uint64_t)cap, sizeof({c}_e))")
        } else {
            format!("sizeof({c}_e) * (size_t)cap")
        };
        pairs.push(("$ENTRY_BYTES", &entry_bytes));
        self.bodies += &fill(templates::MAP_STRUCT, &pairs);
        self.protos += &fill(templates::MAP_PROTOS, &pairs);
        self.helpers += &fill(templates::MAP_BODY, &pairs);
        if text_keys {
            self.helpers += &fill(templates::MAP_CHAR, &pairs);
        }
        self.helpers += &fill(
            if vt.is_some() {
                templates::MAP_REPR
            } else {
                templates::SET_REPR
            },
            &pairs,
        );
        if self.t.supports_eq(t) {
            writeln!(self.protos, "static bool eq_{k}({c} a, {c} b);").unwrap();
            self.helpers += &fill(templates::MAP_EQ, &pairs);
        }
    }

    /// Keeping only the best k indices requires a total order. A NaN can
    /// compare equal to two different numbers, even inside a tuple or list;
    /// in that case a shortlist can disagree with sorting and then slicing.
    fn supports_partial_sort(&self, key: Ty) -> bool {
        match self.kind(key) {
            TyKind::Int | TyKind::Bool | TyKind::Str => true,
            TyKind::Num(n) => n != Num::F32,
            TyKind::Tuple(ts) => ts.iter().all(|&t| self.supports_partial_sort(t)),
            TyKind::List(t) => self.supports_partial_sort(t),
            _ => false,
        }
    }

    fn ensure_sortperm(&mut self, key: Ty) {
        if self.sortperm_done.insert(key) {
            let (c, k) = (self.cty(key), self.key(key));
            writeln!(self.protos, "static void sortperm_{k}(const {c} *keys, int64_t *perm, int64_t *tmp, int64_t n);").unwrap();
            writeln!(self.protos, "static int64_t sorttop_{k}(const {c} *keys, int64_t *perm, int64_t *tmp, int64_t n, int64_t k);").unwrap();
            self.helpers += &fill(
                templates::SORT_PERM,
                &[("$E", c.as_str()), ("$EK", k.as_str())],
            );
        }
    }

    fn ensure_eq_rev(&mut self, list: Ty) {
        let k = self.key(list);
        if self.lazy_done.insert(format!("eq_rev_{k}")) {
            let (l, ek) = (self.cty(list), self.key(self.elem(list)));
            self.helpers += &fill(
                templates::LIST_EQ_REV,
                &[("$L", l.as_str()), ("$K", k.as_str()), ("$EK", ek.as_str())],
            );
        }
    }

    /// `transpose` for a list of lists (rows shorter than the first are truncated, as with zip).
    fn ensure_transpose(&mut self, outer: Ty) {
        let k = self.key(outer);
        if !self.lazy_done.insert(format!("transpose_{k}")) {
            return;
        }
        let inner = self.elem(outer);
        let (l, ic, ik) = (self.cty(outer), self.cty(inner), self.key(inner));
        let ek = self.key(self.elem(inner));
        writeln!(self.protos, "static {l} transpose_{k}({l} g);").unwrap();
        write!(
            self.helpers,
            "static {l} transpose_{k}({l} g) {{
    int64_t rows = len_{k}(g);
    if (!rows) return NULL;
    int64_t cols = len_{ik}(g->data[0]);
    for (int64_t r = 1; r < rows; r++) if (len_{ik}(g->data[r]) < cols) cols = len_{ik}(g->data[r]);
    if (!cols) return NULL;
    {l} out = alloc_{k}(cols);
    for (int64_t c = 0; c < cols; c++) {{
        {ic} row = alloc_{ik}(rows);
        for (int64_t r = 0; r < rows; r++) row->data[r] = retain_{ek}(g->data[r]->data[c]);
        row->len = rows;
        out->data[c] = row;
    }}
    out->len = cols;
    return out;
}}
"
        )
        .unwrap();
    }

    // ============================================================ program

    fn run(&mut self, main: FnId) -> String {
        // every type mentioned anywhere gets its declarations and helpers
        let mut tys = Vec::new();
        for f in self.fns {
            collect_fn_types(f, &mut tys);
        }
        for (_, t) in self.globals {
            tys.push(*t);
        }
        for t in tys {
            self.ensure(t);
        }
        let mut fn_protos = String::new();
        for (i, f) in self.fns.iter().enumerate() {
            if i as FnId == main {
                continue;
            }
            writeln!(fn_protos, "{};", self.signature(f)).unwrap();
        }
        let mut globals = String::new();
        for (i, (name, t)) in self.globals.iter().enumerate() {
            writeln!(globals, "static {} g{i}; /* {name} */", self.cty(*t)).unwrap();
        }
        // Standalone module loads add files but don't populate project import
        // metadata. Both provenance checks must exclude module-based sources.
        let score = if self.src.project.is_none()
            && self.src.files().len() == 1
            && self.src.imports.is_empty()
        {
            score_fold::prove(&self.t, &self.fns[main as usize], self.fns)
        } else {
            None
        };
        if let Some(p) = score {
            self.prepare_score_types(self.fns[main as usize].span);
            let code = self.function(p.callback as usize, false, None, Some(p.param));
            self.code += &code;
        }
        for i in 0..self.fns.len() {
            let is_main = i as FnId == main;
            let code = self.function(i, is_main, score.filter(|_| is_main), None);
            self.code += &code;
        }
        let mut lits = format!(
            "static Str lit[{}];\nstatic void init_lits(void) {{\n",
            self.lits.len().max(1)
        );
        for (i, s) in self.lits.iter().enumerate() {
            writeln!(
                lits,
                "    lit[{i}] = str_immortal(\"{}\", {});",
                c_escape(s),
                s.len()
            )
            .unwrap();
        }
        lits += "}\n";
        let file = c_escape(&self.src.main().path.replace('\\', "/"));
        // a program of several files: runtime errors carry program-wide line numbers, which the
        // runtime turns back into a file and a line
        let files = self.src.files();
        let set_files = if files.len() > 1 {
            let names: Vec<String> = files
                .iter()
                .map(|f| format!("\"{}\"", c_escape(&f.path.replace('\\', "/"))))
                .collect();
            let firsts: Vec<String> = files.iter().map(|f| f.first_line.to_string()).collect();
            format!(
                "    static const char *const files[] = {{{}}};\n    static const int firsts[] = {{{}}};\n    rt_set_files({}, files, firsts);\n",
                names.join(", "),
                firsts.join(", "),
                files.len()
            )
        } else {
            String::new()
        };
        let mut out = String::with_capacity(RUNTIME.len() + self.code.len() * 2);
        if self.tasks {
            out += TASK_MARKER;
        }
        out += "/* generated by thorn: do not edit */\n";
        out += RUNTIME;
        if self
            .src
            .imports
            .iter()
            .any(|(_, m)| m == "native" || m == "std._host")
        {
            out += "\n";
            out += include_str!("../../runtime/thorn_copy.h");
        }
        // (sets are maps with u8 values; the runtime defines u8's helpers)
        out += "\n/* ---- types ---- */\n";
        out += &self.fwd;
        out += &self.structs;
        out += &self.bodies;
        out += "\n/* ---- helpers ---- */\n";
        out += &self.protos;
        out += &self.helpers;
        out += "\n/* ---- program ---- */\n";
        out += &lits;
        out += &self.specs;
        out += &globals;
        out += &fn_protos;
        out += &self.fnvals;
        out += "static void thorn_main(void);\n";
        out += &self.code;
        write!(
            out,
            "\nint main(int argc, char **argv) {{\n    rt_init(argc, argv, \"{file}\");\n{set_files}    init_lits();\n    thorn_main();\n    rt_finish();\n    return 0;\n}}\n"
        )
        .unwrap();
        out
    }

    fn signature(&self, f: &TFn) -> String {
        let ret = self.cty(f.ret);
        let mut params = Vec::new();
        if let Some(env) = f.env {
            params.push(format!("{} *env", self.cty(env)));
        }
        for (&p, &inout) in f.params.iter().zip(&f.inout) {
            params.push(format!(
                "{} {}{}",
                self.cty(f.locals[p as usize].1),
                if inout { "*" } else { "" },
                local_name(f, p)
            ));
        }
        if params.is_empty() {
            params.push("void".into());
        }
        format!("static {ret} {}({})", f.name, params.join(", "))
    }

    fn lit(&mut self, s: &str) -> String {
        if s.is_empty() {
            return "((Str)NULL)".into();
        }
        if s.len() == 1 {
            return format!("str_char({})", s.as_bytes()[0]);
        }
        let n = self.lits.len();
        let id = *self.lit_ids.entry(s.to_string()).or_insert(n);
        if id == n {
            self.lits.push(s.to_string());
        }
        format!("lit[{id}]")
    }

    fn spec(&mut self, spec: &str) -> String {
        let s = crate::format::parse(spec).expect("validated by the checker");
        let name = format!("spec{}", self.spec_count);
        self.spec_count += 1;
        let ch = |c: char| {
            if c == '\0' {
                "0".to_string()
            } else {
                format!("'{}'", c_char(c))
            }
        };
        writeln!(
            self.specs,
            "static const RtSpec {name} = {{{}, {}, {}, {}, {}, {}, {}, {}}};",
            ch(s.fill),
            ch(s.align),
            ch(s.sign),
            s.zero,
            s.width,
            s.comma,
            s.precision.map(|p| p as i64).unwrap_or(-1),
            ch(s.ty)
        )
        .unwrap();
        name
    }

    fn line(&self, span: crate::diag::Span) -> usize {
        self.src.global_line(span.lo)
    }

    // ============================================================ functions

    fn prepare_score_types(&mut self, span: crate::diag::Span) {
        let id = self.t.records.len() as u32;
        self.t.records.push(crate::types::RecordDef {
            name: "__deferred_int_score".into(),
            fields: vec![
                ("len".into(), Ty::INT),
                ("partial".into(), Ty::INT),
                ("first_bad".into(), Ty::INT),
                ("overflow".into(), Ty::BOOL),
            ],
            span,
        });
        let row = self.t.mk(TyKind::Record(id));
        let map = self.t.map(Ty::STR, row);
        // The internal list type supplies a distinct key to the ordinary cleanup
        // stack, not a source-level list representation or a type exposed to TIR.
        let item = self.t.tuple(vec![Ty::STR, row]);
        let items = self.t.list(item);
        self.score_types = Some(ScoreTypes { map, items });
        self.ensure(map);
        let record = self.cty(row);
        self.bodies += &score_fold::ITEMS.replace("$ROW", &record);
        self.helpers += &score_fold::HELPERS
            .replace("$ROW", &record)
            .replace("$IK", &self.key(items));
    }

    fn emit_score_projection(
        &mut self,
        fx: &mut Fx<'a>,
        p: score_fold::Plan<'a>,
        callback: &'a TExpr,
        ty: Ty,
    ) -> Val {
        let types = self.score_types.expect("private score map");
        let map = fx.lv(p.local);
        let k = self.key(types.map);
        let map_c = self.cty(types.map);
        let items = fx.tmp_plain("ScoreItems *".into());
        // Keep exactly the ordinary items list's frame lifetime, including sorting
        // and later uses of the mapped list in this statement.
        fx.frames
            .last_mut()
            .unwrap()
            .push((items.clone(), types.items));
        fx.line(&format!(
            "{items} = len_{k}({map}) ? score_items_alloc(len_{k}({map})) : NULL;"
        ));
        fx.line(&format!(
            "for (int64_t mi = 0; {map} && mi < {map}->n; mi++) {{ {map_c}_e *e = &{map}->e[mi]; if (e->live) {items}->data[{items}->len++] = ((ScoreItem){{retain_str(e->k), &e->v}}); }}"
        ));
        let v = self.expr(fx, callback);
        let clo = self.addressable(fx, v, callback.ty);
        let n = fx.tmp_plain("int64_t".into());
        fx.line(&format!("{n} = score_items_len({items});"));
        let rk = self.key(ty);
        let out = self.new_owned(fx, ty, &format!("{n} ? alloc_{rk}({n}) : NULL"));
        let j = fx.tmp_plain("int64_t".into());
        fx.line(&format!(
            "for ({j} = 0; {j} < score_items_len({items}); {j}++) {{"
        ));
        fx.indent += 1;
        let name = &self.fns[p.callback as usize].name;
        let el = self.elem(ty);
        let v = self.call_result(
            fx,
            el,
            format!("score_project_{name}(&{}, {items}->data[{j}])", clo.c),
        );
        let v = self.take(fx, v, el);
        fx.line(&format!("{}->data[{}->len++] = {v};", out.c, out.c));
        fx.indent -= 1;
        fx.line("}");
        out
    }

    fn function(
        &mut self,
        fid: usize,
        is_main: bool,
        score_map: Option<score_fold::Plan<'a>>,
        score_param: Option<LocalId>,
    ) -> String {
        let f = &self.fns[fid];
        // the base frame holds temporaries of the function's final value expression
        let mut fx = Fx {
            score_map,
            score_param,
            contraction: None,
            versioned: false,
            guarded: vec![],
            carried: vec![],
            f,
            out: String::new(),
            decls: vec![],
            ntmp: 0,
            frames: vec![vec![]],
            loops: vec![],
            owned_locals: vec![],
            indent: 1,
            is_main,
            inout: f
                .params
                .iter()
                .zip(&f.inout)
                .filter(|(_, &io)| io)
                .map(|(&l, _)| l)
                .collect(),
            moving: None,
            narrow: narrow::narrow_locals(f, &self.t),
            packed_heaps: packed_heap::locals(f, &self.t),
            folds: folds::fold_locals(f, &self.t),
            fold_vars: HashMap::new(),
            fold_sink: None,
            appended: appended_strings(f, &self.t),
            char_locals: char_locals(f),
            top_k: None,
            print_join: None,
            split_vars: HashMap::new(),
            borrow_keys: false,
            stencil_fallback: false,
            filtered_equality: vec![],
            switches: Vec::new(),
            labels: 0,
        };
        for (i, (_, ty)) in f.locals.iter().enumerate() {
            let i = i as LocalId;
            let param = f.params.iter().position(|&p| p == i);
            if param.is_none() {
                let cty = if fx.score_map.is_some_and(|p| p.local == i) {
                    self.cty(self.score_types.expect("private score map").map)
                } else if fx.packed_heaps.contains(&i) {
                    self.emit_packed_heap(*ty);
                    format!("Hp_{}", self.key(*ty))
                } else if fx.narrow.contains(&i) {
                    "RtNarrow".to_string()
                } else {
                    self.cty(*ty)
                };
                fx.decls
                    .push(format!("{cty} {} = {{0}};", local_name(f, i)));
            }
            // A parameter the body changes arrived +1 (it is consumed); other parameters are
            // borrowed, and `&` parameters belong to the caller.
            let owned = match param {
                None => true,
                Some(pi) => self.consumed[fid][pi],
            };
            if self.managed(*ty) && owned {
                fx.owned_locals.push(i);
            }
        }
        let body_value = self.block_stmts(&mut fx, &f.body);
        let ret_void = self.is_void(f.ret);
        match body_value {
            Some(v) if !ret_void => {
                let r = self.take_returned(&mut fx, f.body.value.as_deref(), v, f.ret);
                let rv = fx.tmp_plain(self.cty(f.ret));
                fx.line(&format!("{rv} = {r};"));
                self.release_all(&mut fx);
                fx.line(&format!("return {rv};"));
            }
            _ if is_main => {
                // The process is about to exit, so freeing is wasted work; debug builds free
                // everything anyway so the allocation count can prove nothing leaked.
                fx.line("#ifdef THORN_DEBUG_ALLOC");
                self.release_all(&mut fx);
                for (i, (_, t)) in self.globals.iter().enumerate() {
                    if self.managed(*t) {
                        fx.line(&format!("release_{}(g{i});", self.key(*t)));
                    }
                }
                fx.line("#endif");
            }
            _ => {
                if !block_diverges(&f.body) || ret_void {
                    self.release_all(&mut fx);
                }
                if !ret_void {
                    fx.line("__builtin_unreachable();");
                }
            }
        }
        let sig = if is_main {
            "static void thorn_main(void)".to_string()
        } else if let Some(param) = score_param {
            let env = self.cty(f.env.expect("proved projection lambda"));
            let ret = self.cty(f.ret);
            let n = local_name(f, param);
            format!(
                "static {ret} score_project_{}({env} *env, ScoreItem {n})",
                f.name
            )
        } else {
            self.signature(f)
        };
        let mut s = format!("{sig} {{\n");
        if let Some(arg) = self.ascii_sort_join_tail(&fx, is_main) {
            s += &templates::ASCII_SORT_JOIN_RETURN.replace("$S", &arg);
        }
        for d in &fx.decls {
            writeln!(s, "    {d}").unwrap();
        }
        s += &fx.out;
        s += "}\n\n";
        s
    }

    /// An early return is safe only before any effects or owned values need cleanup.
    /// The borrowed input and the optional empty literal are the chain's only operands.
    fn ascii_sort_join_tail(&self, fx: &Fx<'a>, is_main: bool) -> Option<String> {
        let f = fx.f;
        if is_main || !f.body.stmts.is_empty() || !fx.owned_locals.is_empty() {
            return None;
        }
        let value = f.body.value.as_deref()?;
        if self.kind(f.ret) != TyKind::Str || self.kind(value.ty) != TyKind::Str {
            return None;
        }
        let TExprKind::Builtin(Builtin::Join, args) = &value.kind else {
            return None;
        };
        let sorted = match args.as_slice() {
            [sorted] => sorted,
            [sorted, sep] if matches!(&sep.kind, TExprKind::Str(s) if s.is_empty()) => sorted,
            _ => return None,
        };
        let TExprKind::Builtin(Builtin::Sort, args) = &sorted.kind else {
            return None;
        };
        let [chars] = args.as_slice() else {
            return None;
        };
        let TExprKind::Builtin(Builtin::Chars, args) = &chars.kind else {
            return None;
        };
        let [source] = args.as_slice() else {
            return None;
        };
        let TExprKind::Local(l) = source.kind else {
            return None;
        };
        let strings = |ty| matches!(self.kind(ty), TyKind::List(e) if self.kind(e) == TyKind::Str);
        (self.kind(source.ty) == TyKind::Str
            && strings(chars.ty)
            && strings(sorted.ty)
            && f.params.contains(&l)
            && !fx.inout.contains(&l)
            && !fx.char_locals.contains(&l))
        .then(|| fx.lv(l))
    }

    /// Emit a block's statements; returns its trailing value expression (not yet taken).
    fn block_stmts(&mut self, fx: &mut Fx<'a>, b: &'a TBlock) -> Option<Val> {
        self.stmts(fx, &b.stmts);
        b.value.as_ref().and_then(|v| {
            if self.is_void(v.ty) {
                fx.frames.push(vec![]);
                let val = self.expr(fx, v);
                if !val.c.is_empty() {
                    fx.line(&format!("{};", val.c));
                }
                self.pop_frame(fx);
                // A final match can return explicitly in every arm. Its
                // Never value emitted the exits, not an empty C operand.
                None
            } else {
                // only a function body uses this: its value is what the function returns
                Some(self.returned_value(fx, v))
            }
        })
    }

    fn emit_packed_heap(&mut self, ty: Ty) {
        let k = self.key(ty);
        if !self.lazy_done.insert(format!("packed_heap_{k}")) {
            return;
        }
        self.ensure(ty);
        let e = packed_heap::pair_element(&self.t, ty).expect("private heap type");
        let c = self.cty(ty);
        let ec = self.cty(e);
        let pairs = [("$L", c.as_str()), ("$K", k.as_str()), ("$E", ec.as_str())];
        self.bodies += &fill(templates::PACKED_HEAP_STRUCT, &pairs);
        self.protos += &fill(templates::PACKED_HEAP_PROTOS, &pairs);
        self.helpers += &fill(templates::PACKED_HEAP_BODY, &pairs);
    }

    fn release_all(&mut self, fx: &mut Fx<'a>) {
        let frames: Vec<(String, Ty)> = fx.frames.iter().flatten().cloned().collect();
        for (n, t) in frames.iter().rev() {
            fx.line(&format!("release_{}({n});", self.key(*t)));
        }
        let owned = fx.owned_locals.clone();
        for l in owned {
            let ty = fx.f.locals[l as usize].1;
            if fx.score_map.is_some_and(|p| p.local == l) {
                let k = self.key(self.score_types.expect("private score map").map);
                fx.line(&format!("release_{k}({});", fx.lv(l)));
                continue;
            }
            if fx.packed_heaps.contains(&l) {
                fx.line(&format!(
                    "hp_free_{}(&{});",
                    self.key(ty),
                    local_name(fx.f, l)
                ));
                continue;
            }
            if fx.narrow.contains(&l) {
                fx.line(&format!("rt_narrow_free(&{});", local_name(fx.f, l)));
                continue;
            }
            fx.line(&format!(
                "release_{}({});",
                self.key(ty),
                local_name(fx.f, l)
            ));
        }
    }

    fn pop_frame(&mut self, fx: &mut Fx<'a>) {
        let frame = fx.frames.pop().unwrap();
        for (n, t) in frame.iter().rev() {
            fx.line(&format!(
                "release_{}({n}); memset(&{n}, 0, sizeof {n});",
                self.key(*t)
            ));
        }
    }

    // ============================================================ statements

    fn stmts(&mut self, fx: &mut Fx<'a>, ss: &'a [TStmt]) {
        let mut i = 0;
        while i < ss.len() {
            if let Some(n) = self.split_unpack(fx, &ss[i..]) {
                i += n;
                continue;
            }
            if let Some(n) = self.emit_split_prefix(fx, &ss[i..]) {
                i += n;
                continue;
            }
            if self.emit_filtered_mirror(fx, &ss[i..]).is_some() {
                i += 2;
                continue;
            }
            self.stmt(fx, &ss[i]);
            i += 1;
        }
    }

    /// An adjacent exact reverse equality is the only observer of the normalized list.
    fn emit_filtered_mirror(&mut self, fx: &mut Fx<'a>, ss: &'a [TStmt]) -> Option<()> {
        let p = filtered_mirror::scan(&self.t, fx.f, self.fns, ss)?;
        if fx.char_locals.contains(&p.source) {
            return None;
        }
        let fold = if p.fold_case { "folded" } else { "exact" };
        let name = format!("filtered_mirror_{}_{}", p.predicate, fold);
        if self.lazy_done.insert(name.clone()) {
            self.helpers += &filtered_mirror::SCALAR
                .replace("$NAME", &name)
                .replace("$PRED", p.predicate)
                .replace("$LEFT", if p.fold_case { "a | 32u" } else { "a" })
                .replace("$RIGHT", if p.fold_case { "b | 32u" } else { "b" });
        }
        let result = fx.tmp_plain("bool".into());
        let src = fx.lv(p.source);
        let list = fx.lv(p.list);
        let k = self.key(p.list_ty);
        self.ensure_eq_rev(p.list_ty);
        fx.line("/* closed filtered mirrored equality */");
        fx.line(&format!("if (str_is_ascii({src})) {{"));
        fx.indent += 1;
        fx.line(&format!("{result} = {name}({src});"));
        fx.indent -= 1;
        fx.line("} else {");
        fx.indent += 1;
        self.stmt(fx, &ss[0]);
        fx.line(&format!("{result} = eq_rev_{k}({list});"));
        // There is no further observer of the materialized list, including later iterations.
        fx.line(&format!("release_{k}({list}); {list} = NULL;"));
        fx.indent -= 1;
        fx.line("}");
        fx.filtered_equality.push((p.equality, result));
        self.stmt(fx, &ss[1]);
        fx.filtered_equality.pop();
        Some(())
    }

    /// Read the two fixed fields and own the original source until the last suffix use.
    /// The scanner has proved that there is no remaining consumer of the list itself.
    fn emit_split_prefix(&mut self, fx: &mut Fx<'a>, ss: &'a [TStmt]) -> Option<usize> {
        let p = split_prefix::scan(&self.t, fx.f, ss)?;
        fx.frames.push(vec![]);
        let src = self.held_expr(fx, p.src).c;
        let bytes = fx.tmp_plain("const char *".into());
        let len = fx.tmp_plain("int64_t".into());
        let cut1 = fx.tmp_plain("int64_t".into());
        let cut2 = fx.tmp_plain("int64_t".into());
        let sep = p.sep;
        fx.line("/* one-byte split prefix */");
        fx.line(&format!(
            "{bytes} = str_ptr({src}); {len} = str_bytes({src});"
        ));
        fx.line(&format!(
            "{cut1} = {len} ? rt_find_byte({bytes}, 0, {len}, (char){sep}) : -1;"
        ));
        fx.line(&format!("{cut2} = {cut1} < 0 || {cut1} + 1 == {len} ? -1 : rt_find_byte({bytes}, {cut1} + 1, {len}, (char){sep});"));
        let first = fx.tmp("Str".into(), Ty::STR, true);
        let second = fx.tmp("Str".into(), Ty::STR, true);
        let first_ready = fx.tmp_plain("bool".into());
        let second_ready = fx.tmp_plain("bool".into());
        fx.line(&format!("{first_ready} = false; {second_ready} = false;"));
        let prev = fx.split_vars.insert(
            p.local,
            SplitVars {
                src,
                bytes,
                len,
                cut1,
                cut2,
                first,
                second,
                first_ready,
                second_ready,
                sep,
            },
        );
        debug_assert!(prev.is_none());
        self.stmts(fx, &ss[1..p.count]);
        fx.split_vars.remove(&p.local);
        self.pop_frame(fx);
        Some(p.count)
    }

    fn split_prefix_read(&mut self, fx: &mut Fx<'a>, e: &'a TExpr, line: usize) -> Option<Val> {
        match &e.kind {
            TExprKind::Index(base, idx) => {
                let (TExprKind::Local(local), TExprKind::Int(i @ (0 | 1))) =
                    (&base.kind, &idx.kind)
                else {
                    return None;
                };
                let v = fx.split_vars.get(local)?.clone();
                if *i == 0 {
                    fx.line(&format!(
                        "if (!{}) {{ {} = rt_piece({}, {}, {} < 0 ? {} : {}); {} = true; }}",
                        v.first_ready,
                        v.first,
                        v.src,
                        v.bytes,
                        v.cut1,
                        v.len,
                        v.cut1,
                        v.first_ready
                    ));
                    return Some(Val::b(v.first));
                }
                fx.line(&format!(
                    "if ({} < 0) (void)rt_index(INT64_C(1), INT64_C(1), {line});",
                    v.cut1
                ));
                fx.line(&format!("if (!{}) {{ {} = rt_piece({}, {} + {} + 1, ({} < 0 ? {} : {}) - ({} + 1)); {} = true; }}",
                    v.second_ready, v.second, v.src, v.bytes, v.cut1, v.cut2, v.len, v.cut2, v.cut1, v.second_ready));
                Some(Val::b(v.second))
            }
            TExprKind::Builtin(Builtin::Join, args) => {
                let [slice, _] = args.as_slice() else {
                    return None;
                };
                let TExprKind::Slice(base, _, _) = &slice.kind else {
                    return None;
                };
                let TExprKind::Local(local) = base.kind else {
                    return None;
                };
                let v = fx.split_vars.get(&local)?;
                split_prefix::join_base(e, local, v.sep)?;
                let code = format!(
                    "{} < 0 ? NULL : rt_piece({}, {} + {} + 1, {} - ({} + 1))",
                    v.cut2, v.src, v.bytes, v.cut2, v.len, v.cut2
                );
                Some(self.new_owned(fx, Ty::STR, &code))
            }
            _ => None,
        }
    }

    /// `a,b,c=s.split(sep)` on local strings, which the checker lowers to `t=s.split(sep)`,
    /// `if t.len!=3: panic(...)` and `a=t[0]` ...: each piece goes straight into its variable,
    /// reusing the variable's buffer when nothing else holds it, and no list is built. Returns
    /// how many statements it replaced.
    fn split_unpack(&mut self, fx: &mut Fx<'a>, ss: &'a [TStmt]) -> Option<usize> {
        let TStmt::Assign(
            TPlace {
                kind: TPlaceKind::Local(tmp),
                ..
            },
            value,
        ) = ss.first()?
        else {
            return None;
        };
        // A handwritten length check can look like an unpack, but the caller
        // still observes the list assignment through an `&` parameter.
        if fx.inout.contains(tmp) {
            return None;
        }
        let (src, sep) = match &value.kind {
            TExprKind::Builtin(Builtin::Split, a) => (&a[0], None),
            TExprKind::Builtin(Builtin::SplitSep, a) => (&a[0], Some(&a[1])),
            _ => return None,
        };
        let TStmt::If(arms, None) = ss.get(1)? else {
            return None;
        };
        let [(cond, body)] = arms.as_slice() else {
            return None;
        };
        let is_tmp = |e: &TExpr| matches!(e.kind, TExprKind::Local(x) if x == *tmp);
        let TExprKind::Binary(BinOp::Ne, len, want) = &cond.kind else {
            return None;
        };
        let n = match (&len.kind, &want.kind) {
            (TExprKind::Builtin(Builtin::Len, la), TExprKind::Int(n)) if is_tmp(&la[0]) => {
                usize::try_from(*n).ok()?
            }
            _ => return None,
        };
        let ([fail @ TStmt::Expr(f)], None) = (body.stmts.as_slice(), &body.value) else {
            return None;
        };
        if !matches!(&f.kind, TExprKind::Builtin(Builtin::Panic, pa) if matches!(pa[0].kind, TExprKind::Str(_)))
        {
            return None;
        }
        // A handwritten length check can look like the start of an unpack.
        // Only an actual sequence of one or more assignments can replace it.
        if n == 0 {
            return None;
        }
        let assignments = ss.get(2..)?.get(..n)?;
        let mut targets: Vec<LocalId> = Vec::with_capacity(n);
        for (k, st) in assignments.iter().enumerate() {
            let TStmt::Assign(
                TPlace {
                    kind: TPlaceKind::Local(t),
                    ..
                },
                get,
            ) = st
            else {
                return None;
            };
            let TExprKind::Index(b, idx) = &get.kind else {
                return None;
            };
            let at_k = matches!(idx.kind, TExprKind::Int(j) if j == k as i128);
            if !is_tmp(b)
                || !at_k
                || *t == *tmp
                || targets.contains(t)
                || fx.inout.contains(t)
                || self.kind(fx.f.locals[*t as usize].1) != TyKind::Str
            {
                return None;
            }
            targets.push(*t);
        }
        // The hidden list is read nowhere else.
        let mut uses = 0;
        visit_block(&fx.f.body, &mut |nd| match nd {
            Node::Expr(e) if is_tmp(e) => uses += 1,
            Node::Place(p) if matches!(p.kind, TPlaceKind::Local(x) if x == *tmp) => uses += 1,
            _ => {}
        });
        if uses != n + 2 {
            return None;
        }
        let line = self.line(value.span);
        fx.frames.push(vec![]);
        // The source is evaluated before the separator. Keep its old value if
        // evaluating the separator or writing a piece can change the local.
        let sv = self.expr(fx, src);
        let sv = match src.kind {
            TExprKind::Local(l) if !targets.contains(&l) && !sep.is_some_and(contains_mutation) => {
                sv
            }
            _ => self.hold(fx, sv, Ty::STR),
        };
        let byte = sep.and_then(byte_literal);
        let sepv = match (sep, &byte) {
            (Some(e), None) => {
                let v = self.expr(fx, e);
                Some(self.hold(fx, v, Ty::STR).c)
            }
            _ => None,
        };
        if let Some(sp) = &sepv {
            fx.line(&format!(
                "if (str_bytes({sp}) == 0) rt_panic({line}, \"split separator is empty\");"
            ));
        }
        let pos = fx.tmp_plain("int64_t".into());
        fx.line(&format!("{pos} = 0;"));
        let calls: Vec<String> = targets
            .iter()
            .map(|t| match (&sepv, &byte) {
                (_, Some(c)) => {
                    format!("str_next_byte_into({}, {c}, &{pos}, &{})", sv.c, fx.lv(*t))
                }
                (None, None) => format!("str_next_ws_into({}, &{pos}, &{})", sv.c, fx.lv(*t)),
                (Some(sp), None) => {
                    format!("str_next_sep_into({}, {sp}, &{pos}, &{})", sv.c, fx.lv(*t))
                }
            })
            .collect();
        let more = match sep {
            None => format!("str_more_ws({}, {pos})", sv.c),
            Some(_) => format!("{pos} >= 0"),
        };
        fx.line(&format!("if (!({}) || {more}) {{", calls.join(" && ")));
        fx.indent += 1;
        self.stmt(fx, fail);
        fx.indent -= 1;
        fx.line("}");
        self.pop_frame(fx);
        Some(n + 2)
    }

    fn stmt(&mut self, fx: &mut Fx<'a>, s: &'a TStmt) {
        fx.frames.push(vec![]);
        match s {
            TStmt::Expr(e) => {
                let v = self.expr(fx, e);
                fx.discard(v);
            }
            TStmt::Assign(place, value) => match (&place.kind, &value.kind) {
                (TPlaceKind::Local(l), TExprKind::Map(entries))
                    if fx.score_map.is_some_and(|p| p.local == *l) =>
                {
                    debug_assert!(entries.is_empty());
                    fx.line(&format!(
                        "{} = NULL; /* closed deferred integer score map */",
                        fx.lv(*l)
                    ));
                }
                (TPlaceKind::Local(l), TExprKind::Builtin(_, args))
                    if fx.folds.contains_key(l) && folds::foldable(value) =>
                {
                    let l = *l;
                    if !fx.fold_vars.contains_key(&l) {
                        let st = fx.folds[&l].sum.unwrap_or(Ty::INT);
                        let v = FoldVars {
                            len: fx.tmp_plain("int64_t".into()),
                            sum: fx.tmp_plain(self.cty(st)),
                            bad: fx.tmp_plain("bool".into()),
                            bad_el: fx.tmp_plain(self.cty(st)),
                        };
                        fx.fold_vars.insert(l, v);
                    }
                    fx.fold_sink = Some((l, args.as_ptr() as usize));
                    self.assign(fx, place, value);
                    // Not emitted through the sink: the list was built, and its uses read it.
                    if fx.fold_sink.take().is_some() {
                        fx.fold_vars.remove(&l);
                    }
                }
                _ => self.assign(fx, place, value),
            },
            TStmt::Compound(place, op, value) => self.compound(fx, place, *op, value),
            TStmt::If(arms, els) => self.if_stmt(fx, arms, els.as_ref(), None),
            TStmt::While(cond, body) => {
                if !self.rect_view_while(fx, cond, body) {
                    self.plain_while(fx, cond, body);
                }
            }
            TStmt::For(header, body) => self.for_stmt(fx, header, body),
            TStmt::Match(scrut, arms) => {
                self.match_into(fx, scrut, arms, None);
            }
            TStmt::Break | TStmt::Continue => {
                let depth = *fx.loops.last().expect("checked: inside a loop");
                let pending: Vec<(String, Ty)> =
                    fx.frames[depth..].iter().flatten().cloned().collect();
                for (n, t) in pending.iter().rev() {
                    fx.line(&format!(
                        "release_{}({n}); memset(&{n}, 0, sizeof {n});",
                        self.key(*t)
                    ));
                }
                let level = fx.loops.len();
                let switch = fx.switches.iter_mut().find(|sw| sw.0 == level);
                match switch {
                    Some(sw) if matches!(s, TStmt::Break) => {
                        sw.2 = true;
                        let jump = format!("goto {};", sw.1);
                        fx.line(&jump);
                    }
                    _ => fx.line(if matches!(s, TStmt::Break) {
                        "break;"
                    } else {
                        "continue;"
                    }),
                }
            }
            TStmt::Return(value) => {
                let rv = match value {
                    Some(e) if !self.is_void(e.ty) => {
                        let v = self.returned_value(fx, e);
                        let r = self.take_returned(fx, Some(e), v, e.ty);
                        let rv = fx.tmp_plain(self.cty(e.ty));
                        fx.line(&format!("{rv} = {r};"));
                        Some(rv)
                    }
                    Some(e) => {
                        let v = self.expr(fx, e);
                        if !v.c.is_empty() {
                            fx.line(&format!("{};", v.c));
                        }
                        None
                    }
                    None => None,
                };
                self.release_all(fx);
                match rv {
                    Some(r) => fx.line(&format!("return {r};")),
                    None => fx.line("return;"),
                }
            }
        }
        self.pop_frame(fx);
    }

    fn plain_while(&mut self, fx: &mut Fx<'a>, cond: &'a TExpr, body: &'a TBlock) {
        fx.line("for (;;) {");
        fx.indent += 1;
        fx.frames.push(vec![]);
        let c = self.expr(fx, cond);
        let cv = fx.tmp_plain("bool".into());
        fx.line(&format!("{cv} = {};", c.c));
        self.pop_frame(fx);
        fx.line(&format!("if (!{cv}) break;"));
        fx.loops.push(fx.frames.len());
        self.stmts(fx, &body.stmts);
        fx.loops.pop();
        fx.indent -= 1;
        fx.line("}");
    }

    /// Keep rectangular backing for a loop that drains its first row and rotates the rest.
    /// Its two statements cannot expose a temporary row or observe intermediate lists.
    fn rect_view_while(&mut self, fx: &mut Fx<'a>, cond: &'a TExpr, body: &'a TBlock) -> bool {
        let TExprKind::Truthy(matrix) = &cond.kind else {
            return false;
        };
        let TExprKind::Local(root) = matrix.kind else {
            return false;
        };
        let TyKind::List(row) = self.kind(matrix.ty) else {
            return false;
        };
        let TyKind::List(elem) = self.kind(row) else {
            return false;
        };
        let [TStmt::Compound(out, BinOp::Add, value), TStmt::Assign(dst, next)] =
            body.stmts.as_slice()
        else {
            return false;
        };
        let TPlaceKind::Local(result) = out.kind else {
            return false;
        };
        let TExprKind::Index(base, index) = &value.kind else {
            return false;
        };
        let TExprKind::Builtin(Builtin::Rev, args) = &next.kind else {
            return false;
        };
        let [transposed] = args.as_slice() else {
            return false;
        };
        let TExprKind::Builtin(Builtin::Transpose, args) = &transposed.kind else {
            return false;
        };
        let [sliced] = args.as_slice() else {
            return false;
        };
        let TExprKind::Slice(source, Some(lo), None) = &sliced.kind else {
            return false;
        };
        if body.value.is_some()
            || root == result
            || self.t.shallow(out.ty) != self.t.shallow(row)
            || self.t.shallow(value.ty) != self.t.shallow(row)
            || fx.inout.contains(&root)
            || fx.inout.contains(&result)
            || !fx.owned_locals.contains(&root)
            || !fx.owned_locals.contains(&result)
            || fx.narrow.contains(&result)
            || fx.folds.contains_key(&result)
            || !matches!(base.kind, TExprKind::Local(l) if l == root)
            || !matches!(source.kind, TExprKind::Local(l) if l == root)
            || !matches!(dst.kind, TPlaceKind::Local(l) if l == root)
            || !matches!(index.kind, TExprKind::Int(0))
            || !matches!(lo.kind, TExprKind::Int(1))
        {
            return false;
        }

        let g = fx.lv(root);
        let o = fx.lv(result);
        let gk = self.key(matrix.ty);
        let rk = self.key(row);
        let ek = self.key(elem);
        let row_c = self.cty(row);
        fx.line("{");
        fx.indent += 1;
        fx.line(&format!("int64_t rv_rows = len_{gk}({g});"));
        fx.line(&format!(
            "int64_t rv_cols = rv_rows ? len_{rk}({g}->data[0]) : 0;"
        ));
        fx.line("bool rv_rect = rv_rows != 0;");
        fx.line("#ifdef THORN_NO_RECT_VIEW");
        fx.line("rv_rect = false;");
        fx.line("#endif");
        fx.line(&format!("for (int64_t r = 1; rv_rect && r < rv_rows; ++r) rv_rect = len_{rk}({g}->data[r]) == rv_cols;"));
        fx.line("if (rv_rect) {");
        fx.indent += 1;
        // The axes are signed unit vectors pointing along different backing dimensions.
        // Each index and updated origin denotes a cell in the original rectangular backing.
        fx.line("int64_t rv_y = 0, rv_x = 0, rv_rr = 1, rv_rc = 0, rv_cr = 0, rv_cc = 1;");
        fx.line("while (rv_rows && rv_cols) {");
        fx.indent += 1;
        fx.line(&format!(
            "{row_c} rv_dst = unique_{rk}(&{o}, rt_len_add(len_{rk}({o}), rv_cols));"
        ));
        fx.line("for (int64_t j = 0; j < rv_cols; ++j) {");
        fx.indent += 1;
        fx.line(&format!("rv_dst->data[rv_dst->len++] = retain_{ek}({g}->data[rv_y+j*rv_cr]->data[rv_x+j*rv_cc]);"));
        fx.indent -= 1;
        fx.line("}");
        fx.line("if (rv_rows <= 1) break;");
        fx.line("rv_y += rv_rr + (rv_cols-1)*rv_cr; rv_x += rv_rc + (rv_cols-1)*rv_cc;");
        fx.line("int64_t old_rows = rv_rows; rv_rows = rv_cols; rv_cols = old_rows-1;");
        fx.line("int64_t old_rr = rv_rr, old_rc = rv_rc;");
        fx.line("rv_rr = -rv_cr; rv_rc = -rv_cc; rv_cr = old_rr; rv_cc = old_rc;");
        fx.indent -= 1;
        fx.line("}");
        // The source loop ends with the outer list empty. The ordinary local owns the
        // backing until now; the destination retained every appended element.
        fx.line(&format!("release_{gk}({g}); {g} = NULL;"));
        fx.indent -= 1;
        fx.line("} else {");
        fx.indent += 1;
        self.plain_while(fx, cond, body);
        fx.indent -= 1;
        fx.line("}");
        fx.indent -= 1;
        fx.line("}");
        true
    }

    /// The C name of a narrow table that `p` indexes (`l[i]`), if it is one.
    fn narrow_place(&self, fx: &Fx<'a>, p: &TPlace) -> Option<String> {
        let TPlaceKind::Index(base, _) = &p.kind else {
            return None;
        };
        match base.kind {
            TPlaceKind::Local(l) if fx.narrow.contains(&l) => Some(local_name(fx.f, l)),
            _ => None,
        }
    }

    /// `l=[c]*n` and `l[i]=v` on a narrow table. The value is evaluated first, then the
    /// subscript, as for a list.
    fn narrow_assign(&mut self, fx: &mut Fx<'a>, place: &'a TPlace, value: &'a TExpr) -> bool {
        if let TPlaceKind::Local(l) = place.kind {
            if !fx.narrow.contains(&l) {
                return false;
            }
            let (elem, count, elem_first) =
                narrow::repeat_of(value).expect("narrow tables are made by [c]*n");
            let (first, second) = if elem_first {
                (elem, count)
            } else {
                (count, elem)
            };
            let a = self.expr(fx, first);
            let a = self.stable(fx, a, first.ty);
            let b = self.expr(fx, second);
            let (c, n) = if elem_first { (a.c, b.c) } else { (b.c, a.c) };
            fx.line(&format!(
                "rt_narrow_new(&{}, {c}, {n});",
                local_name(fx.f, l)
            ));
            return true;
        }
        let Some(l) = self.narrow_place(fx, place) else {
            return false;
        };
        let TPlaceKind::Index(_, idx) = &place.kind else {
            unreachable!()
        };
        let v = self.expr(fx, value);
        let v = self.stable(fx, v, value.ty);
        let i = self.expr(fx, idx);
        let line = self.line(idx.span);
        fx.line(&format!("rt_narrow_set(&{l}, {}, {}, {line});", i.c, v.c));
        true
    }

    fn assign(&mut self, fx: &mut Fx<'a>, place: &'a TPlace, value: &'a TExpr) {
        if let TPlaceKind::Local(l) = place.kind {
            if fx.packed_heaps.contains(&l) {
                let k = self.key(place.ty);
                let dst = fx.lv(l);
                let init = packed_heap::init(value).expect("proven heap initializer");
                if let [e] = init {
                    let val = self.expr(fx, e);
                    let v = self.stable(fx, val, e.ty);
                    let t = fx.tmp_plain(format!("Hp_{k}"));
                    fx.line(&format!("{t} = (Hp_{k}){{0}}; hp_push_{k}(&{t}, {});", v.c));
                    fx.line(&format!("hp_free_{k}(&{dst}); {dst} = {t};"));
                } else {
                    fx.line(&format!("hp_free_{k}(&{dst});"));
                }
                return;
            }
        }
        if self.narrow_assign(fx, place, value) || self.concat_in_place(fx, place, value) {
            return;
        }
        // `s=""` on a local string that is appended to keeps the buffer for the appends.
        if let (&TPlaceKind::Local(x), TExprKind::Str(lit)) = (&place.kind, &value.kind) {
            if lit.is_empty() && fx.appended.contains(&x) && !fx.inout.contains(&x) {
                fx.line(&format!("str_clear(&{});", fx.lv(x)));
                return;
            }
        }
        if let TPlaceKind::Local(x) = place.kind {
            if self.movable_into_call(fx, x, value) {
                fx.moving = Some(x);
            }
        }
        // Finish the right-hand side before walking a subscripted destination. Even walking
        // a constant subscript may run a bounds check or detach a shared container.
        let v = if indexed_place(place) {
            self.held_expr(fx, value)
        } else {
            self.expr(fx, value)
        };
        fx.moving = None;
        // place_ptr evaluates every key in order. Keep v in its frame until all keys have
        // completed: an error or loop exit in a key still has to clean it up.
        fx.borrow_keys = !place_mutates(place);
        let p = self.place_ptr(fx, place);
        fx.borrow_keys = false;
        self.store_at(fx, &p, v, place.ty);
    }

    fn store_at(&mut self, fx: &mut Fx<'a>, p: &str, v: Val, ty: Ty) {
        let nv = self.take(fx, v, ty);
        let ct = self.cty(ty);
        if self.managed(ty) {
            fx.line(&format!(
                "{{ {ct} *pp = {p}; {ct} old = *pp; *pp = {nv}; release_{}(old); }}",
                self.key(ty)
            ));
        } else {
            fx.line(&format!("*{p} = {nv};"));
        }
    }

    /// `x=f(..x..)` (or `x=f(..x..)?`) where `x` is a managed local read only as an argument
    /// for a parameter that `f` changes: `x` can be handed over instead of copied, so `f` changes
    /// the only reference in place. (Not with `??`: a fallback could skip the assignment.)
    fn movable_into_call(&self, fx: &Fx<'a>, x: LocalId, value: &TExpr) -> bool {
        let mut call = value;
        while let TExprKind::Try(inner) | TExprKind::MakeOk(inner) = &call.kind {
            call = inner;
        }
        let TExprKind::Call(fid, args) = &call.kind else {
            return false;
        };
        if fx.inout.contains(&x) || !self.managed(fx.f.locals[x as usize].1) {
            return false;
        }
        let at = args
            .iter()
            .position(|a| matches!(a.kind, TExprKind::Local(l) if l == x));
        let Some(i) = at else { return false };
        if !self.consumed[*fid as usize][i] {
            return false;
        }
        let mut uses = 0;
        visit_expr(value, &mut |n| match n {
            Node::Expr(e) => {
                if matches!(e.kind, TExprKind::Local(l) if l == x) {
                    uses += 1;
                }
            }
            Node::Place(p) => {
                if matches!(p.kind, TPlaceKind::Local(l) if l == x) {
                    uses += 1;
                }
            }
            Node::Stmt(_) => {}
        });
        uses == 1
    }

    /// `s=s+t` and `s=t+s` on a local string: append or prepend to `s` in place (when nothing
    /// else holds it) instead of building a new string. Only when `t` does not read `s` and can
    /// leave the statement only by stopping the program.
    fn concat_in_place(&mut self, fx: &mut Fx<'a>, place: &'a TPlace, value: &'a TExpr) -> bool {
        let TPlaceKind::Local(l) = place.kind else {
            return false;
        };
        let TExprKind::Binary(BinOp::Add, a, b) = &value.kind else {
            return false;
        };
        if self.kind(place.ty) != TyKind::Str || fx.inout.contains(&l) {
            return false;
        }
        let is_s = |e: &TExpr| matches!(e.kind, TExprKind::Local(x) if x == l);
        let (f, t) = match (is_s(a), is_s(b)) {
            (true, false) => ("str_append", b),
            (false, true) => ("str_prepend", a),
            _ => return false,
        };
        if reads_roots(t, &[Root::Local(l)]) || !plain_operand(t) {
            return false;
        }
        if f == "str_append" && self.is_ch(t) {
            let c = self.ch_at(fx, t).expect("a character index");
            let s = fx.lv(l);
            fx.line(&format!("rt_ch_add(&{s}, {c});"));
            return true;
        }
        let v = self.expr(fx, t);
        let v = self.stable(fx, v, t.ty);
        let s = fx.lv(l);
        fx.line(&format!("{f}(&{s}, {});", v.c));
        true
    }

    /// `s += t*k` and `s += "...{x}..."` on a local string: append to `s` directly instead of
    /// building the right-hand side first. Only when the right-hand side does not read `s` (it
    /// would see a half-built value) and cannot leave the statement early except by stopping the
    /// program, which ends with `s` unobserved.
    fn append_in_place(&mut self, fx: &mut Fx<'a>, place: &'a TPlace, value: &'a TExpr) -> bool {
        let TPlaceKind::Local(l) = place.kind else {
            return false;
        };
        if self.kind(place.ty) != TyKind::Str
            || fx.inout.contains(&l)
            || reads_roots(value, &[Root::Local(l)])
        {
            return false;
        }
        match &value.kind {
            TExprKind::Binary(BinOp::Mul, t, k)
                if self.kind(t.ty) == TyKind::Str
                    && self.kind(k.ty) == TyKind::Int
                    && plain_operand(t)
                    && plain_operand(k) =>
            {
                let line = self.line(value.span);
                let tv = self.expr(fx, t);
                let tv = self.stable(fx, tv, t.ty);
                let kv = self.expr(fx, k);
                let s = fx.lv(l);
                fx.line(&format!(
                    "str_append_repeat(&{s}, {}, {}, {line});",
                    tv.c, kv.c
                ));
                true
            }
            TExprKind::Interp(parts)
                if parts.iter().all(|p| match p {
                    TInterp::Lit(_) => true,
                    TInterp::Val(v, _) => plain_operand(v),
                }) =>
            {
                let s = fx.lv(l);
                self.interp_into(fx, &format!("&{s}"), parts);
                true
            }
            TExprKind::Index(..) if self.is_ch(value) && plain_operand(value) => {
                let c = self.ch_at(fx, value).expect("a character index");
                let s = fx.lv(l);
                fx.line(&format!("rt_ch_add(&{s}, {c});"));
                true
            }
            // `s+=a+b`: every operand is evaluated, in order, then each is appended; the
            // concatenation is never built.
            TExprKind::Binary(BinOp::Add, ..) => {
                let mut leaves = Vec::new();
                let mut stack = vec![value];
                while let Some(e) = stack.pop() {
                    match &e.kind {
                        TExprKind::Binary(BinOp::Add, a, b) if self.kind(e.ty) == TyKind::Str => {
                            stack.push(b);
                            stack.push(a);
                        }
                        _ => leaves.push(e),
                    }
                }
                if !leaves.iter().all(|e| plain_operand(e)) {
                    return false;
                }
                let vals: Vec<String> = leaves
                    .iter()
                    .map(|e| {
                        let v = self.expr(fx, e);
                        self.stable(fx, v, e.ty).c
                    })
                    .collect();
                let s = fx.lv(l);
                for v in vals {
                    fx.line(&format!("str_append(&{s}, {v});"));
                }
                true
            }
            _ => false,
        }
    }

    fn split_index_span(
        &self,
        fx: &Fx<'a>,
        expr: &TExpr,
    ) -> Option<(SplitVars, bool, String, String)> {
        let TExprKind::Index(base, idx) = &expr.kind else {
            return None;
        };
        let (TExprKind::Local(local), TExprKind::Int(i @ (0 | 1))) = (&base.kind, &idx.kind) else {
            return None;
        };
        let v = fx.split_vars.get(local)?.clone();
        let (off, len) = if *i == 0 {
            (
                "0".into(),
                format!("({} < 0 ? {} : {})", v.cut1, v.len, v.cut1),
            )
        } else {
            let off = format!("({} + 1)", v.cut1);
            let len = format!("(({} < 0 ? {} : {}) - {off})", v.cut2, v.len, v.cut2);
            (off, len)
        };
        Some((v, *i == 1, off, len))
    }

    fn split_span_eq(
        &mut self,
        fx: &mut Fx<'a>,
        op: BinOp,
        a: &'a TExpr,
        b: &'a TExpr,
    ) -> Option<Val> {
        if !matches!(op, BinOp::Eq | BinOp::Ne) {
            return None;
        }
        let (test, pat) = match (&a.kind, &b.kind) {
            (_, TExprKind::Str(s)) => (a, s),
            (TExprKind::Str(s), _) => (b, s),
            _ => return None,
        };
        let (v, checked, off, len) = self.split_index_span(fx, test)?;
        if checked {
            let line = self.line(test.span);
            fx.line(&format!(
                "if ({} < 0) (void)rt_index(INT64_C(1), INT64_C(1), {line});",
                v.cut1
            ));
        }
        let lit = self.lit(pat);
        let neg = if op == BinOp::Ne { "!" } else { "" };
        Some(Val::b(format!(
            "{neg}(({len}) == str_bytes({lit}) && rt_bytes_eq({}+{off}, str_ptr({lit}), {len}))",
            v.bytes
        )))
    }

    /// Probe a stable string span for compound updates with an otherwise pure RHS.
    fn split_map_span_slot(&mut self, fx: &mut Fx<'a>, place: &'a TPlace) -> Option<String> {
        let TPlaceKind::Index(base, idx) = &place.kind else {
            return None;
        };
        if !matches!(base.kind, TPlaceKind::Local(_) | TPlaceKind::Global(_)) {
            return None;
        }
        let TyKind::Map(kt, vt) = self.kind(base.ty) else {
            return None;
        };
        if self.kind(kt) != TyKind::Str {
            return None;
        }
        let (addr, _) = self.place_access(fx, base, false);
        let k = self.key(base.ty);
        let m = self.cty(base.ty);
        let val = self.cty(vt);
        let span = if let Some((v, checked, off, len)) = self.split_index_span(fx, idx) {
            if checked {
                let line = self.line(idx.span);
                fx.line(&format!(
                    "if ({} < 0) (void)rt_index(INT64_C(1), INT64_C(1), {line});",
                    v.cut1
                ));
            }
            format!("slot_span_{k}({addr}, {}, {off}, {len})", v.src)
        } else if let TExprKind::Slice(tok, Some(lo), Some(hi)) = &idx.kind {
            let (TExprKind::Int(lo), TExprKind::Int(hi)) = (&lo.kind, &hi.kind) else {
                return None;
            };
            if *lo < 0 || hi < lo || *hi > 63 {
                return None;
            }
            let (v, checked, off, len) = self.split_index_span(fx, tok)?;
            if checked {
                let line = self.line(tok.span);
                fx.line(&format!(
                    "if ({} < 0) (void)rt_index(INT64_C(1), INT64_C(1), {line});",
                    v.cut1
                ));
            }
            let count = hi + 1;
            let width = hi - lo;
            let dest = fx.tmp_plain(format!("{val} *"));
            fx.line(&format!(
                "if (({len}) >= {count} && rt_bytes_ascii({}+{off}, {count})) {{",
                v.bytes
            ));
            fx.indent += 1;
            fx.line(&format!(
                "{dest} = slot_span_{k}({addr}, {}, ({off})+{lo}, {width});",
                v.src
            ));
            fx.indent -= 1;
            fx.line("} else {");
            fx.indent += 1;
            fx.frames.push(vec![]);
            let owned = self.owned_tmp(fx, idx);
            fx.line(&format!("{dest} = slot_{k}({addr}, {owned});"));
            self.pop_frame(fx);
            fx.indent -= 1;
            fx.line("}");
            dest
        } else {
            let TExprKind::Builtin(Builtin::Join, args) = &idx.kind else {
                return None;
            };
            let [slice, _] = args.as_slice() else {
                return None;
            };
            let TExprKind::Slice(root, _, _) = &slice.kind else {
                return None;
            };
            let TExprKind::Local(local) = root.kind else {
                return None;
            };
            let v = fx.split_vars.get(&local)?;
            split_prefix::join_base(idx, local, v.sep)?;
            let off = format!("({} < 0 ? {} : {} + 1)", v.cut2, v.len, v.cut2);
            format!("slot_span_{k}({addr}, {}, {off}, {} - {off})", v.src, v.len)
        };
        self.ensure(base.ty);
        if self.lazy_done.insert(format!("slot_span_{k}")) {
            self.helpers += &fill(
                templates::MAP_STR_SPAN_SLOT,
                &[("$M", &m), ("$K", &k), ("$VT", &val)],
            );
        }
        Some(span)
    }

    fn compound(&mut self, fx: &mut Fx<'a>, place: &'a TPlace, op: BinOp, value: &'a TExpr) {
        if op == BinOp::Add && self.append_in_place(fx, place, value) {
            return;
        }
        if let Some(l) = self.narrow_place(fx, place) {
            // As with a list: the subscript, its check, the right-hand side, then the store
            // (checked again, as the right-hand side cannot change the table's length).
            let TPlaceKind::Index(_, idx) = &place.kind else {
                unreachable!()
            };
            let line = self.line(idx.span);
            let i = self.expr(fx, idx);
            let i = self.stable(fx, i, idx.ty);
            let old = fx.tmp_plain("int64_t".into());
            fx.line(&format!("{old} = rt_narrow_get(&{l}, {}, {line});", i.c));
            let v = self.expr(fx, value);
            let vline = self.line(value.span);
            let f = match op {
                BinOp::Add => "rt_add",
                BinOp::Sub => "rt_sub",
                BinOp::Mul => "rt_mul",
                BinOp::FloorDiv => "rt_floordiv",
                BinOp::Mod => "rt_mod",
                _ => unreachable!("narrow tables take only checked integer updates"),
            };
            fx.line(&format!(
                "rt_narrow_set(&{l}, {}, {f}({old}, {}, {vline}), {line});",
                i.c, v.c
            ));
            return;
        }
        // Augmented assignment reads the target first. Evaluate its keys once, but do not
        // keep an interior pointer across a right-hand side that can change the container.
        // A map slot is created by a write, not by reading its default. The RHS can
        // observe the map, or leave before the write (e.g. a recovery that continues).
        let defer_write = contains_mutation(value) || (!is_pure(value) && self.has_map_slot(place));
        fx.borrow_keys = !place_mutates(place) && !contains_mutation(value);
        let span = if !defer_write && is_pure(value) {
            self.split_map_span_slot(fx, place)
        } else {
            None
        };
        let (pp, read) = match span {
            Some(slot) => (slot, None),
            None => self.place_access(fx, place, defer_write),
        };
        fx.borrow_keys = false;
        let old = read.map(|v| self.hold(fx, Val::b(v), place.ty));
        let p = match &old {
            Some(v) => format!("(&{})", v.c),
            None => {
                let p = fx.tmp_plain(format!("{} *", self.cty(place.ty)));
                fx.line(&format!("{p} = {pp};"));
                p
            }
        };
        let v = self.expr(fx, value);
        let v = self.stable(fx, v, value.ty);
        let line = self.line(value.span);
        let k = self.kind(place.ty);
        let code = match (k, op) {
            (TyKind::Str, BinOp::Add) => format!("str_append({p}, {});", v.c),
            (TyKind::List(_), BinOp::Add) => {
                format!("extend_{}({p}, {});", self.key(place.ty), v.c)
            }
            (TyKind::Int, _) => {
                let f = match op {
                    BinOp::Add => "rt_add",
                    BinOp::Sub => "rt_sub",
                    BinOp::Mul => "rt_mul",
                    BinOp::FloorDiv => "rt_floordiv",
                    BinOp::Mod => "rt_mod",
                    _ => unreachable!("checked compound op"),
                };
                format!("*{p} = {f}(*{p}, {}, {line});", v.c)
            }
            (TyKind::Float, _) => match op {
                BinOp::Add => format!("*{p} += {};", v.c),
                BinOp::Sub => format!("*{p} -= {};", v.c),
                BinOp::Mul => format!("*{p} *= {};", v.c),
                BinOp::Div => format!("*{p} = rt_fdiv(*{p}, {}, {line});", v.c),
                BinOp::FloorDiv => format!("*{p} = rt_ffloordiv(*{p}, {}, {line});", v.c),
                BinOp::Mod => format!("*{p} = rt_fmod(*{p}, {}, {line});", v.c),
                _ => unreachable!("checked compound op"),
            },
            (TyKind::Num(Num::F32), _) => match op {
                BinOp::Add => format!("*{p} += {};", v.c),
                BinOp::Sub => format!("*{p} -= {};", v.c),
                BinOp::Mul => format!("*{p} *= {};", v.c),
                BinOp::Div => format!("*{p} = rt_fdiv_f32(*{p}, {}, {line});", v.c),
                BinOp::FloorDiv => format!("*{p} = rt_ffloordiv_f32(*{p}, {}, {line});", v.c),
                BinOp::Mod => format!("*{p} = rt_fmod_f32(*{p}, {}, {line});", v.c),
                _ => unreachable!("checked compound op"),
            },
            (TyKind::Num(k), _) => {
                let f = match op {
                    BinOp::Add => "add",
                    BinOp::Sub => "sub",
                    BinOp::Mul => "mul",
                    BinOp::FloorDiv => "floordiv",
                    BinOp::Mod => "mod",
                    _ => unreachable!("checked compound op"),
                };
                format!("*{p} = rt_{f}_{}(*{p}, {}, {line});", k.name(), v.c)
            }
            _ => unreachable!("checked compound op"),
        };
        fx.line(&code);
        if let Some(v) = old {
            // Resolve the same path again using the saved keys (not their expressions).
            self.store_at(fx, &pp, v, place.ty);
        }
    }

    fn has_map_slot(&self, p: &TPlace) -> bool {
        match &p.kind {
            TPlaceKind::Field(base, _) => self.has_map_slot(base),
            TPlaceKind::Index(base, _) => {
                matches!(self.kind(base.ty), TyKind::Map(..)) || self.has_map_slot(base)
            }
            _ => false,
        }
    }

    /// C expression of type `T*` addressing the place, making containers on the path unique.
    fn place_ptr(&mut self, fx: &mut Fx<'a>, p: &'a TPlace) -> String {
        self.place_access(fx, p, false).0
    }

    /// Build a writable path and, when requested, a non-mutating read of that same path.
    /// Keys are evaluated once and shared. A read of an absent map slot yields the default
    /// that the eventual write starts from, without prematurely inserting it into the map.
    fn place_access(
        &mut self,
        fx: &mut Fx<'a>,
        p: &'a TPlace,
        read: bool,
    ) -> (String, Option<String>) {
        match &p.kind {
            TPlaceKind::Local(l) => {
                let addr = if fx.inout.contains(l) {
                    local_name(fx.f, *l)
                } else {
                    format!("&{}", local_name(fx.f, *l))
                };
                (addr, read.then(|| fx.lv(*l)))
            }
            TPlaceKind::Global(g) => (format!("&g{g}"), read.then(|| format!("g{g}"))),
            TPlaceKind::Field(base, i) => {
                let (addr, value) = self.place_access(fx, base, read);
                (
                    format!("(&({addr})->f{i})"),
                    value.map(|v| format!("({v}).f{i}")),
                )
            }
            TPlaceKind::Index(base, idx) => {
                // Check an enclosing subscript before running effects in the next one.
                // The check must not create a missing map slot: the next key can exit before
                // the store. Keep saved keys, not interior pointers into movable containers.
                let check_prefix = indexed_place(base) && !is_pure(idx);
                let (addr, value) = self.place_access(fx, base, read || check_prefix);
                if check_prefix {
                    let prior = value.as_deref().expect("prefix check needs a read path");
                    fx.line(&format!("(void)({prior});"));
                }
                let value = if read { value } else { None };
                if let TPlaceKind::Local(id) = base.kind {
                    if fx.guarded.contains(&id) {
                        let i = self.guarded_index(fx, idx);
                        let list = fx.lv(id);
                        return (
                            format!("(&{list}->data[{i}])"),
                            value.map(|v| format!("({v})->data[{i}]")),
                        );
                    }
                }
                let i = match idx.kind {
                    TExprKind::Local(_) if fx.borrow_keys => self.expr(fx, idx).c,
                    _ => self.owned_tmp(fx, idx),
                };
                let k = self.key(base.ty);
                match self.kind(base.ty) {
                    TyKind::Map(..) => (
                        format!("slot_{k}({addr}, {i})"),
                        value.map(|v| format!("getor_{k}({v}, {i}, ({}){{0}})", self.cty(p.ty))),
                    ),
                    _ => {
                        let line = self.line(idx.span);
                        (
                            format!("at_{k}({addr}, {i}, {line})"),
                            value.map(|v| format!("get_{k}({v}, {i}, {line})")),
                        )
                    }
                }
            }
        }
    }

    fn if_stmt(
        &mut self,
        fx: &mut Fx<'a>,
        arms: &'a [(TExpr, TBlock)],
        els: Option<&'a TBlock>,
        result: Option<(&str, Ty)>,
    ) {
        let mut closes = 0;
        for (i, (cond, body)) in arms.iter().enumerate() {
            let _ = i;
            let c = self.expr(fx, cond);
            fx.line(&format!("if ({}) {{", c.c));
            fx.indent += 1;
            self.branch(fx, body, result);
            fx.indent -= 1;
            fx.line("} else {");
            fx.indent += 1;
            closes += 1;
        }
        if let Some(b) = els {
            self.branch(fx, b, result);
        }
        for _ in 0..closes {
            fx.indent -= 1;
            fx.line("}");
        }
    }

    /// Emit a branch body; when `result` is set, move the body's value into it.
    fn branch(&mut self, fx: &mut Fx<'a>, b: &'a TBlock, result: Option<(&str, Ty)>) {
        self.stmts(fx, &b.stmts);
        if let Some(v) = &b.value {
            fx.frames.push(vec![]);
            let val = self.expr(fx, v);
            match result {
                Some((r, ty)) if !self.is_void(v.ty) && v.ty != Ty::NEVER => {
                    let t = self.take(fx, val, ty);
                    fx.line(&format!("{r} = {t};"));
                }
                _ => {
                    if !val.c.is_empty() && !val.owned {
                        fx.line(&format!("{};", val.c));
                    }
                }
            }
            self.pop_frame(fx);
        }
    }

    /// The index of a guarded access, computed as written but without checks: the entry test
    /// showed that its value lies within the list, so the one addition or subtraction in it
    /// cannot overflow.
    fn guarded_index(&mut self, fx: &mut Fx<'a>, idx: &'a TExpr) -> String {
        match &idx.kind {
            TExprKind::Binary(op @ (BinOp::Add | BinOp::Sub), a, b) => {
                let (a, b) = (self.guarded_index(fx, a), self.guarded_index(fx, b));
                format!("({a} {} {b})", if *op == BinOp::Add { "+" } else { "-" })
            }
            _ => self.expr(fx, idx).c,
        }
    }

    /// The entry test of a guarded loop: each written list unshared, and each index within its
    /// list at both extremes of its counter. `i`, `hi` and `st` hold the loop's start, end and step.
    fn guard_test(&self, fx: &Fx<'a>, p: &guarded::Proof, i: &str, hi: &str, st: &str) -> String {
        use guarded::Base;
        let (mut all, mut up, mut down) = (vec![], vec![], vec![]);
        for t in &p.targets {
            let list = fx.lv(t.local);
            if t.written {
                all.push(format!("{list} && {list}->rc == 1"));
            }
            let n = if t.string {
                all.push(format!("str_is_ascii({list})"));
                format!("str_bytes({list})")
            } else {
                format!("len_{}({list})", self.key(fx.f.locals[t.local as usize].1))
            };
            for u in &t.uses {
                let (f, w) = match u.inv {
                    None => ("rt_gin", "0".to_string()),
                    Some((w, false)) => ("rt_gin", fx.lv(w)),
                    Some((w, true)) => ("rt_gin_sub", fx.lv(w)),
                };
                let at = |x: &str| format!("{f}({x}, INT64_C({}), {w}, {n})", u.k);
                match u.base {
                    Base::None => all.push(at("0")),
                    Base::Static { lo, hi: h } => {
                        all.push(at(&format!("INT64_C({lo})")));
                        all.push(at(&format!("INT64_C({})", h - 1)));
                    }
                    Base::Outer => {
                        up.push(at(i));
                        up.push(at(&format!("{hi} - 1")));
                        down.push(at(&format!("{hi} + 1")));
                        down.push(at(i));
                    }
                }
            }
        }
        if !up.is_empty() {
            // Counting up, the counter takes values in [start, end); counting down, (end, start].
            // An empty range passes: the loop then reads nothing.
            all.push(format!(
                "({st} > 0 ? ({i} >= {hi} || ({})) : ({i} <= {hi} || ({})))",
                up.join(" && "),
                down.join(" && ")
            ));
        }
        all.join(" && ")
    }

    fn for_stmt(&mut self, fx: &mut Fx<'a>, header: &'a TFor, body: &'a TBlock) {
        if let Some(run) = &fx.contraction {
            if std::ptr::eq(run.header, header) {
                let TFor::Range { end, .. } = header else {
                    unreachable!()
                };
                let (ready, col, dest, scalar, source) = (
                    run.ready.clone(),
                    fx.lv(run.column),
                    fx.lv(run.dest),
                    fx.lv(run.scalar),
                    fx.lv(run.source),
                );
                let end = self.expr(fx, end).c;
                let j = fx.tmp_plain("int64_t".into());
                // The caller's bounds check proved all indexes and every signed prefix sum
                // fit. The fresh row has not escaped; only it is written inside this loop.
                fx.line(&format!(
                    "/* bounded integer contraction */ if ({ready}) {{"
                ));
                fx.indent += 1;
                fx.line(&format!("int64_t *restrict dst = {dest}->data;"));
                fx.line(&format!("const int64_t *src = {source}->data;"));
                fx.line(&format!(
                    "for ({j} = 0; {j} < {end}; ++{j}) dst[{j}] += {scalar} * src[{j}];"
                ));
                // Keep the Thorn binder's value; the checked loop leaves its last actual index.
                fx.line(&format!("{col} = {end} - 1;"));
                fx.indent -= 1;
                fx.line("} else {");
                fx.indent += 1;
                self.for_stmt_stock(fx, header, body);
                fx.indent -= 1;
                fx.line("}");
                return;
            }
        } else if !fx.versioned && fx.inout.is_empty() {
            if let Some(p) = contraction::prove(&self.t, header, body)
                .filter(|p| !fx.narrow.contains(&p.dest) && !fx.narrow.contains(&p.source))
            {
                let ready = self.contraction_test(fx, &p);
                fx.contraction = Some(Contraction {
                    header: p.loop_,
                    ready,
                    column: p.column,
                    dest: p.dest,
                    scalar: p.scalar,
                    source: p.source,
                });
                self.for_stmt_stock(fx, header, body);
                fx.contraction = None;
                return;
            }
        }
        self.for_stmt_stock(fx, header, body);
    }

    /// Check before the outer loop, not between output writes, with a pure input scan. Comparing
    /// with two divisions avoids overflow in the test itself. The valid zero case still requires
    /// rectangular prefixes of both inputs. Each cell starts at zero and takes at most the number
    /// of terms in its row, so the bound covers the product and every intermediate sum.
    fn contraction_test(&mut self, fx: &mut Fx<'a>, p: &contraction::Proof<'a>) -> String {
        let left_helper = self.contraction_bound(p.left.ty);
        let right_helper = self.contraction_bound(p.right.ty);
        let left = self.expr(fx, p.left).c;
        let right = self.expr(fx, p.right).c;
        let rows = self.expr(fx, p.rows).c;
        let terms = self.expr(fx, p.terms).c;
        let cols = self.expr(fx, p.cols).c;
        let a = fx.tmp_plain("uint64_t".into());
        let b = fx.tmp_plain("uint64_t".into());
        let ready = fx.tmp_plain("bool".into());
        fx.line(&format!("{ready} = false;"));
        // A is scanned once per grid and reused across columns; B is reused across rows.
        // Small or very thin grids have too little reuse for the scans to be worthwhile.
        fx.line(&format!(
            "if ({rows} >= 16 && {cols} >= 16 && {terms} > 0) {{"
        ));
        fx.indent += 1;
        fx.line(&format!("{a} = {left_helper}({left}, {rows}, {terms});"));
        fx.line(&format!("{b} = {right_helper}({right}, {terms}, {cols});"));
        fx.line(&format!(
            "{ready} = {a} != UINT64_MAX && {b} != UINT64_MAX && \
             ({a} == 0 || {b} == 0 || {a} <= ((uint64_t)INT64_MAX / (uint64_t){terms}) / {b});"
        ));
        fx.indent -= 1;
        fx.line("}");
        ready
    }

    fn contraction_bound(&mut self, t: Ty) -> String {
        let name = format!("contraction_bound_{}", self.key(t));
        if self.lazy_done.insert(name.clone()) {
            self.helpers += &fill(
                templates::CONTRACTION_BOUND,
                &[("$F", &name), ("$L", &self.cty(t))],
            );
        }
        name
    }

    fn for_stmt_stock(&mut self, fx: &mut Fx<'a>, header: &'a TFor, body: &'a TBlock) {
        let lname = |fx: &Fx<'a>, l: LocalId| fx.lv(l);
        match header {
            TFor::Range {
                var,
                start,
                end,
                step,
            } => {
                let (i, hi, st) = (
                    fx.tmp_plain("int64_t".into()),
                    fx.tmp_plain("int64_t".into()),
                    fx.tmp_plain("int64_t".into()),
                );
                let s = self.expr(fx, start);
                fx.line(&format!("{i} = {};", s.c));
                let e = self.expr(fx, end);
                fx.line(&format!("{hi} = {};", e.c));
                match step {
                    Some(stp) => {
                        let sv = self.expr(fx, stp);
                        fx.line(&format!("{st} = {};", sv.c));
                        fx.line(&format!(
                            "if ({st} == 0) rt_panic({}, \"range step cannot be zero\");",
                            self.line(stp.span)
                        ));
                    }
                    None => fx.line(&format!("{st} = 1;")),
                }
                let v = lname(fx, *var);
                let unroll = unroll_count(start, end, step.as_ref(), body);
                let emit_loop = |this: &mut Self, fx: &mut Fx<'a>| {
                    if let Some(n) = unroll {
                        fx.line(&format!("#pragma GCC unroll {n}"));
                    }
                    fx.line(&format!("for (; {st} > 0 ? {i} < {hi} : {i} > {hi}; ) {{"));
                    fx.indent += 1;
                    fx.line(&format!("{v} = {i};"));
                    fx.line(&format!(
                        "if (__builtin_add_overflow({i}, {st}, &{i})) {i} = {hi};"
                    ));
                    // Elements this loop carries, not those of a loop around it: reloaded at
                    // the end of each step from the one the step wrote (or kept).
                    let mine: Vec<_> = fx.carried.iter().filter(|c| c.1 == *var).cloned().collect();
                    if mine.is_empty() {
                        this.loop_body(fx, body);
                        return;
                    }
                    fx.loops.push(fx.frames.len());
                    this.stmts(fx, &body.stmts);
                    fx.loops.pop();
                    for (l, _, _, write, c) in mine {
                        let list = fx.lv(l);
                        fx.line(&format!("{c} = ({list})->data[{v} + INT64_C({write})];"));
                    }
                    fx.indent -= 1;
                    fx.line("}");
                };
                let proof = if !fx.versioned {
                    guarded::prove(fx.f, &self.t, header, body)
                        .filter(|p| p.targets.iter().all(|t| !fx.narrow.contains(&t.local)))
                } else {
                    None
                };
                if let Some(p) = proof {
                    let test = self.guard_test(fx, &p, &i, &hi, &st);
                    fx.line(&format!("/* guarded list loop */ if ({test}) {{"));
                    fx.indent += 1;
                    fx.versioned = true;
                    fx.guarded = p.targets.iter().map(|t| t.local).collect();
                    for c in &p.carried {
                        let ety = match self.kind(fx.f.locals[c.local as usize].1) {
                            TyKind::List(e) => e,
                            _ => unreachable!("carried from a list"),
                        };
                        let t = fx.tmp_plain(self.cty(ety));
                        let list = fx.lv(c.local);
                        let more = if c.write > c.read { "<" } else { ">" };
                        // the element the first step reads, when there is a first step
                        fx.line(&format!(
                            "if ({i} {more} {hi}) {t} = ({list})->data[{i} + INT64_C({})];",
                            c.read
                        ));
                        fx.carried.push((c.local, c.var, c.read, c.write, t));
                    }
                    emit_loop(self, fx);
                    fx.carried.clear();
                    fx.guarded.clear();
                    fx.indent -= 1;
                    fx.line("} else {");
                    fx.indent += 1;
                    emit_loop(self, fx);
                    fx.versioned = false;
                    fx.indent -= 1;
                    fx.line("}");
                } else {
                    emit_loop(self, fx);
                }
            }
            TFor::List {
                vars: ForVars::One(var),
                list,
            } if self.stream.is_some_and(|e| std::ptr::eq(e, list)) => {
                // The input is read in blocks as the loop goes (see `streamed_stdin`). Each piece
                // replaces the loop variable's value, reusing its buffer when nothing else holds it.
                // Pieces a constant slice drops are read into a temporary, so that the variable
                // keeps its value if the loop never runs.
                let (kind, skip) = stream_source(list).expect("a streamed loop");
                if skip > 0 {
                    let s = fx.tmp_plain(self.cty(Ty::STR));
                    let k = fx.tmp_plain("int64_t".into());
                    fx.line(&format!("{s} = NULL;"));
                    fx.line(&format!(
                        "for ({k} = 0; {k} < {skip} && rt_stdin_next_{kind}(&{s}); {k}++) {{}}"
                    ));
                    fx.line(&format!("release_str({s});"));
                }
                fx.line("for (;;) {");
                fx.indent += 1;
                let v = lname(fx, *var);
                fx.line(&format!("if (!rt_stdin_next_{kind}(&{v})) break;"));
                self.loop_body(fx, body);
            }
            TFor::List {
                vars: ForVars::One(var),
                list,
            } if string_pieces(list).is_some() => {
                // `for l in s.lines`: walk the pieces without building the list. Each piece is a
                // new reference that moves into the loop variable.
                let (kind, s, sep) = string_pieces(list).unwrap();
                let Seq::Pieces { kind, src, sep } =
                    self.open_pieces(fx, kind, s, sep, self.line(list.span))
                else {
                    unreachable!()
                };
                let pos = fx.tmp_plain("int64_t".into());
                let piece = fx.tmp_plain(self.cty(Ty::STR));
                let sep = sep.map_or(String::new(), |s| format!("{s}, "));
                fx.line(&format!("{pos} = 0;"));
                fx.line("for (;;) {");
                fx.indent += 1;
                fx.line(&format!(
                    "if (!str_next_{kind}({src}, {sep}&{pos}, &{piece})) break;"
                ));
                let v = lname(fx, *var);
                fx.line(&format!("release_str({v}); {v} = {piece};"));
                self.loop_body(fx, body);
            }
            TFor::List {
                vars: ForVars::One(var),
                list,
            } if self.number_literal(list).is_some() => {
                // `for p in [2,3,5,7]`: the elements go in a C array, evaluated in order as the
                // list's would be, and the loop walks it without building a list.
                // One statement per element: C leaves the order of an initializer list open.
                let (elems, elem) = self.number_literal(list).unwrap();
                let (cty, n) = (self.cty(elem), elems.len());
                let i = fx.tmp_plain("int64_t".into());
                let arr = format!("{i}_e");
                fx.line(&format!("{{ {cty} {arr}[{n}];"));
                for (k, e) in elems.iter().enumerate() {
                    let v = self.expr(fx, e);
                    fx.line(&format!("{arr}[{k}] = {};", v.c));
                }
                fx.line(&format!("for ({i} = 0; {i} < {n}; {i}++) {{"));
                fx.indent += 1;
                let v = lname(fx, *var);
                fx.line(&format!("{v} = {arr}[{i}];"));
                self.loop_body(fx, body);
                fx.line("}");
            }
            TFor::List { vars, list } if self.list_parts(list).is_some() => {
                // `for x in xs[1:]+[y]`: one loop over the parts in place, without building the
                // slice or the concatenation. Each part is held and its bounds fixed in source
                // order, where building it would have read them.
                let parts = self.list_parts(list).unwrap();
                let TyKind::List(elem) = self.kind(list.ty) else {
                    unreachable!()
                };
                let k = self.key(list.ty);
                let mut held: Vec<(String, String, String)> = Vec::new();
                for p in parts {
                    if let Some(Seq::Slice { list, lo, hi }) = self.slice_in_place(fx, p) {
                        held.push((list, lo, hi));
                    } else {
                        let src = self.owned_tmp(fx, p);
                        held.push((src.clone(), "0".into(), format!("len_{k}({src})")));
                    }
                }
                // ends[j]: where part j stops in the combined walk
                let mut ends: Vec<String> = Vec::new();
                for (j, (_, lo, hi)) in held.iter().enumerate() {
                    let e = fx.tmp_plain("int64_t".into());
                    match j {
                        0 => fx.line(&format!("{e} = {hi} - {lo};")),
                        _ => fx.line(&format!("{e} = {} + ({hi} - {lo});", ends[j - 1])),
                    }
                    ends.push(e);
                }
                let i = fx.tmp_plain("int64_t".into());
                fx.line(&format!(
                    "for ({i} = 0; {i} < {}; {i}++) {{",
                    ends.last().unwrap()
                ));
                fx.indent += 1;
                let el = if held.len() == 1 {
                    let (src, lo, _) = &held[0];
                    format!("{src}->data[{lo} + {i}]")
                } else {
                    let p = fx.tmp_plain(format!("{} *", self.cty(elem)));
                    let mut code = String::new();
                    for (j, (src, lo, _)) in held.iter().enumerate() {
                        let at = match j {
                            0 => format!("&{src}->data[{lo} + {i}]"),
                            _ => format!("&{src}->data[{lo} + {i} - {}]", ends[j - 1]),
                        };
                        if j + 1 < held.len() {
                            code += &format!("{i} < {} ? {at} : ", ends[j]);
                        } else {
                            code += &at;
                        }
                    }
                    fx.line(&format!("{p} = {code};"));
                    format!("(*{p})")
                };
                self.bind_vars(fx, vars, &el, elem);
                self.loop_body(fx, body);
            }
            TFor::List { vars, list } => {
                let src = self.owned_tmp(fx, list);
                let k = self.key(list.ty);
                let TyKind::List(elem) = self.kind(list.ty) else {
                    unreachable!()
                };
                let i = fx.tmp_plain("int64_t".into());
                fx.line(&format!("for ({i} = 0; {i} < len_{k}({src}); {i}++) {{"));
                fx.indent += 1;
                self.bind_vars(fx, vars, &format!("{src}->data[{i}]"), elem);
                self.loop_body(fx, body);
            }
            TFor::Enumerate { index, vars, list } => {
                let src = self.owned_tmp(fx, list);
                let k = self.key(list.ty);
                let TyKind::List(elem) = self.kind(list.ty) else {
                    unreachable!()
                };
                let i = fx.tmp_plain("int64_t".into());
                fx.line(&format!("for ({i} = 0; {i} < len_{k}({src}); {i}++) {{"));
                fx.indent += 1;
                fx.line(&format!("{} = {i};", lname(fx, *index)));
                self.bind_vars(fx, vars, &format!("{src}->data[{i}]"), elem);
                self.loop_body(fx, body);
            }
            TFor::Str { var, s } => {
                let src = self.owned_tmp(fx, s);
                let (i, w) = (
                    fx.tmp_plain("int64_t".into()),
                    fx.tmp_plain("int64_t".into()),
                );
                fx.line(&format!(
                    "for ({i} = 0; {i} < str_bytes({src}); {i} += {w}) {{"
                ));
                fx.indent += 1;
                fx.line(&format!("{w} = utf8_width((unsigned char){src}->data[{i}]); if ({i} + {w} > {src}->len) {w} = {src}->len - {i};"));
                let v = lname(fx, *var);
                fx.line(&format!("release_str({v}); {v} = {w} == 1 ? str_char((unsigned char){src}->data[{i}]) : str_new({src}->data + {i}, {w});"));
                self.loop_body(fx, body);
            }
            TFor::Keys { var, map: m } | TFor::Set { var, set: m } => {
                let src = self.owned_tmp(fx, m);
                let i = fx.tmp_plain("int64_t".into());
                let kty = fx.f.locals[*var as usize].1;
                fx.line(&format!("for ({i} = 0; {src} && {i} < {src}->n; {i}++) {{"));
                fx.indent += 1;
                fx.line(&format!("if (!{src}->e[{i}].live) continue;"));
                self.assign_local(fx, *var, &format!("{src}->e[{i}].k"), kty);
                self.loop_body(fx, body);
            }
            TFor::Items { key, value, map } => {
                let src = self.owned_tmp(fx, map);
                let i = fx.tmp_plain("int64_t".into());
                let (kt, vt) = (fx.f.locals[*key as usize].1, fx.f.locals[*value as usize].1);
                fx.line(&format!("for ({i} = 0; {src} && {i} < {src}->n; {i}++) {{"));
                fx.indent += 1;
                fx.line(&format!("if (!{src}->e[{i}].live) continue;"));
                self.assign_local(fx, *key, &format!("{src}->e[{i}].k"), kt);
                self.assign_local(fx, *value, &format!("{src}->e[{i}].v"), vt);
                self.loop_body(fx, body);
            }
        }
    }

    fn loop_body(&mut self, fx: &mut Fx<'a>, body: &'a TBlock) {
        fx.loops.push(fx.frames.len());
        self.stmts(fx, &body.stmts);
        fx.loops.pop();
        fx.indent -= 1;
        fx.line("}");
    }

    fn bind_vars(&mut self, fx: &mut Fx<'a>, vars: &ForVars, elem: &str, ety: Ty) {
        match vars {
            ForVars::One(l) => self.assign_local(fx, *l, elem, ety),
            ForVars::Tuple(ls) => {
                let TyKind::Tuple(items) = self.kind(ety) else {
                    unreachable!()
                };
                for (i, (l, t)) in ls.iter().zip(items).enumerate() {
                    self.assign_local(fx, *l, &format!("{elem}.f{i}"), t);
                }
            }
        }
    }

    /// local = retain(borrowed value), releasing the old value.
    fn assign_local(&mut self, fx: &mut Fx<'a>, l: LocalId, borrowed: &str, ty: Ty) {
        let n = fx.lv(l);
        if self.managed(ty) {
            let k = self.key(ty);
            fx.line(&format!(
                "{{ {} nv = retain_{k}({borrowed}); release_{k}({n}); {n} = nv; }}",
                self.cty(ty)
            ));
        } else {
            fx.line(&format!("{n} = {borrowed};"));
        }
    }

    // ============================================================ ownership helpers

    /// A value being returned: when it is a call that takes one of the function's own locals for
    /// a parameter it changes (`f(xs)=...g(xs,..)`), that local is handed over, since the function
    /// is about to release it anyway.
    fn returned_value(&mut self, fx: &mut Fx<'a>, e: &'a TExpr) -> Val {
        let owned = fx.owned_locals.clone();
        fx.moving = owned
            .into_iter()
            .find(|&x| self.movable_into_call(fx, x, e));
        let v = self.expr(fx, e);
        fx.moving = None;
        v
    }

    /// The +1 value a function returns. Returning a local the function owns moves it out: the
    /// function is about to release it anyway.
    fn take_returned(&mut self, fx: &mut Fx<'a>, e: Option<&TExpr>, v: Val, ty: Ty) -> String {
        if let Some(TExprKind::Local(l)) = e.map(|e| &e.kind) {
            if self.managed(ty) && fx.owned_locals.contains(l) {
                let n = local_name(fx.f, *l);
                let t = fx.tmp_plain(self.cty(ty));
                fx.line(&format!("{t} = {n}; memset(&{n}, 0, sizeof {n});"));
                return t;
            }
        }
        self.take(fx, v, ty)
    }

    /// The C argument for parameter `i` of `fid`: a parameter the callee changes gets a
    /// reference of its own.
    fn pass(&mut self, fx: &mut Fx<'a>, fid: FnId, i: usize, v: Val, ty: Ty) -> String {
        if self.consumed[fid as usize][i] {
            return self.take(fx, v, ty);
        }
        v.c
    }

    /// Evaluate a call's arguments left to right. An `&` argument becomes a pointer to its place,
    /// resolved after every other argument; a by-value argument that reads a variable passed with
    /// `&` is held as its own reference first, so the callee's changes cannot show through it.
    fn call_args(&mut self, fx: &mut Fx<'a>, fid: FnId, args: &'a [TExpr]) -> Vec<String> {
        let roots: Vec<Root> = args
            .iter()
            .filter_map(|a| match &a.kind {
                TExprKind::Ref(p) => Some(p.root()),
                _ => None,
            })
            .collect();
        let mut vals: Vec<Result<Val, String>> = Vec::new();
        let mut handed_over = None;
        let tail = OperandTail::of(args);
        for (i, a) in args.iter().enumerate() {
            let after = tail.after(i);
            let v = match &a.kind {
                TExprKind::Ref(p) => Err(self.place_ptr(fx, p)),
                TExprKind::Local(l) if fx.moving == Some(*l) && self.consumed[fid as usize][i] => {
                    // `x=f(..x..)`: x is handed over below, once every argument is evaluated.
                    // Nothing else in the statement reads or changes x (`movable_into_call`).
                    handed_over = Some(i);
                    Ok(Val::b(local_name(fx.f, *l)))
                }
                _ if !roots.is_empty() && self.managed(a.ty) && reads_roots(a, &roots) => Ok(Val {
                    c: self.owned_tmp(fx, a),
                    owned: true,
                }),
                _ if !roots.is_empty() => {
                    let v = self.operand_with_tail(fx, a, after);
                    Ok(self.stable(fx, v, a.ty))
                }
                _ => Ok(self.operand_with_tail(fx, a, after)),
            };
            vals.push(v);
        }
        // only now hand over references: an early exit (`?`) in a later argument still releases
        // every temporary, and a `??continue` or `??break` there leaves `x` of `x=f(..x..)` whole
        vals.into_iter()
            .zip(args)
            .enumerate()
            .map(|(i, (v, a))| match v {
                Ok(v) if handed_over == Some(i) => {
                    // f releases x, and x is assigned again after the call
                    let t = fx.tmp_plain(self.cty(a.ty));
                    fx.line(&format!("{t} = {0}; memset(&{0}, 0, sizeof {0});", v.c));
                    t
                }
                Ok(v) => self.pass(fx, fid, i, v, a.ty),
                Err(ptr) => ptr,
            })
            .collect()
    }

    /// An owned (+1) C expression for `v`, moving it out of its temporary when possible.
    fn take(&mut self, fx: &mut Fx<'a>, v: Val, ty: Ty) -> String {
        if !self.managed(ty) {
            return v.c;
        }
        if v.owned {
            if fx.disarm(&v.c) {
                // Clear the temporary as its reference moves out. A release of it may already be
                // written on another path, such as the `continue` of a `??continue` or a match arm,
                // and a later loop iteration can take that path before the temporary is filled
                // again: it must find nothing to release.
                let t = fx.tmp_plain(self.cty(ty));
                fx.line(&format!("{t} = {0}; memset(&{0}, 0, sizeof {0});", v.c));
                return t;
            }
            return v.c;
        }
        format!("retain_{}({})", self.key(ty), v.c)
    }

    /// Snapshot a value now, including a simple variable. A managed snapshot is registered
    /// in the current cleanup frame; a later call can change the variable, not the snapshot.
    fn hold(&mut self, fx: &mut Fx<'a>, v: Val, ty: Ty) -> Val {
        if v.owned {
            return v;
        }
        let managed = self.managed(ty);
        let t = fx.tmp(self.cty(ty), ty, managed);
        let r = if managed {
            format!("retain_{}({})", self.key(ty), v.c)
        } else {
            v.c
        };
        fx.line(&format!("{t} = {r};"));
        Val {
            c: t,
            owned: managed,
        }
    }

    fn held_expr(&mut self, fx: &mut Fx<'a>, e: &'a TExpr) -> Val {
        let v = self.expr(fx, e);
        self.hold(fx, v, e.ty)
    }

    fn owned_tmp(&mut self, fx: &mut Fx<'a>, e: &'a TExpr) -> String {
        self.held_expr(fx, e).c
    }

    /// Evaluate a value into a temporary so it can be referenced more than once.
    fn stable(&mut self, fx: &mut Fx<'a>, v: Val, ty: Ty) -> Val {
        if v.owned || is_simple(&v.c) {
            return v;
        }
        let t = fx.tmp_plain(self.cty(ty));
        fx.line(&format!("{t} = {};", v.c));
        Val::b(t)
    }

    /// Store a freshly created (+1) value into a registered temporary.
    fn new_owned(&mut self, fx: &mut Fx<'a>, ty: Ty, code: &str) -> Val {
        if !self.managed(ty) {
            let t = fx.tmp_plain(self.cty(ty));
            fx.line(&format!("{t} = {code};"));
            return Val::b(t);
        }
        let t = fx.tmp(self.cty(ty), ty, true);
        fx.line(&format!("{t} = {code};"));
        Val { c: t, owned: true }
    }

    // ============================================================ expressions

    /// The checked `+` of an integer type, or None for float types.
    /// The folded local whose assignment emits the `filter` or `map` with these arguments.
    fn fold_sink_for(&self, fx: &Fx<'a>, args: &[TExpr]) -> Option<LocalId> {
        match fx.fold_sink {
            Some((l, at)) if at == args.as_ptr() as usize => Some(l),
            _ => None,
        }
    }

    /// Reset a folded list's measures before the loop that would build it.
    fn fold_start(&self, fx: &mut Fx<'a>, l: LocalId) {
        let v = &fx.fold_vars[&l];
        let line = format!(
            "/* folded list */ {} = 0; {} = 0; {} = false;",
            v.len, v.sum, v.bad
        );
        fx.line(&line);
    }

    /// Count and add one element of a folded list, `el`: added in the type of `l.sum` and
    /// checked as `sum` checks, the first addition that would overflow is kept for the `sum` that
    /// reads it.
    fn fold_step(&self, fx: &mut Fx<'a>, l: LocalId, el: &str) {
        let v = &fx.fold_vars[&l];
        let uses = fx.folds[&l];
        let mut code = String::new();
        if uses.len {
            write!(code, "{}++;", v.len).unwrap();
        }
        if let Some(st) = uses.sum {
            let ct = self.cty(st);
            match self.checked_add(st) {
                Some(_) => write!(
                    code,
                    " {{ {ct} e = ({ct})({el}), s; if (!{bad}) {{ if (__builtin_add_overflow({sum}, e, &s)) {{ {bad} = true; {be} = e; }} else {sum} = s; }} }}",
                    bad = v.bad,
                    sum = v.sum,
                    be = v.bad_el
                )
                .unwrap(),
                None => write!(code, " {} += ({ct})({el});", v.sum).unwrap(),
            }
        }
        fx.line(code.trim_start());
    }

    fn checked_add(&self, ty: Ty) -> Option<String> {
        match self.kind(ty) {
            TyKind::Int => Some("rt_add".into()),
            TyKind::Num(Num::F32) => None,
            TyKind::Num(k) => Some(format!("rt_add_{}", k.name())),
            _ => None,
        }
    }

    /// A math function computed as float, rounded to the result type when that is f32.
    fn real(&self, ty: Ty, call: String) -> String {
        if self.kind(ty) == TyKind::Num(Num::F32) {
            format!("((float){call})")
        } else {
            call
        }
    }

    /// C code converting `x` from `from` to the number type `to`; `err` is `NULL` (a failure is a
    /// runtime error) or the address of a `Str` that receives the message.
    fn conv_code(
        &self,
        from: Ty,
        to: Ty,
        x: &str,
        base: Option<&str>,
        line: usize,
        err: &str,
    ) -> String {
        let (from, to) = (self.t.shallow(from), self.t.shallow(to));
        if from == to {
            return x.to_string();
        }
        let tk = self.kind(to);
        let ti = self
            .t
            .num_info(to)
            .expect("checked: converting to a number");
        let ct = self.cty(to);
        if self.kind(from) == TyKind::Str {
            let base = base.unwrap_or("10");
            return match tk {
                TyKind::Int => format!("rt_parse_int_base_e({x}, {base}, {line}, {err})"),
                TyKind::Float => format!("rt_parse_float_e({x}, {line}, {err})"),
                TyKind::Num(Num::F32) => {
                    format!("((float)rt_parse_float_as_e({x}, \"f32\", {line}, {err}))")
                }
                TyKind::Num(Num::U64) => format!("rt_parse_u64_e({x}, {base}, {line}, {err})"),
                TyKind::Num(k) => format!(
                    "rt_{0}_i(rt_parse_int_as_e({x}, {base}, \"{0}\", {line}, {err}), {line}, {err})",
                    k.name()
                ),
                _ => unreachable!("checked: a number type"),
            };
        }
        let fi = self.t.num_info(from);
        if ti.float || fi.is_none_or(|f| f.fits_in(ti)) {
            // floats, bools and conversions that cannot fail
            return format!("(({ct}){x})");
        }
        let fi = fi.expect("a number");
        let name = match tk {
            TyKind::Num(k) => k.name(),
            _ => "int",
        };
        if fi.float {
            format!("rt_{name}_f((double){x}, {line}, {err})")
        } else if !fi.signed && fi.bits == 64 {
            format!("rt_{name}_u({x}, {line}, {err})")
        } else {
            format!("rt_{name}_i((int64_t){x}, {line}, {err})")
        }
    }

    /// An integer literal as a C constant of its type (the checker has checked that it fits).
    fn int_lit(&self, n: i128, ty: Ty) -> String {
        match self.kind(ty) {
            TyKind::Float => c_float(n as f64),
            TyKind::Num(Num::F32) => format!("((float){})", c_float(n as f32 as f64)),
            TyKind::Num(Num::U64) => format!("UINT64_C({n})"),
            TyKind::Num(k) => format!("(({}){n})", k.c()),
            _ if n == i64::MIN as i128 => "INT64_MIN".into(),
            _ => format!("INT64_C({n})"),
        }
    }

    fn expr(&mut self, fx: &mut Fx<'a>, e: &'a TExpr) -> Val {
        if let Some(v) = fx.filtered_equality(e) {
            return v;
        }
        let line = self.line(e.span);
        if !fx.split_vars.is_empty() {
            if let Some(v) = self.split_prefix_read(fx, e, line) {
                return v;
            }
        }
        match &e.kind {
            TExprKind::Int(n) => Val::b(self.int_lit(*n, e.ty)),
            TExprKind::Float(f) => Val::b(c_float(*f)),
            TExprKind::Bool(b) => Val::b(if *b { "true" } else { "false" }),
            TExprKind::Str(s) => {
                let l = self.lit(s);
                Val::b(l)
            }
            TExprKind::Unit => Val::b(""),
            TExprKind::Local(l) => Val::b(fx.lv(*l)),
            TExprKind::Global(g) => match self.consts.get(g) {
                Some(lit) => self.expr(fx, lit),
                None => Val::b(format!("g{g}")),
            },
            TExprKind::Capture(i) => Val::b(format!("env->c{i}")),
            TExprKind::Interp(parts) => {
                let sb = fx.tmp(self.cty(Ty::STR), Ty::STR, true);
                fx.line(&format!("{sb} = NULL;"));
                if !self.interp_presized(fx, &format!("&{sb}"), parts) {
                    self.interp_into(fx, &format!("&{sb}"), parts);
                }
                Val { c: sb, owned: true }
            }
            TExprKind::List(items) => {
                if items.is_empty() {
                    return Val::b(format!("(({})NULL)", self.cty(e.ty)));
                }
                let vals = self.operands(fx, items);
                let k = self.key(e.ty);
                let l = self.new_owned(fx, e.ty, &format!("alloc_{k}({})", items.len()));
                let mut s = String::new();
                for (v, it) in vals.into_iter().zip(items) {
                    let t = self.take(fx, v, it.ty);
                    write!(s, "{}->data[{}->len++] = {t}; ", l.c, l.c).unwrap();
                }
                fx.line(&s);
                l
            }
            TExprKind::Map(entries) => {
                let mty = e.ty;
                let m = self.new_owned(fx, mty, &format!("(({})NULL)", self.cty(mty)));
                for (k, v) in entries {
                    let kv = self.operand_before(fx, k, std::iter::once(v));
                    let vv = self.expr(fx, v);
                    let vt = self.take(fx, vv, v.ty);
                    fx.line(&format!("set_{}(&{}, {}, {vt});", self.key(mty), m.c, kv.c));
                }
                m
            }
            TExprKind::Tuple(items) | TExprKind::Record(items) => {
                let vals = self.operands(fx, items);
                let mut parts = Vec::new();
                for (v, it) in vals.into_iter().zip(items) {
                    parts.push(self.take(fx, v, it.ty));
                }
                let code = format!("(({}){{{}}})", self.cty(e.ty), parts.join(", "));
                self.new_owned(fx, e.ty, &code)
            }
            TExprKind::Variant(idx, fields) => {
                let k = self.key(e.ty);
                if fields.is_empty() {
                    return Val::b(format!("(({}){{{idx}, NULL}})", self.cty(e.ty)));
                }
                let vals = self.operands(fx, fields);
                let mut parts = Vec::new();
                for (v, it) in vals.into_iter().zip(fields) {
                    parts.push(self.take(fx, v, it.ty));
                }
                self.new_owned(fx, e.ty, &format!("mk_{k}_{idx}({})", parts.join(", ")))
            }
            TExprKind::Field(base, i) => {
                let b = self.expr(fx, base);
                Val::b(format!("({}).f{i}", b.c))
            }
            TExprKind::TupleGet(base, i) => {
                let b = self.expr(fx, base);
                Val::b(format!("({}).f{i}", b.c))
            }
            TExprKind::Unary(UnOp::Not, x) => {
                let v = self.expr(fx, x);
                Val::b(format!("(!{})", v.c))
            }
            TExprKind::Unary(UnOp::Neg, x) => {
                let v = self.expr(fx, x);
                match self.kind(e.ty) {
                    TyKind::Float | TyKind::Num(Num::F32) => Val::b(format!("(-{})", v.c)),
                    TyKind::Num(k) => Val::b(format!("rt_neg_{}({}, {line})", k.name(), v.c)),
                    _ => Val::b(format!("rt_neg({}, {line})", v.c)),
                }
            }
            TExprKind::Binary(op, a, b) => self.binary(fx, *op, a, b, e.ty, line),
            TExprKind::And(a, b) | TExprKind::Or(a, b) => {
                let is_and = matches!(e.kind, TExprKind::And(..));
                let r = fx.tmp_plain("bool".into());
                let av = self.expr(fx, a);
                fx.line(&format!("{r} = {};", av.c));
                fx.line(&format!("if ({}{r}) {{", if is_and { "" } else { "!" }));
                fx.indent += 1;
                fx.frames.push(vec![]);
                let bv = self.expr(fx, b);
                fx.line(&format!("{r} = {};", bv.c));
                self.pop_frame(fx);
                fx.indent -= 1;
                fx.line("}");
                Val::b(r)
            }
            TExprKind::Cond(c, a, b) => {
                let managed = self.managed(e.ty);
                // Managed conditionals emit their branch immediately; a deferred scalar
                // expression might instead consume the equality after another operation.
                let fused = if managed {
                    self.eq_rev_condition(fx, c)
                } else {
                    None
                };
                let cv = fused.unwrap_or_else(|| self.expr(fx, c));
                if !self.is_void(e.ty) && !managed && is_pure(a) && is_pure(b) {
                    let av = self.expr(fx, a);
                    let bv = self.expr(fx, b);
                    return Val::b(format!("({} ? {} : {})", cv.c, av.c, bv.c));
                }
                let r = (!self.is_void(e.ty)).then(|| fx.tmp(self.cty(e.ty), e.ty, managed));
                fx.line(&format!("if ({}) {{", cv.c));
                fx.indent += 1;
                for (x, last) in [(a, false), (b, true)] {
                    fx.frames.push(vec![]);
                    let v = self.expr(fx, x);
                    if let Some(r) = r.as_ref().filter(|_| !self.is_void(x.ty)) {
                        let t = self.take(fx, v, e.ty);
                        fx.line(&format!("{r} = {t};"));
                    } else {
                        fx.discard(v);
                    }
                    self.pop_frame(fx);
                    fx.indent -= 1;
                    fx.line(if last { "}" } else { "} else {" });
                    if !last {
                        fx.indent += 1;
                    }
                }
                Val {
                    c: r.unwrap_or_default(),
                    owned: managed,
                }
            }
            TExprKind::ToFloat(x) => {
                let v = self.expr(fx, x);
                Val::b(format!("((double){})", v.c))
            }
            TExprKind::Convert(x, base) => {
                let v = self.operand_before(fx, x, base.as_deref());
                let b = base.as_ref().map(|b| self.expr(fx, b).c);
                Val::b(self.conv_code(x.ty, e.ty, &v.c, b.as_deref(), line, "NULL"))
            }
            TExprKind::Truthy(x) => {
                if let TExprKind::Local(l) = x.kind {
                    if fx.packed_heaps.contains(&l) {
                        return Val::b(format!("(hp_len_{}(&{}) != 0)", self.key(x.ty), fx.lv(l)));
                    }
                }
                let v = self.expr(fx, x);
                Val::b(match self.kind(x.ty) {
                    TyKind::Int | TyKind::Num(_) => format!("({} != 0)", v.c),
                    TyKind::Float => format!("({} != 0.0)", v.c),
                    TyKind::Str => format!("(str_bytes({}) != 0)", v.c),
                    _ => format!("(len_{}({}) != 0)", self.key(x.ty), v.c),
                })
            }
            TExprKind::Call(fid, args) => {
                let a = self.call_args(fx, *fid, args);
                let call = format!("{}({})", self.fns[*fid as usize].name, a.join(", "));
                self.call_result(fx, e.ty, call)
            }
            TExprKind::Ref(_) => unreachable!("checked: `&` only as a call argument"),
            TExprKind::MakeClosure(caps) => {
                if caps.is_empty() {
                    return Val::b(format!("(({}){{0}})", self.cty(e.ty)));
                }
                let vals = self.operands(fx, caps);
                let mut parts = Vec::new();
                for (v, it) in vals.into_iter().zip(caps) {
                    parts.push(self.take(fx, v, it.ty));
                }
                let code = format!("(({}){{{}}})", self.cty(e.ty), parts.join(", "));
                self.new_owned(fx, e.ty, &code)
            }
            TExprKind::MakeFn(fid, inner) => {
                self.ensure_fn_wrapper(*fid, inner.ty, e.ty);
                let ncaps = match self.kind(inner.ty) {
                    TyKind::Closure(c) => self.t.closures[c as usize].captures.len(),
                    _ => 0,
                };
                let v = self.expr(fx, inner);
                if ncaps == 0 {
                    // nothing captured: no environment to allocate
                    return Val::b(format!("(({}){{fnwrap_{fid}, NULL}})", self.cty(e.ty)));
                }
                let env = self.take(fx, v, inner.ty);
                self.new_owned(fx, e.ty, &format!("fnmake_{fid}({env})"))
            }
            TExprKind::CallFn(callee, args) => {
                let fv = self.operand_before(fx, callee, args);
                let fv = self.addressable(fx, fv, callee.ty);
                let vals = self.operands(fx, args);
                let mut a = vec![format!("{}.env", fv.c)];
                a.extend(vals.into_iter().map(|v| v.c));
                let call = format!("{}.fn({})", fv.c, a.join(", "));
                self.call_result(fx, e.ty, call)
            }
            TExprKind::EnvSelf => Val::b("(*env)"),
            TExprKind::CallClosure(fid, clo, args) => {
                let cv = self.operand_before(fx, clo, args);
                let cv = self.addressable(fx, cv, clo.ty);
                let vals = self.operands(fx, args);
                let a: Vec<String> = vals
                    .into_iter()
                    .zip(args)
                    .enumerate()
                    .map(|(i, (v, arg))| self.pass(fx, *fid, i, v, arg.ty))
                    .collect();
                let call = self.call_code(*fid, &cv, &a);
                self.call_result(fx, e.ty, call)
            }
            TExprKind::Builtin(Builtin::Len, args) if matches!(args[0].kind, TExprKind::Local(l) if fx.packed_heaps.contains(&l)) =>
            {
                let TExprKind::Local(l) = args[0].kind else {
                    unreachable!()
                };
                Val::b(format!("hp_len_{}(&{})", self.key(args[0].ty), fx.lv(l)))
            }
            TExprKind::Builtin(Builtin::Len, args) if matches!(args[0].kind, TExprKind::Local(l) if fx.narrow.contains(&l)) =>
            {
                let TExprKind::Local(l) = args[0].kind else {
                    unreachable!()
                };
                Val::b(format!("{}.len", local_name(fx.f, l)))
            }
            TExprKind::Builtin(b, args) => self.builtin(fx, *b, args, e.ty, line),
            TExprKind::BuiltinMut(b, place, args) => {
                self.builtin_mut(fx, *b, place, args, e.ty, line)
            }
            TExprKind::Index(base, idx) if matches!(base.kind, TExprKind::Local(l) if fx.narrow.contains(&l)) =>
            {
                let TExprKind::Local(l) = base.kind else {
                    unreachable!()
                };
                let i = self.expr(fx, idx);
                Val::b(format!(
                    "rt_narrow_get(&{}, {}, {line})",
                    local_name(fx.f, l),
                    i.c
                ))
            }
            TExprKind::Index(base, idx) => {
                if let TExprKind::Local(id) = base.kind {
                    let carried = fx
                        .carried
                        .iter()
                        .find(|(l, var, read, ..)| *l == id && offset_of(idx, *var) == Some(*read));
                    if let Some((.., c)) = carried {
                        return Val::b(c.clone());
                    }
                    if fx.guarded.contains(&id) && matches!(self.kind(base.ty), TyKind::List(_)) {
                        let i = self.guarded_index(fx, idx);
                        return Val::b(format!("({})->data[{i}]", fx.lv(id)));
                    }
                }
                let b = self.operand_before(fx, base, std::iter::once(idx.as_ref()));
                let i = self.expr(fx, idx);
                match self.kind(base.ty) {
                    TyKind::List(_) => Val::b(format!(
                        "get_{}({}, {}, {line})",
                        self.key(base.ty),
                        b.c,
                        i.c
                    )),
                    TyKind::Map(..) => Val::b(format!(
                        "get{}_{}({}, {}, {line})",
                        if self.char_key(fx, idx) { "1" } else { "" },
                        self.key(base.ty),
                        b.c,
                        i.c
                    )),
                    _ => self.new_owned(fx, Ty::STR, &format!("str_at({}, {}, {line})", b.c, i.c)),
                }
            }
            TExprKind::Slice(base, lo, hi) => {
                // `xs.sort{key}[:k]`: the sort yields its first k elements itself, in the stable
                // order, without sorting the others (see `sorttop` in templates.rs).
                if let (TExprKind::Builtin(Builtin::SortBy(f), args), Some(k)) = (
                    &base.kind,
                    hi.as_deref().and_then(|h| match h.kind {
                        TExprKind::Int(k) if k >= 0 => i64::try_from(k).ok(),
                        _ => None,
                    }),
                ) {
                    if self.supports_partial_sort(self.fns[*f as usize].ret)
                        && lo
                            .as_deref()
                            .is_none_or(|l| matches!(l.kind, TExprKind::Int(0)))
                    {
                        // Evaluating the input can itself lower a sorted slice.
                        let outer = fx.top_k.replace((args.as_ptr() as usize, k));
                        let v = self.expr(fx, base);
                        fx.top_k = outer;
                        return v;
                    }
                }
                let b =
                    self.operand_before(fx, base, lo.as_deref().into_iter().chain(hi.as_deref()));
                let l = lo
                    .as_deref()
                    .map(|x| self.operand_before(fx, x, hi.as_deref()).c);
                let h = hi.as_deref().map(|x| self.expr(fx, x).c);
                let (hl, hh) = (l.is_some(), h.is_some());
                let (l, h) = (l.as_deref().unwrap_or("0"), h.as_deref().unwrap_or("0"));
                let f = if self.kind(base.ty) == TyKind::Str {
                    "str_slice".to_string()
                } else {
                    format!("slice_{}", self.key(base.ty))
                };
                self.new_owned(fx, e.ty, &format!("{f}({}, {hl}, {l}, {hh}, {h})", b.c))
            }
            TExprKind::If(arms, els) => {
                if self.is_void(e.ty) {
                    self.if_stmt(fx, arms, Some(els), None);
                    return Val::b("");
                }
                let managed = self.managed(e.ty);
                let r = fx.tmp(self.cty(e.ty), e.ty, managed);
                self.if_stmt(fx, arms, Some(els), Some((&r, e.ty)));
                Val {
                    c: r,
                    owned: managed,
                }
            }
            TExprKind::Match(scrut, arms) => {
                if self.is_void(e.ty) {
                    self.match_into(fx, scrut, arms, None);
                    return Val::b("");
                }
                let managed = self.managed(e.ty);
                let r = fx.tmp(self.cty(e.ty), e.ty, managed);
                self.match_into(fx, scrut, arms, Some((&r, e.ty)));
                Val {
                    c: r,
                    owned: managed,
                }
            }
            TExprKind::MakeOk(x) | TExprKind::MakeErr(x) => {
                let (ok, member) = match e.kind {
                    TExprKind::MakeOk(_) => ("true", "v"),
                    _ => ("false", "e"),
                };
                let v = self.expr(fx, x);
                let c = self.cty(e.ty);
                if self.is_void(x.ty) {
                    fx.discard(v);
                    return self.new_owned(fx, e.ty, &format!("(({c}){{.ok = {ok}}})"));
                }
                let t = self.take(fx, v, x.ty);
                self.new_owned(
                    fx,
                    e.ty,
                    &format!("(({c}){{.ok = {ok}, .u.{member} = {t}}})"),
                )
            }
            TExprKind::Recover(inner) => self.recover(fx, inner, e.ty, line, false),
            TExprKind::Try(x) => self.try_expr(fx, x, e.ty, line),
            TExprKind::OrElse(x, fallback) => {
                let v = match &x.kind {
                    // the error is dropped, so the failure need not build its message
                    TExprKind::Recover(inner) => self.recover(fx, inner, x.ty, line, true),
                    _ => self.expr(fx, x),
                };
                let owned = v.owned;
                let r = self.addressable(fx, v, x.ty).c;
                if self.is_void(e.ty) {
                    fx.line(&format!("if (!{r}.ok) {{"));
                    fx.indent += 1;
                    self.branch(fx, fallback, None);
                    fx.indent -= 1;
                    fx.line("}");
                    return Val::b("");
                }
                let managed = self.managed(e.ty);
                let out = fx.tmp(self.cty(e.ty), e.ty, managed);
                fx.line(&format!("if ({r}.ok) {{"));
                fx.indent += 1;
                if managed && owned {
                    // move the success value out; the zeroed result releases nothing
                    fx.line(&format!("{out} = {r}.u.v; memset(&{r}, 0, sizeof {r});"));
                } else if managed {
                    fx.line(&format!("{out} = retain_{}({r}.u.v);", self.key(e.ty)));
                } else {
                    fx.line(&format!("{out} = {r}.u.v;"));
                }
                fx.indent -= 1;
                fx.line("} else {");
                fx.indent += 1;
                self.branch(fx, fallback, Some((&out, e.ty)));
                fx.indent -= 1;
                fx.line("}");
                Val {
                    c: out,
                    owned: managed,
                }
            }
        }
    }

    /// `x?`: on an error, return it from the function (in the program body: report it and exit
    /// with status 1); otherwise the success value, borrowed from the result.
    /// Append the pieces of an interpolated string to the string that `sb` (a C `Str *`) points
    /// to, in order.
    fn interp_into(&mut self, fx: &mut Fx<'a>, sb: &str, parts: &'a [TInterp]) {
        for p in parts {
            match p {
                TInterp::Lit(s) => {
                    fx.line(&format!("sb_add({sb}, \"{}\", {});", c_escape(s), s.len()))
                }
                TInterp::Val(v, None) if self.is_ch(v) => {
                    let c = self.ch_at(fx, v).expect("a character index");
                    fx.line(&format!("rt_ch_add({sb}, {c});"));
                }
                TInterp::Val(v, spec) => {
                    let x = self.expr(fx, v);
                    self.interp_val(fx, sb, v, spec, x);
                }
            }
        }
    }

    /// A new interpolated string whose pieces cannot change anything: evaluate them in order,
    /// reserve the exact length of its literal and string pieces once, then append. Without this
    /// the string grows by half again each time it fills.
    fn interp_presized(&mut self, fx: &mut Fx<'a>, sb: &str, parts: &'a [TInterp]) -> bool {
        let is_text = |g: &Self, v: &TExpr, spec: &Option<String>| {
            spec.is_none() && g.kind(v.ty) == TyKind::Str
        };
        let plain = parts.iter().all(|p| match p {
            TInterp::Lit(_) => true,
            TInterp::Val(v, _) => plain_operand(v),
        });
        let any_text = parts
            .iter()
            .any(|p| matches!(p, TInterp::Val(v, spec) if is_text(self, v, spec)));
        if !plain || !any_text {
            return false;
        }
        let mut held = Vec::new();
        for p in parts {
            if let TInterp::Val(v, _) = p {
                let x = self.expr(fx, v);
                held.push(self.stable(fx, x, v.ty));
            }
        }
        let lits: usize = parts
            .iter()
            .map(|p| match p {
                TInterp::Lit(s) => s.len(),
                TInterp::Val(..) => 0,
            })
            .sum();
        let mut total = format!("INT64_C({lits})");
        let mut it = held.iter();
        for p in parts {
            if let TInterp::Val(v, spec) = p {
                let x = it.next().unwrap();
                if is_text(self, v, spec) {
                    total = format!("rt_len_add({total}, str_bytes({}))", x.c);
                }
            }
        }
        fx.line(&format!("str_reserve({sb}, {total});"));
        let mut it = held.into_iter();
        for p in parts {
            match p {
                TInterp::Lit(s) => {
                    fx.line(&format!("sb_add({sb}, \"{}\", {});", c_escape(s), s.len()))
                }
                TInterp::Val(v, spec) => {
                    let x = it.next().unwrap();
                    self.interp_val(fx, sb, v, spec, x);
                }
            }
        }
        true
    }

    /// Append one interpolated value, `x`, formatted by its spec.
    fn interp_val(&mut self, fx: &mut Fx<'a>, sb: &str, v: &TExpr, spec: &Option<String>, x: Val) {
        match spec {
            None => fx.line(&format!("str_{}({sb}, {});", self.key(v.ty), x.c)),
            Some(spec) => {
                let sp = self.spec(spec);
                match self.kind(v.ty) {
                    TyKind::Int => fx.line(&format!("fmt_int_spec({sb}, {}, &{sp});", x.c)),
                    TyKind::Num(Num::U64) => {
                        fx.line(&format!("fmt_u64_spec({sb}, {}, &{sp});", x.c))
                    }
                    TyKind::Num(Num::F32) => {
                        fx.line(&format!("fmt_float_spec({sb}, (double){}, &{sp});", x.c))
                    }
                    TyKind::Num(_) => {
                        fx.line(&format!("fmt_int_spec({sb}, (int64_t){}, &{sp});", x.c))
                    }
                    TyKind::Float => fx.line(&format!("fmt_float_spec({sb}, {}, &{sp});", x.c)),
                    TyKind::Str => fx.line(&format!("fmt_text_spec({sb}, {}, &{sp});", x.c)),
                    _ => {
                        let t = fx.tmp(self.cty(Ty::STR), Ty::STR, true);
                        fx.line(&format!(
                            "{t} = NULL; str_{}(&{t}, {});",
                            self.key(v.ty),
                            x.c
                        ));
                        fx.line(&format!("fmt_text_spec({sb}, {t}, &{sp});"));
                    }
                }
            }
        }
    }

    fn try_expr(&mut self, fx: &mut Fx<'a>, x: &'a TExpr, ty: Ty, line: usize) -> Val {
        let v = self.expr(fx, x);
        let owned = v.owned;
        let r = self.addressable(fx, v, x.ty).c;
        let (_, et) = self.t.result_parts(x.ty).expect("checked: a result");
        fx.line(&format!("if (RT_UNLIKELY(!{r}.ok)) {{"));
        fx.indent += 1;
        if fx.is_main {
            if self.is_void(et) {
                fx.line(&format!("rt_fail_main(NULL, {line});"));
            } else if self.t.shallow(et) == Ty::STR {
                fx.line(&format!("rt_fail_main({r}.u.e, {line});"));
            } else {
                let msg = fx.tmp_plain("Str".into());
                fx.line(&format!(
                    "{msg} = NULL; str_{}(&{msg}, {r}.u.e); rt_fail_main({msg}, {line});",
                    self.key(et)
                ));
            }
        } else {
            let fret = fx.f.ret;
            let fc = self.cty(fret);
            let out = fx.tmp_plain(fc.clone());
            if self.is_void(et) {
                fx.line(&format!("{out} = (({fc}){{.ok = false}});"));
            } else if owned || !self.managed(et) {
                fx.line(&format!("{out} = (({fc}){{.ok = false, .u.e = {r}.u.e}});"));
                if owned {
                    fx.line(&format!("memset(&{r}, 0, sizeof {r});"));
                }
            } else {
                fx.line(&format!(
                    "{out} = (({fc}){{.ok = false, .u.e = retain_{}({r}.u.e)}});",
                    self.key(et)
                ));
            }
            self.release_all(fx);
            fx.line(&format!("return {out};"));
        }
        fx.indent -= 1;
        fx.line("}");
        if self.is_void(ty) {
            Val::b("")
        } else {
            Val::b(format!("{r}.u.v"))
        }
    }

    /// A builtin call or index that reports bad data as a `T!str` error instead of panicking.
    /// When `quiet`, nothing reads the error, so a failure leaves the result zeroed (an error
    /// with an empty payload) instead of formatting a message; see RT_QUIET in the runtime.
    fn recover(
        &mut self,
        fx: &mut Fx<'a>,
        inner: &'a TExpr,
        rty: Ty,
        line: usize,
        quiet: bool,
    ) -> Val {
        use Builtin as B;
        let okty = inner.ty;
        let r = fx.tmp(self.cty(rty), rty, true);
        let er = fx.tmp_plain("Str".into());
        fx.line(&format!(
            "{er} = {};",
            if quiet { "RT_QUIET" } else { "NULL" }
        ));
        // `call` is a C expression for the value; when `borrowed`, it reads a container slot and
        // is valid only if no error was reported.
        let (call, borrowed) = match &inner.kind {
            TExprKind::Builtin(b, args) => {
                let vals = self.operands(fx, args);
                let a: Vec<String> = vals
                    .into_iter()
                    .zip(args)
                    .map(|(v, arg)| self.stable(fx, v, arg.ty).c)
                    .collect();
                let call = match (b, self.kind(args[0].ty)) {
                    (B::ToInt, TyKind::Str) => {
                        format!("rt_parse_int_base_e({}, 10, {line}, &{er})", a[0])
                    }
                    (B::ToInt, TyKind::Float) => {
                        format!("rt_f2i_e(trunc({}), {line}, &{er})", a[0])
                    }
                    (B::ToInt, _) => format!("((int64_t){})", a[0]),
                    (B::ParseIntBase, _) => {
                        format!("rt_parse_int_base_e({}, {}, {line}, &{er})", a[0], a[1])
                    }
                    (B::ToFloatB, TyKind::Str) => {
                        format!("rt_parse_float_e({}, {line}, &{er})", a[0])
                    }
                    (B::ToFloatB, _) => format!("((double){})", a[0]),
                    (B::ReadFile, _) => format!("rt_read_file_e({}, {line}, &{er})", a[0]),
                    (B::WriteFile, _) => {
                        format!("rt_write_file_e({}, {}, {line}, &{er})", a[0], a[1])
                    }
                    _ => unreachable!("checked: a recoverable builtin"),
                };
                (call, false)
            }
            TExprKind::Convert(x, base) => {
                let v = self.operand_before(fx, x, base.as_deref());
                let v = self.stable(fx, v, x.ty).c;
                let b = base.as_ref().map(|b| self.expr(fx, b).c);
                let er = format!("&{er}");
                (
                    self.conv_code(x.ty, okty, &v, b.as_deref(), line, &er),
                    false,
                )
            }
            TExprKind::Index(base, idx) => {
                let b = self.operand_before(fx, base, std::slice::from_ref(&**idx));
                let b = self.stable(fx, b, base.ty).c;
                let i = self.expr(fx, idx);
                let i = self.stable(fx, i, idx.ty).c;
                let k = self.key(base.ty);
                match self.kind(base.ty) {
                    TyKind::List(_) => {
                        let j = fx.tmp_plain("int64_t".into());
                        fx.line(&format!(
                            "{j} = rt_index_e({i}, len_{k}({b}), {line}, &{er});"
                        ));
                        (format!("{b}->data[{j}]"), true)
                    }
                    TyKind::Map(kt, _) => {
                        let f = fx.tmp_plain("int64_t".into());
                        let kk = self.key(kt);
                        let missing = if quiet {
                            format!("{er} = RT_QUIET_FAILED;")
                        } else {
                            format!("sb_adds(&{er}, \"key not found: \"); repr_{kk}(&{er}, {i});")
                        };
                        fx.line(&format!(
                            "{f} = find_{k}({b}, {i}, hash_{kk}({i})); if ({f} < 0) {{ {missing} }}"
                        ));
                        (format!("{b}->e[{f}].v"), true)
                    }
                    _ => (format!("str_at_e({b}, {i}, {line}, &{er})"), false),
                }
            }
            _ => unreachable!("checked: a recoverable expression"),
        };
        // `r` starts zeroed; on success set it, on failure store the message unless quiet
        let (failed, on_fail) = if quiet {
            (format!("{er} != RT_QUIET"), String::new())
        } else {
            (er.clone(), format!("{r}.u.e = {er};"))
        };
        if self.is_void(okty) {
            fx.line(&format!("{call};"));
            fx.line(&format!(
                "if ({failed}) {{ {on_fail} }} else {r}.ok = true;"
            ));
        } else if borrowed {
            let val = if self.managed(okty) {
                format!("retain_{}({call})", self.key(okty))
            } else {
                call
            };
            fx.line(&format!(
                "if ({failed}) {{ {on_fail} }} else {{ {r}.ok = true; {r}.u.v = {val}; }}"
            ));
        } else {
            let v = fx.tmp_plain(self.cty(okty));
            fx.line(&format!("{v} = {call};"));
            fx.line(&format!(
                "if ({failed}) {{ {on_fail} }} else {{ {r}.ok = true; {r}.u.v = {v}; }}"
            ));
        }
        Val { c: r, owned: true }
    }

    /// Evaluate operands left to right. A borrowed operand is copied to an owned temporary when a
    /// later operand mutates a container, so it cannot be freed before use.
    fn operands(&mut self, fx: &mut Fx<'a>, items: &'a [TExpr]) -> Vec<Val> {
        let tail = OperandTail::of(items);
        items
            .iter()
            .enumerate()
            .map(|(i, it)| self.operand_with_tail(fx, it, tail.after(i)))
            .collect()
    }

    fn operand_before<'e>(
        &mut self,
        fx: &mut Fx<'a>,
        it: &'a TExpr,
        rest: impl IntoIterator<Item = &'e TExpr>,
    ) -> Val {
        let mut must_sequence = false;
        for e in rest {
            if contains_mutation(e) {
                return self.operand_with_tail(fx, it, (true, true));
            }
            must_sequence |= !is_pure(e);
        }
        self.operand_with_tail(fx, it, (false, must_sequence))
    }

    fn operand_with_tail(
        &mut self,
        fx: &mut Fx<'a>,
        it: &'a TExpr,
        (mutates, must_sequence): (bool, bool),
    ) -> Val {
        if mutates && !self.is_void(it.ty) {
            return self.held_expr(fx, it);
        }
        let v = self.expr(fx, it);
        if !self.is_void(it.ty) && must_sequence {
            // A deferred C expression can trap even when it has no other side effects.
            // Evaluate it before the next operand's calls or checks.
            self.stable(fx, v, it.ty)
        } else {
            v
        }
    }

    fn call_result(&mut self, fx: &mut Fx<'a>, ty: Ty, call: String) -> Val {
        if self.is_void(ty) {
            fx.line(&format!("{call};"));
            return Val::b("");
        }
        if self.managed(ty) {
            return self.new_owned(fx, ty, &call);
        }
        let t = fx.tmp_plain(self.cty(ty));
        fx.line(&format!("{t} = {call};"));
        Val::b(t)
    }

    fn addressable(&mut self, fx: &mut Fx<'a>, v: Val, ty: Ty) -> Val {
        if v.owned || is_simple(&v.c) || v.c.starts_with("env->") {
            return v;
        }
        let t = fx.tmp_plain(self.cty(ty));
        fx.line(&format!("{t} = {};", v.c));
        Val::b(t)
    }

    /// Call lambda/function instance `fid` with closure value `clo` (an lvalue) and arguments.
    fn call_code(&self, fid: FnId, clo: &Val, args: &[String]) -> String {
        let f = &self.fns[fid as usize];
        let mut a = Vec::new();
        if f.env.is_some() {
            a.push(format!("&{}", clo.c));
        }
        a.extend(args.iter().cloned());
        format!("{}({})", f.name, a.join(", "))
    }

    /// Recognize an immediately consumed `xs == xs.rev` with reflexive element equality.
    fn eq_rev_condition(&mut self, fx: &Fx<'a>, cond: &TExpr) -> Option<Val> {
        if let Some(v) = fx.filtered_equality(cond) {
            return Some(v);
        }
        let TExprKind::Binary(BinOp::Eq, a, b) = &cond.kind else {
            return None;
        };
        let (TExprKind::Local(lhs), TExprKind::Builtin(Builtin::Rev, args)) = (&a.kind, &b.kind)
        else {
            return None;
        };
        let [TExpr {
            kind: TExprKind::Local(rhs),
            ..
        }] = args.as_slice()
        else {
            return None;
        };
        let TyKind::List(elem) = self.kind(a.ty) else {
            return None;
        };
        // Keep inout parameters on the normal path: their locals name places, not values.
        if lhs != rhs
            || fx.inout.contains(lhs)
            || !matches!(self.kind(elem), TyKind::Str | TyKind::Int | TyKind::Bool)
        {
            return None;
        }
        self.ensure_eq_rev(a.ty);
        let local = local_name(fx.f, *lhs);
        Some(Val::b(format!("eq_rev_{}({local})", self.key(a.ty))))
    }

    /// `s[i]` on a string, for an operation that reads only the character: an `RtCh` (see the
    /// runtime), made where `str_at` would have run, after the same operands in the same order.
    fn ch_at(&mut self, fx: &mut Fx<'a>, e: &'a TExpr) -> Option<String> {
        let TExprKind::Index(base, idx) = &e.kind else {
            return None;
        };
        if self.kind(base.ty) != TyKind::Str {
            return None;
        }
        // In a guarded loop the string is ASCII and the index within it: the byte itself.
        if let TExprKind::Local(id) = base.kind {
            if fx.guarded.contains(&id) {
                let i = self.guarded_index(fx, idx);
                let t = fx.tmp_plain("RtCh".into());
                let s = fx.lv(id);
                fx.line(&format!(
                    "{t} = (RtCh){{(unsigned char)({s})->data[{i}], NULL}};"
                ));
                return Some(t);
            }
        }
        let line = self.line(e.span);
        let b = self.operand_before(fx, base, std::iter::once(idx.as_ref()));
        let i = self.expr(fx, idx);
        let t = fx.tmp_plain("RtCh".into());
        fx.line(&format!("{t} = rt_ch_at({}, {}, {line});", b.c, i.c));
        Some(t)
    }

    /// A text key the compiler sees is one character: a lookup by it may use the map's table of
    /// one-byte keys. (Only a hint: the lookup checks the key itself.)
    fn char_key(&self, fx: &Fx<'a>, e: &TExpr) -> bool {
        self.kind(e.ty) == TyKind::Str
            && match &e.kind {
                TExprKind::Index(s, _) => self.kind(s.ty) == TyKind::Str,
                TExprKind::Local(l) => fx.char_locals.contains(l),
                TExprKind::Str(lit) => lit.len() == 1,
                _ => false,
            }
    }

    fn is_ch(&self, e: &TExpr) -> bool {
        matches!(&e.kind, TExprKind::Index(s, _) if self.kind(s.ty) == TyKind::Str)
    }

    /// `s[i]==t[j]`, `s[i]=="x"`, `x!=s[i]` and `s[i] in "..."` on strings: the character is
    /// compared without making a string of it. A character made for the first operand is
    /// released by the comparison, so the second must be unable to leave the statement except
    /// by stopping the program.
    fn char_binary(
        &mut self,
        fx: &mut Fx<'a>,
        op: BinOp,
        a: &'a TExpr,
        b: &'a TExpr,
    ) -> Option<Val> {
        use BinOp::*;
        let test = match op {
            In | NotIn => {
                let TExprKind::Str(lit) = &b.kind else {
                    return None;
                };
                if !self.is_ch(a) || lit.len() > 32 {
                    return None;
                }
                let c = self.ch_at(fx, a)?;
                let hay = self.expr(fx, b).c;
                match ascii_masks(lit) {
                    Some((lo, hi)) => format!("rt_ch_in_mask({c}, {hay}, {lo}, {hi})"),
                    None => format!(
                        "rt_ch_in_lit({c}, {hay}, \"{}\", {})",
                        c_escape(lit),
                        lit.len()
                    ),
                }
            }
            Eq | Ne if self.is_ch(a) => {
                if !plain_operand(b) {
                    return None;
                }
                let x = self.ch_at(fx, a)?;
                if self.is_ch(b) {
                    let y = self.ch_at(fx, b)?;
                    format!("rt_ch_eq({x}, {y})")
                } else {
                    self.ch_eq_str(fx, &x, b)
                }
            }
            Eq | Ne if self.is_ch(b) => {
                let y = self.operand_before(fx, a, std::slice::from_ref(b)).c;
                let x = self.ch_at(fx, b)?;
                format!("rt_ch_eq_str({x}, {y})")
            }
            _ => return None,
        };
        let t = fx.tmp_plain("bool".into());
        let not = if matches!(op, Ne | NotIn) { "!" } else { "" };
        fx.line(&format!("{t} = {not}{test};"));
        Some(Val::b(t))
    }

    /// The character `c` equals the string `e`: a byte comparison for a one-byte ASCII literal.
    fn ch_eq_str(&mut self, fx: &mut Fx<'a>, c: &str, e: &'a TExpr) -> String {
        let y = self.expr(fx, e).c;
        match &e.kind {
            TExprKind::Str(lit) if lit.len() == 1 && lit.as_bytes()[0] < 0x80 => {
                format!("rt_ch_eq_byte({c}, {}, {y})", lit.as_bytes()[0])
            }
            _ => format!("rt_ch_eq_str({c}, {y})"),
        }
    }

    /// A character test or `ord` of `s[i]` on a string, made on the character's byte.
    fn char_builtin(
        &mut self,
        fx: &mut Fx<'a>,
        b: Builtin,
        args: &'a [TExpr],
        line: usize,
    ) -> Option<Val> {
        use Builtin as B;
        let (f, ty) = match b {
            B::IsDigit => ("rt_ch_isdigit", "bool"),
            B::IsAlpha => ("rt_ch_isalpha", "bool"),
            B::IsAlnum => ("rt_ch_isalnum", "bool"),
            B::IsSpace => ("rt_ch_isspace", "bool"),
            B::IsUpper => ("rt_ch_isupper", "bool"),
            B::IsLower => ("rt_ch_islower", "bool"),
            B::Ord => ("rt_ch_ord", "int64_t"),
            _ => return None,
        };
        let [arg] = args else {
            return None;
        };
        let c = self.ch_at(fx, arg)?;
        let t = fx.tmp_plain(ty.into());
        if matches!(b, B::Ord) {
            fx.line(&format!("{t} = {f}({c}, {line});"));
        } else {
            fx.line(&format!("{t} = {f}({c});"));
        }
        Some(Val::b(t))
    }

    /// A tuple literal whose parts are borrowed, in a plain temporary: evaluated here, in order,
    /// and valid until the parts' own temporaries are released at the end of the scope.
    fn borrowed_tuple(&mut self, fx: &mut Fx<'a>, e: &'a TExpr) -> Val {
        let TExprKind::Tuple(items) = &e.kind else {
            unreachable!("a tuple literal")
        };
        let parts: Vec<String> = self.operands(fx, items).into_iter().map(|v| v.c).collect();
        let t = fx.tmp_plain(self.cty(e.ty));
        fx.line(&format!(
            "{t} = (({}){{{}}});",
            self.cty(e.ty),
            parts.join(", ")
        ));
        Val::b(t)
    }

    fn binary(
        &mut self,
        fx: &mut Fx<'a>,
        op: BinOp,
        a: &'a TExpr,
        b: &'a TExpr,
        ty: Ty,
        line: usize,
    ) -> Val {
        use BinOp::*;
        if !fx.split_vars.is_empty() {
            if let Some(v) = self.split_span_eq(fx, op, a, b) {
                return v;
            }
        }
        if self.kind(a.ty) == TyKind::Str {
            if let Some(v) = self.char_binary(fx, op, a, b) {
                return v;
            }
        }
        let unsigned_shift =
            matches!(op, Shl | Shr | WShl) && self.kind(b.ty) == TyKind::Num(Num::U64);
        // A tuple built only to be compared (`(-v,n)<best`) borrows its parts: it is read once and
        // dropped, so its strings and lists need no counts. The left one only when the right
        // operand cannot change a variable the borrowed parts come from.
        let compared = matches!(op, Eq | Ne | Lt | Gt | Le | Ge);
        let borrowed = |e: &TExpr| compared && matches!(e.kind, TExprKind::Tuple(_));
        if borrowed(a) && !contains_mutation(b) || borrowed(b) {
            let x = if borrowed(a) && !contains_mutation(b) {
                self.borrowed_tuple(fx, a)
            } else {
                let v = self.operand_before(fx, a, std::slice::from_ref(b));
                self.stable(fx, v, a.ty)
            };
            let y = if borrowed(b) {
                self.borrowed_tuple(fx, b)
            } else {
                self.expr(fx, b)
            };
            let ak = self.key(a.ty);
            return Val::b(match op {
                Eq => format!("eq_{ak}({}, {})", x.c, y.c),
                Ne => format!("(!eq_{ak}({}, {}))", x.c, y.c),
                _ => format!("(cmp_{ak}({}, {}) {} 0)", x.c, y.c, op.symbol()),
            });
        }
        // A string against a one-byte ASCII literal: one length and one byte compared.
        if matches!(op, Eq | Ne) && self.kind(a.ty) == TyKind::Str {
            let byte = |e: &TExpr| match &e.kind {
                TExprKind::Str(l) if l.len() == 1 && l.as_bytes()[0] < 0x80 => {
                    Some(l.as_bytes()[0])
                }
                _ => None,
            };
            if let Some(c) = byte(b) {
                let x = self.expr(fx, a).c;
                let not = if op == Ne { "!" } else { "" };
                return Val::b(format!("{not}rt_str_is_byte({x}, {c})"));
            }
            if let Some(c) = byte(a) {
                let y = self.expr(fx, b).c;
                let not = if op == Ne { "!" } else { "" };
                return Val::b(format!("{not}rt_str_is_byte({y}, {c})"));
            }
        }
        let x = self.operand_before(fx, a, std::slice::from_ref(b));
        // The generated unsigned-count check can trap: evaluate a deferred left operand first.
        let x = if unsigned_shift {
            self.stable(fx, x, a.ty)
        } else {
            x
        }
        .c;
        let y = self.expr(fx, b);
        let y = if unsigned_shift {
            let bits = self.t.num_info(a.ty).expect("integer shift operand").bits;
            format!(
                "rt_shift_count_u64({}, {bits}, {}, {line})",
                y.c,
                op == WShl
            )
        } else {
            y.c
        };
        let at = self.kind(a.ty);
        let ak = self.key(a.ty);
        match op {
            In | NotIn => {
                let test = match (self.kind(b.ty), &b.kind) {
                    (TyKind::Str, TExprKind::Str(lit)) if lit.len() <= 32 => match ascii_masks(lit)
                    {
                        Some((lo, hi)) => format!("rt_in_mask({x}, {y}, {lo}, {hi})"),
                        None => {
                            format!("rt_in_lit({x}, {y}, \"{}\", {})", c_escape(lit), lit.len())
                        }
                    },
                    (TyKind::Str, _) => format!("str_contains({y}, {x})"),
                    (TyKind::List(_), _) => format!("contains_{}({y}, {x})", self.key(b.ty)),
                    _ if self.char_key(fx, a) => format!("has1_{}({y}, {x})", self.key(b.ty)),
                    _ => format!("has_{}({y}, {x})", self.key(b.ty)),
                };
                Val::b(if op == In { test } else { format!("(!{test})") })
            }
            Eq | Ne => {
                let eq = match at {
                    TyKind::Int | TyKind::Float | TyKind::Num(_) | TyKind::Bool => {
                        format!("({x} == {y})")
                    }
                    _ => format!("eq_{ak}({x}, {y})"),
                };
                Val::b(if op == Eq { eq } else { format!("(!{eq})") })
            }
            Lt | Gt | Le | Ge => {
                let sym = op.symbol();
                Val::b(match at {
                    TyKind::Int | TyKind::Float | TyKind::Num(_) | TyKind::Bool => {
                        format!("({x} {sym} {y})")
                    }
                    _ => format!("(cmp_{ak}({x}, {y}) {sym} 0)"),
                })
            }
            BitAnd | BitOr | BitXor if matches!(at, TyKind::Num(_)) => {
                Val::b(format!("(({})({x} {} {y}))", self.cty(a.ty), op.symbol()))
            }
            Shl | Shr | WShl | WAdd | WSub | WMul if matches!(at, TyKind::Num(_)) => {
                let k = self.key(a.ty);
                Val::b(match op {
                    Shl => format!("rt_shl_{k}({x}, (int64_t){y}, {line})"),
                    Shr => format!("rt_shr_{k}({x}, (int64_t){y}, {line})"),
                    WShl => format!("rt_shlw_{k}({x}, (int64_t){y}, {line})"),
                    WAdd => format!("rt_wadd_{k}({x}, {y})"),
                    WSub => format!("rt_wsub_{k}({x}, {y})"),
                    _ => format!("rt_wmul_{k}({x}, {y})"),
                })
            }
            BitAnd => Val::b(format!("({x} & {y})")),
            BitOr => Val::b(format!("({x} | {y})")),
            BitXor => Val::b(format!("({x} ^ {y})")),
            Shl => Val::b(format!("rt_shl({x}, (int64_t){y}, {line})")),
            Shr => Val::b(format!("rt_shr({x}, (int64_t){y}, {line})")),
            WAdd => Val::b(format!("((int64_t)((uint64_t)({x}) + (uint64_t)({y})))")),
            WSub => Val::b(format!("((int64_t)((uint64_t)({x}) - (uint64_t)({y})))")),
            WMul => Val::b(format!("((int64_t)((uint64_t)({x}) * (uint64_t)({y})))")),
            WShl => Val::b(format!("rt_shl_wrap({x}, (int64_t){y}, {line})")),
            And | Or => unreachable!(),
            Add | Sub | Mul | Div | FloorDiv | Mod | Pow => match (at, self.kind(ty)) {
                // Both orders of sequence repetition evaluate in source order; only the runtime
                // helper's arguments are normalized.
                (TyKind::Int, TyKind::Str) => {
                    self.new_owned(fx, ty, &format!("str_repeat({y}, {x}, {line})"))
                }
                (TyKind::Int, TyKind::List(_)) => self.new_owned(
                    fx,
                    ty,
                    &format!("repeat_{}({y}, {x}, {line})", self.key(ty)),
                ),
                (TyKind::Int, _) => Val::b(match op {
                    Add => format!("rt_add({x}, {y}, {line})"),
                    Sub => format!("rt_sub({x}, {y}, {line})"),
                    Mul => format!("rt_mul({x}, {y}, {line})"),
                    FloorDiv => format!("rt_floordiv({x}, {y}, {line})"),
                    Mod => format!("rt_mod({x}, {y}, {line})"),
                    Pow => format!("rt_pow({x}, {y}, {line})"),
                    _ => unreachable!("int / is converted to float by the checker"),
                }),
                (TyKind::Float, _) => Val::b(match op {
                    Add => format!("({x} + {y})"),
                    Sub => format!("({x} - {y})"),
                    Mul => format!("({x} * {y})"),
                    Div => format!("rt_fdiv({x}, {y}, {line})"),
                    FloorDiv => format!("rt_ffloordiv({x}, {y}, {line})"),
                    Mod => format!("rt_fmod({x}, {y}, {line})"),
                    _ => format!("pow({x}, {y})"),
                }),
                (TyKind::Num(Num::F32), _) => Val::b(match op {
                    Add => format!("({x} + {y})"),
                    Sub => format!("({x} - {y})"),
                    Mul => format!("({x} * {y})"),
                    Div => format!("rt_fdiv_f32({x}, {y}, {line})"),
                    FloorDiv => format!("rt_ffloordiv_f32({x}, {y}, {line})"),
                    Mod => format!("rt_fmod_f32({x}, {y}, {line})"),
                    _ => format!("((float)pow({x}, {y}))"),
                }),
                (TyKind::Num(k), _) => {
                    let f = match op {
                        Add => "add",
                        Sub => "sub",
                        Mul => "mul",
                        FloorDiv => "floordiv",
                        Mod => "mod",
                        Pow => "pow",
                        _ => unreachable!("integer / is converted to float by the checker"),
                    };
                    Val::b(format!("rt_{f}_{}({x}, {y}, {line})", k.name()))
                }
                (TyKind::Str, _) => match op {
                    Add => self.new_owned(fx, ty, &format!("str_concat({x}, {y})")),
                    _ => self.new_owned(fx, ty, &format!("str_repeat({x}, {y}, {line})")),
                },
                (TyKind::List(_), _) => match op {
                    Add => self.new_owned(fx, ty, &format!("concat_{ak}({x}, {y})")),
                    _ => self.new_owned(fx, ty, &format!("repeat_{ak}({x}, {y}, {line})")),
                },
                _ => unreachable!("checked arithmetic types"),
            },
        }
    }

    // ============================================================ match

    fn match_into(
        &mut self,
        fx: &mut Fx<'a>,
        scrut: &'a TExpr,
        arms: &'a [TArm],
        result: Option<(&str, Ty)>,
    ) {
        let v = self.expr(fx, scrut);
        let rebinds = !v.owned && rebinds_scrutinee(scrut, arms);
        let s = if v.owned || is_simple(&v.c) && !rebinds {
            v.c
        } else if rebinds && self.managed(scrut.ty) {
            // A pattern stores into a variable that the matched value is read from (`match t:`
            // with an arm `Node(t,v,_)`). Storing releases what the variable held, so the match
            // keeps a reference of its own: the names after `t` still bind parts of the old value.
            let t = fx.tmp(self.cty(scrut.ty), scrut.ty, true);
            fx.line(&format!("{t} = retain_{}({});", self.key(scrut.ty), v.c));
            t
        } else {
            let t = fx.tmp_plain(self.cty(scrut.ty));
            fx.line(&format!("{t} = {};", v.c));
            t
        };
        if let Some(cases) = self.switch_cases(scrut.ty, arms) {
            self.match_switch(fx, &s, scrut.ty, arms, cases, result);
            return;
        }
        let mut closes = 0;
        for arm in arms {
            let test = self.pat_test(&arm.pat, &s, scrut.ty);
            fx.line(&format!("if ({test}) {{"));
            fx.indent += 1;
            self.pat_bind(fx, &arm.pat, &s, scrut.ty);
            self.branch(fx, &arm.body, result);
            fx.indent -= 1;
            fx.line("} else {");
            fx.indent += 1;
            closes += 1;
        }
        fx.line("__builtin_unreachable();");
        for _ in 0..closes {
            fx.indent -= 1;
            fx.line("}");
        }
    }

    /// A match on an integer whose arms are literals or alternatives of literals, ending with a
    /// catch-all (`_` or a name), and with at least three distinct values: each arm's values not
    /// claimed by an earlier arm (an arm left without any never runs), and None for the catch-all,
    /// after which no arm runs. None when the match is not of that form.
    fn switch_cases(&self, ty: Ty, arms: &[TArm]) -> Option<Vec<Option<Vec<i128>>>> {
        if !matches!(self.kind(ty), TyKind::Int)
            && !matches!(self.kind(ty), TyKind::Num(n) if n != Num::F32)
        {
            return None;
        }
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for arm in arms {
            let values = match &arm.pat {
                TPat::Int(n) => vec![*n],
                TPat::Or(ps) => ps
                    .iter()
                    .map(|p| match p {
                        TPat::Int(n) => Some(*n),
                        _ => None,
                    })
                    .collect::<Option<Vec<i128>>>()?,
                TPat::Wild | TPat::Bind(_) => {
                    out.push(None);
                    break;
                }
                _ => return None,
            };
            out.push(Some(
                values.into_iter().filter(|v| seen.insert(*v)).collect(),
            ));
        }
        (seen.len() >= 3 && matches!(out.last(), Some(None))).then_some(out)
    }

    /// An integer match as a C `switch`, which the C compiler can turn into a jump table. A
    /// `break` of the enclosing loop from an arm jumps past the switch to a C `break`.
    fn match_switch(
        &mut self,
        fx: &mut Fx<'a>,
        s: &str,
        ty: Ty,
        arms: &'a [TArm],
        cases: Vec<Option<Vec<i128>>>,
        result: Option<(&str, Ty)>,
    ) {
        fx.labels += 1;
        let label = format!("brk{}", fx.labels);
        fx.switches.push((fx.loops.len(), label, false));
        fx.line(&format!("switch ({s}) {{"));
        for (arm, values) in arms.iter().zip(cases) {
            match values {
                Some(vs) if vs.is_empty() => continue,
                Some(vs) => {
                    for v in vs {
                        let c = self.int_lit(v, ty);
                        fx.line(&format!("case {c}:"));
                    }
                }
                None => fx.line("default:"),
            }
            fx.line("{");
            fx.indent += 1;
            self.pat_bind(fx, &arm.pat, s, ty);
            self.branch(fx, &arm.body, result);
            fx.line("break;");
            fx.indent -= 1;
            fx.line("}");
        }
        fx.line("}");
        let (_, label, used) = fx.switches.pop().expect("pushed above");
        if used {
            fx.line(&format!("if (0) {{ {label}: break; }}"));
        }
    }

    fn pat_test(&mut self, p: &TPat, path: &str, ty: Ty) -> String {
        match p {
            TPat::Wild | TPat::Bind(_) => "1".into(),
            TPat::Int(n) => format!("({path} == {})", self.int_lit(*n, ty)),
            TPat::Bool(b) => format!("({path} == {b})"),
            TPat::Str(s) if s.len() == 1 && s.as_bytes()[0] < 0x80 => {
                format!("rt_str_is_byte({path}, {})", s.as_bytes()[0])
            }
            TPat::Str(s) => {
                let l = self.lit(s);
                format!("str_eq({path}, {l})")
            }
            TPat::Tuple(items) => {
                let TyKind::Tuple(tys) = self.kind(ty) else {
                    unreachable!()
                };
                let parts: Vec<String> = items
                    .iter()
                    .zip(tys)
                    .enumerate()
                    .map(|(i, (p, t))| self.pat_test(p, &format!("{path}.f{i}"), t))
                    .collect();
                format!("({})", parts.join(" && "))
            }
            TPat::List(items) => {
                let e = self.elem(ty);
                let mut parts = vec![format!("len_{}({path}) == {}", self.key(ty), items.len())];
                for (i, sp) in items.iter().enumerate() {
                    let t = self.pat_test(sp, &format!("{path}->data[{i}]"), e);
                    if t != "1" {
                        parts.push(t);
                    }
                }
                format!("({})", parts.join(" && "))
            }
            TPat::Variant(idx, subs) => {
                let TyKind::Enum(eid) = self.kind(ty) else {
                    unreachable!()
                };
                let fields: Vec<Ty> = self.t.enums[eid as usize].variants[*idx as usize]
                    .fields
                    .iter()
                    .map(|f| f.1)
                    .collect();
                let mut parts = vec![format!("{path}.tag == {idx}")];
                for (i, (sp, ft)) in subs.iter().zip(fields).enumerate() {
                    let t = self.pat_test(sp, &format!("{path}.box->u.v{idx}.f{i}"), ft);
                    if t != "1" {
                        parts.push(t);
                    }
                }
                format!("({})", parts.join(" && "))
            }
            TPat::Or(alts) => {
                let parts: Vec<String> = alts.iter().map(|a| self.pat_test(a, path, ty)).collect();
                format!("({})", parts.join(" || "))
            }
            TPat::Ok(sub) | TPat::Err(sub) => {
                let (o, e) = self.t.result_parts(ty).expect("checked: a result");
                let (tag, member, pt) = match p {
                    TPat::Ok(_) => ("", "v", o),
                    _ => ("!", "e", e),
                };
                let t = if self.is_void(pt) {
                    "1".to_string()
                } else {
                    self.pat_test(sub, &format!("{path}.u.{member}"), pt)
                };
                if t == "1" {
                    format!("({tag}{path}.ok)")
                } else {
                    format!("({tag}{path}.ok && {t})")
                }
            }
        }
    }

    fn pat_bind(&mut self, fx: &mut Fx<'a>, p: &TPat, path: &str, ty: Ty) {
        match p {
            TPat::Bind(l) => self.assign_local(fx, *l, path, ty),
            TPat::List(items) => {
                let e = self.elem(ty);
                for (i, sp) in items.iter().enumerate() {
                    self.pat_bind(fx, sp, &format!("{path}->data[{i}]"), e);
                }
            }
            TPat::Tuple(items) => {
                let TyKind::Tuple(tys) = self.kind(ty) else {
                    unreachable!()
                };
                for (i, (p, t)) in items.iter().zip(tys).enumerate() {
                    self.pat_bind(fx, p, &format!("{path}.f{i}"), t);
                }
            }
            TPat::Variant(idx, subs) => {
                let TyKind::Enum(eid) = self.kind(ty) else {
                    unreachable!()
                };
                let fields: Vec<Ty> = self.t.enums[eid as usize].variants[*idx as usize]
                    .fields
                    .iter()
                    .map(|f| f.1)
                    .collect();
                for (i, (sp, ft)) in subs.iter().zip(fields).enumerate() {
                    self.pat_bind(fx, sp, &format!("{path}.box->u.v{idx}.f{i}"), ft);
                }
            }
            TPat::Ok(sub) | TPat::Err(sub) => {
                let (o, e) = self.t.result_parts(ty).expect("checked: a result");
                let (member, pt) = match p {
                    TPat::Ok(_) => ("v", o),
                    _ => ("e", e),
                };
                if !self.is_void(pt) {
                    self.pat_bind(fx, sub, &format!("{path}.u.{member}"), pt);
                }
            }
            _ => {}
        }
    }

    // ============================================================ builtins

    fn elem(&self, list: Ty) -> Ty {
        match self.kind(list) {
            TyKind::List(e) | TyKind::Set(e) => e,
            _ => unreachable!("expected a list"),
        }
    }

    /// The line of `int(_)` when a lambda is just that, in its panicking form: a map over pieces
    /// then reads each piece in place (`rt_next_ws_int`).
    fn parses_int(&self, f: FnId) -> Option<usize> {
        let lf = &self.fns[f as usize];
        let [p] = lf.params.as_slice() else {
            return None;
        };
        let v = lf
            .body
            .value
            .as_deref()
            .filter(|_| lf.body.stmts.is_empty())?;
        // `int(x)` is ToInt; v1's conversion is Convert: both read a string as int() does
        let x = match &v.kind {
            TExprKind::Builtin(Builtin::ToInt, a) if a.len() == 1 => &a[0],
            TExprKind::Convert(x, None) => x,
            _ => return None,
        };
        (matches!(x.kind, TExprKind::Local(l) if l == *p)
            && self.kind(x.ty) == TyKind::Str
            && self.kind(v.ty) == TyKind::Int)
            .then(|| self.line(v.span))
    }

    /// The number of items in a sequence, as a C expression.
    fn seq_len(&self, seq: &Seq) -> String {
        match seq {
            Seq::List(c, ty) | Seq::ListRev(c, ty) => format!("len_{}({c})", self.key(*ty)),
            Seq::Slice { lo, hi, .. } => format!("({hi} - {lo})"),
            Seq::Range { lo, hi, step } => format!("rt_range_len({lo}, {hi}, {step})"),
            Seq::Pieces { .. } => {
                unreachable!("pieces are walked only by builtins that need no length")
            }
        }
    }

    /// Emit `for (...) {` over a sequence; returns (index var, element expression).
    fn open_seq(&mut self, fx: &mut Fx<'a>, seq: &Seq) -> (String, String) {
        let i = fx.tmp_plain("int64_t".into());
        let el = match seq {
            Seq::List(c, ty) => {
                fx.line(&format!(
                    "for ({i} = 0; {i} < len_{}({c}); {i}++) {{",
                    self.key(*ty)
                ));
                format!("{c}->data[{i}]")
            }
            Seq::ListRev(c, ty) => {
                let k = self.key(*ty);
                fx.line(&format!("for ({i} = 0; {i} < len_{k}({c}); {i}++) {{"));
                format!("{c}->data[len_{k}({c}) - 1 - {i}]")
            }
            Seq::Slice { list, lo, hi } => {
                fx.line(&format!("for ({i} = 0; {i} < {hi} - {lo}; {i}++) {{"));
                format!("{list}->data[{lo} + {i}]")
            }
            Seq::Range { lo, hi, step } => {
                let v = fx.tmp_plain("int64_t".into());
                let more = match step.parse::<i64>() {
                    Ok(s) if s > 0 => format!("{v} < {hi}"),
                    Ok(_) => format!("{v} > {hi}"),
                    Err(_) => format!("({step} > 0 ? {v} < {hi} : {v} > {hi})"),
                };
                fx.line(&format!(
                    "for ({i} = 0, {v} = {lo}; {more}; {i}++, rt_range_next(&{v}, {step}, {hi})) {{"
                ));
                v
            }
            Seq::Pieces { kind, src, sep } => {
                let pos = fx.tmp_plain("int64_t".into());
                fx.line(&format!("{pos} = 0;"));
                fx.line(&format!("for ({i} = 0; ; {i}++) {{"));
                fx.indent += 1;
                fx.frames.push(vec![]);
                // The piece belongs to this iteration's frame, which releases it at the end of
                // the iteration and before any `break` a builtin emits.
                let el = fx.tmp(self.cty(Ty::STR), Ty::STR, true);
                let sep = sep.as_ref().map_or(String::new(), |s| format!("{s}, "));
                fx.line(&format!(
                    "if (!str_next_{kind}({src}, {sep}&{pos}, &{el})) break;"
                ));
                return (i, el);
            }
        };
        fx.indent += 1;
        fx.frames.push(vec![]);
        (i, el)
    }

    /// Hold the string (and separator) of `s.lines`-like pieces for a walk: the walk reads them
    /// after later code may have changed the variables they came from. An empty separator stops
    /// the program here, where building the list would have.
    fn open_pieces(
        &mut self,
        fx: &mut Fx<'a>,
        kind: &'static str,
        s: &'a TExpr,
        sep: Option<&'a TExpr>,
        line: usize,
    ) -> Seq {
        let src = self.owned_tmp(fx, s);
        if let Some(c) = sep.and_then(byte_literal) {
            return Seq::Pieces {
                kind: "byte",
                src,
                sep: Some(c),
            };
        }
        let sep = sep.map(|x| {
            let v = self.owned_tmp(fx, x);
            fx.line(&format!(
                "if (str_bytes({v}) == 0) rt_panic({line}, \"split separator is empty\");"
            ));
            v
        });
        Seq::Pieces { kind, src, sep }
    }

    /// The sequence a list-consuming builtin iterates. `range(...)` is not built when the builtin
    /// only walks it once in order (`range(n).map{...}` allocates nothing but the result).
    fn seq_arg(&mut self, fx: &mut Fx<'a>, b: Builtin, arg: &'a TExpr, line: usize) -> Option<Seq> {
        use Builtin as B;
        let walks_once = matches!(
            b,
            B::Sum
                | B::SumBy(_)
                | B::MinBy(_)
                | B::MaxBy(_)
                | B::MapF(_)
                | B::Filter(_)
                | B::Fold(_)
                | B::Any(_)
                | B::All(_)
                | B::CountBy(_)
                | B::FindBy(_)
                | B::GroupBy(_)
                | B::Freq
                | B::Uniq
                | B::Enumerate
                | B::Join
                | B::SetFrom
        );
        if !walks_once {
            return None;
        }
        // Pieces of a string: for builtins that need neither the length up front nor an element
        // after the walk (min and max by key return the best element of the list).
        if let Some((kind, s, sep)) = string_pieces(arg) {
            if matches!(b, B::Sum | B::MinBy(_) | B::MaxBy(_) | B::Enumerate) {
                return None;
            }
            return Some(self.open_pieces(fx, kind, s, sep, line));
        }
        // `xs.rev`: walked from the end. Min and max by key return an element by its position in
        // the list they walk, so they keep the copy.
        if let TExprKind::Builtin(B::Rev, rargs) = &arg.kind {
            if matches!(self.kind(rargs[0].ty), TyKind::List(_))
                && !matches!(b, B::MinBy(_) | B::MaxBy(_))
            {
                // Held like a materialized `rev` would be: later operands cannot change it.
                let v = self.expr(fx, &rargs[0]);
                let v = self.hold(fx, v, rargs[0].ty);
                return Some(Seq::ListRev(v.c, rargs[0].ty));
            }
            return None;
        }
        // `xs[i:j]`: walked in place. Min and max by key return an element by its position, so
        // they keep the copy, as does the first-k sort (`sorttop`) of `xs.sort{key}[:k]`.
        if let TExprKind::Slice(..) = &arg.kind {
            if matches!(b, B::MinBy(_) | B::MaxBy(_)) {
                return None;
            }
            return self.slice_in_place(fx, arg);
        }
        let TExprKind::Builtin(B::Range, rargs) = &arg.kind else {
            return None;
        };
        // The fused range must freeze its bounds just like a materialized range, before
        // evaluating any trailing builtin arguments or entering the loop.
        let vals: Vec<String> = rargs.iter().map(|r| self.owned_tmp(fx, r)).collect();
        let (lo, hi, step) = match vals.as_slice() {
            [hi] => ("0".to_string(), hi.clone(), "1".to_string()),
            [lo, hi] => (lo.clone(), hi.clone(), "1".to_string()),
            [lo, hi, step] => (lo.clone(), hi.clone(), step.clone()),
            _ => unreachable!("checked: range takes 1 to 3 arguments"),
        };
        if !matches!(step.parse::<i64>(), Ok(s) if s != 0) {
            fx.line(&format!(
                "if ({step} == 0) rt_panic({line}, \"range step cannot be zero\");"
            ));
        }
        Some(Seq::Range { lo, hi, step })
    }

    /// A list slice to walk without copying it: the list is held, as the copy would have been,
    /// so later code cannot change what the walk sees, and the bounds are computed now, where the
    /// copy would have been made. None for strings and for the first-k sort.
    fn slice_in_place(&mut self, fx: &mut Fx<'a>, e: &'a TExpr) -> Option<Seq> {
        let TExprKind::Slice(base, lo, hi) = &e.kind else {
            return None;
        };
        if !matches!(self.kind(base.ty), TyKind::List(_))
            || matches!(base.kind, TExprKind::Builtin(Builtin::SortBy(_), _))
        {
            return None;
        }
        let b = self.operand_before(fx, base, lo.as_deref().into_iter().chain(hi.as_deref()));
        let b = self.hold(fx, b, base.ty);
        let l = lo
            .as_deref()
            .map(|x| self.operand_before(fx, x, hi.as_deref()).c);
        let h = hi.as_deref().map(|x| self.expr(fx, x).c);
        let (a, z) = (
            fx.tmp_plain("int64_t".into()),
            fx.tmp_plain("int64_t".into()),
        );
        fx.line(&format!(
            "slice_bounds(len_{}({}), {}, {}, {}, {}, &{a}, &{z});",
            self.key(base.ty),
            b.c,
            l.is_some(),
            l.as_deref().unwrap_or("0"),
            h.is_some(),
            h.as_deref().unwrap_or("0")
        ));
        Some(Seq::Slice {
            list: b.c,
            lo: a,
            hi: z,
        })
    }

    /// The parts of a list `for` can walk in place: `a+b+...` (lists concatenated) and slices
    /// `xs[i:j]`, left to right. None when there is nothing to save (one part that is no slice).
    fn list_parts<'e>(&self, e: &'e TExpr) -> Option<Vec<&'e TExpr>> {
        fn flatten<'e>(this: &Gen<'_>, e: &'e TExpr, out: &mut Vec<&'e TExpr>) {
            match &e.kind {
                TExprKind::Binary(BinOp::Add, a, b)
                    if matches!(this.kind(e.ty), TyKind::List(_)) =>
                {
                    flatten(this, a, out);
                    flatten(this, b, out);
                }
                _ => out.push(e),
            }
        }
        let mut parts = Vec::new();
        flatten(self, e, &mut parts);
        let in_place = |p: &TExpr| match &p.kind {
            TExprKind::Slice(base, ..) => {
                matches!(self.kind(base.ty), TyKind::List(_))
                    && !matches!(base.kind, TExprKind::Builtin(Builtin::SortBy(_), _))
            }
            _ => false,
        };
        (parts.len() > 1 || in_place(parts[0])).then_some(parts)
    }

    fn close_loop(&mut self, fx: &mut Fx<'a>) {
        self.pop_frame(fx);
        fx.indent -= 1;
        fx.line("}");
    }

    /// Call a lambda per element; `args` are borrowed (a parameter it changes gets a reference
    /// of its own).
    fn lambda_call(&mut self, fx: &mut Fx<'a>, fid: FnId, clo: &Val, args: &[String]) -> Val {
        let f = &self.fns[fid as usize];
        let ret = f.ret;
        let args: Vec<String> = args
            .iter()
            .enumerate()
            .map(|(i, a)| self.borrowed_argument(fid, i, a))
            .collect();
        let code = self.call_code(fid, clo, &args);
        self.call_result(fx, ret, code)
    }

    fn borrowed_argument(&self, fid: FnId, i: usize, value: &str) -> String {
        let f = &self.fns[fid as usize];
        if self.consumed[fid as usize][i] {
            let ty = f.locals[f.params[i] as usize].1;
            format!("retain_{}({value})", self.key(ty))
        } else {
            value.to_owned()
        }
    }

    /// An exact forwarding closure such as `{a,x->append(a,x)}` adds no conversions,
    /// captures or side effects to its call. Bypass it only when it would otherwise hide a
    /// consuming accumulator parameter. General function values keep their ordinary ABI.
    fn fold_target(&self, fid: FnId) -> FnId {
        let f = &self.fns[fid as usize];
        if !f.body.stmts.is_empty() {
            return fid;
        }
        let Some(TExprKind::Call(target, args)) = f.body.value.as_deref().map(|e| &e.kind) else {
            return fid;
        };
        let to = &self.fns[*target as usize];
        if to.env.is_none()
            && self.t.shallow(to.ret) == self.t.shallow(f.ret)
            && self.consumed[*target as usize].first() == Some(&true)
            && f.params.len() == args.len()
            && args
                .iter()
                .zip(&f.params)
                .all(|(a, p)| matches!(a.kind, TExprKind::Local(l) if l == *p))
        {
            *target
        } else {
            fid
        }
    }

    fn cond_of(&self, v: &Val, ty: Ty) -> String {
        match self.kind(ty) {
            TyKind::Bool => v.c.clone(),
            TyKind::Int | TyKind::Num(_) => format!("({} != 0)", v.c),
            TyKind::Float => format!("({} != 0.0)", v.c),
            TyKind::Str => format!("(str_bytes({}) != 0)", v.c),
            _ => format!("(len_{}({}) != 0)", self.key(ty), v.c),
        }
    }

    fn emit_stencil(
        &mut self,
        fx: &mut Fx<'a>,
        fid: FnId,
        args: &'a [TExpr],
        ty: Ty,
        line: usize,
        plan: &stencil::Plan,
    ) -> Val {
        if self.stencil_done.insert(fid) {
            let TyKind::List(row) = self.kind(ty) else {
                unreachable!()
            };
            let (gt, rt, gk, rk) = (self.cty(ty), self.cty(row), self.key(ty), self.key(row));
            self.helpers += &stencil::helpers(plan, &fid.to_string(), &gt, &rt, &gk, &rk);
        }
        let out = self.new_owned(fx, ty, "NULL");
        let (h, w) = (
            fx.tmp_plain("int64_t".into()),
            fx.tmp_plain("int64_t".into()),
        );
        let g = match plan.matrix {
            stencil::Matrix::Global(g) => format!("g{g}"),
            stencil::Matrix::Local(g) => fx.lv(g),
        };
        fx.line(&format!("if (stencil_ok_{fid}({g}, &{h}, &{w})) {{"));
        fx.indent += 1;
        fx.line(&format!("{} = stencil_run_{fid}({g}, {h}, {w});", out.c));
        fx.indent -= 1;
        fx.line("} else {");
        fx.indent += 1;
        fx.frames.push(vec![]);
        fx.stencil_fallback = true;
        let stock = self.builtin(fx, Builtin::MapF(fid), args, ty, line);
        fx.stencil_fallback = false;
        let val = self.take(fx, stock, ty);
        fx.line(&format!("{} = {val};", out.c));
        self.pop_frame(fx);
        fx.indent -= 1;
        fx.line("}");
        out
    }

    fn builtin(
        &mut self,
        fx: &mut Fx<'a>,
        b: Builtin,
        args: &'a [TExpr],
        ty: Ty,
        line: usize,
    ) -> Val {
        use Builtin as B;
        if let Some(p) = fx.score_map {
            if let (B::MapF(fid), [items, callback]) = (b, args) {
                if fid == p.callback
                    && matches!(&items.kind, TExprKind::Builtin(Builtin::Items, a)
                        if matches!(a.as_slice(),[source] if std::ptr::eq(source,p.source)))
                {
                    return self.emit_score_projection(fx, p, callback, ty);
                }
            }
        }
        if let (Some(param), B::Len | B::Sum, [x]) = (fx.score_param, b, args) {
            if score_fold::item_field(x, param, 1) {
                let row = format!("{}.f1", fx.lv(param));
                if b == B::Len {
                    return Val::b(format!("{row}->f0"));
                }
                // The stock sum evaluates now, at this span, before another throwing operand.
                let n = fx.tmp_plain("int64_t".into());
                fx.line(&format!("{n} = score_sum({row}, {line});"));
                return Val::b(n);
            }
        }
        if let B::MapF(fid) = b {
            if !fx.stencil_fallback {
                if let Some(plan) = stencil::prove(&self.t, self.fns, fid, args, ty) {
                    return self.emit_stencil(fx, fid, args, ty, line, &plan);
                }
            }
        }
        if let Some(v) = self.char_builtin(fx, b, args, line) {
            return v;
        }
        // `len(l)` and `l.sum` of a list that was folded instead of built (see `folds.rs`).
        if let (
            B::Len | B::Sum,
            [TExpr {
                kind: TExprKind::Local(l),
                ..
            }],
        ) = (b, args)
        {
            if let Some(v) = fx.fold_vars.get(l) {
                if b == B::Len {
                    return Val::b(v.len.clone());
                }
                return Val::b(match self.checked_add(ty) {
                    Some(add) => format!(
                        "({} ? {add}({}, {}, {line}) : {})",
                        v.bad, v.sum, v.bad_el, v.sum
                    ),
                    None => v.sum.clone(),
                });
            }
        }
        // `print(xs.join(sep))` of strings or ints: the pieces go straight to the output. Only
        // as the sole argument: with others, nothing may be printed before all are evaluated.
        if let (B::Print, [arg]) = (b, args) {
            if let TExprKind::Builtin(B::Join, jargs) = &arg.kind {
                if let TyKind::List(e) = self.kind(jargs[0].ty) {
                    if matches!(self.kind(e), TyKind::Str | TyKind::Int) {
                        fx.print_join = Some(jargs.as_ptr() as usize);
                        let v = self.expr(fx, arg);
                        debug_assert!(v.c.is_empty() && fx.print_join.is_none());
                        fx.line("rt_putc('\\n');");
                        return Val::b("");
                    }
                }
            }
        }
        let fused = match args.first() {
            Some(first) => self.seq_arg(fx, b, first, line),
            None => None,
        };
        let rest = if fused.is_some() { &args[1..] } else { args };
        let mut vals: Vec<Val> = self
            .operands(fx, rest)
            .into_iter()
            .zip(rest)
            .map(|(v, arg)| {
                if v.c.is_empty() {
                    v
                } else {
                    self.stable(fx, v, arg.ty)
                }
            })
            .collect();
        if fused.is_some() {
            vals.insert(0, Val::b("/* range, not built */"));
        }
        let a: Vec<String> = vals.iter().map(|v| v.c.clone()).collect();
        let seq = match fused {
            Some(r) => r,
            None => Seq::List(
                a.first().cloned().unwrap_or_default(),
                args.first().map_or(Ty::UNIT, |x| x.ty),
            ),
        };
        let at = |i: usize| args[i].ty;
        let k0 = if args.is_empty() {
            String::new()
        } else {
            self.key(at(0))
        };
        let rk = self.key(ty);
        macro_rules! owned {
            ($code:expr) => {{
                let code = $code;
                self.new_owned(fx, ty, &code)
            }};
        }
        match b {
            B::Task(op) => self.task_call(fx, op, args, &a, ty),
            B::Native(index) => {
                use crate::native::Abi;
                let binding = &self.src.project.as_ref().unwrap().bindings[index as usize];
                let params = binding
                    .args
                    .iter()
                    .zip(&a)
                    .map(|(abi, arg)| match abi {
                        Abi::Text => {
                            format!("(ThornView){{str_ptr({arg}), (size_t)str_bytes({arg})}}")
                        }
                        _ => arg.clone(),
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                // Make output before a blocking native call visible to a caller.
                fx.line("rt_flush();");
                let call = format!("{}({params})", binding.symbol);
                if binding.output == Abi::TextResult {
                    let r = fx.tmp_plain("ThornResult".to_string());
                    let v = fx.tmp_plain("Str".to_string());
                    let result = fx.tmp(self.cty(ty), ty, true);
                    fx.line(&format!("{r} = {call};"));
                    fx.line(&format!("{v} = th_copy_result(&{r});"));
                    fx.line(&format!("{result}.ok = {r}.ok; if ({r}.ok) {result}.u.v = {v}; else {result}.u.e = {v};"));
                    Val {
                        c: result,
                        owned: true,
                    }
                } else {
                    let v = fx.tmp_plain(self.cty(ty));
                    fx.line(&format!("{v} = {call};"));
                    Val::b(v)
                }
            }
            B::Print => {
                for (i, (v, arg)) in vals.iter().zip(args).enumerate() {
                    if i > 0 {
                        fx.line("rt_putc(' ');");
                    }
                    match self.kind(arg.ty) {
                        TyKind::Int => fx.line(&format!("print_int({});", v.c)),
                        TyKind::Float => fx.line(&format!("print_float({});", v.c)),
                        TyKind::Num(k) => fx.line(&format!("print_{}({});", k.name(), v.c)),
                        TyKind::Bool => fx.line(&format!("print_bool({});", v.c)),
                        TyKind::Str => fx.line(&format!("print_str({});", v.c)),
                        _ => {
                            let t = fx.tmp(self.cty(Ty::STR), Ty::STR, true);
                            fx.line(&format!(
                                "{t} = NULL; str_{}(&{t}, {}); print_str({t});",
                                self.key(arg.ty),
                                v.c
                            ));
                        }
                    }
                }
                fx.line("rt_putc('\\n');");
                Val::b("")
            }
            B::Len => Val::b(match self.kind(at(0)) {
                TyKind::Str => format!("rt_str_len({})", a[0]),
                _ => format!("len_{k0}({})", a[0]),
            }),
            B::Stdin if self.stdin_once => owned!("rt_stdin_take()".to_string()),
            B::Stdin => Val::b("rt_stdin()"),
            B::Args => {
                let l = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                fx.line(&format!("for (int ai = 1; ai < rt_argc; ai++) push_{rk}(&{}, str_new(rt_argv[ai], (int64_t)strlen(rt_argv[ai])));", l.c));
                l
            }
            B::Pi => Val::b("3.141592653589793"),
            B::Sum => {
                let acc = fx.tmp_plain(self.cty(ty));
                let add = self.checked_add(ty);
                fx.line(&format!("{acc} = 0;"));
                let (_, el) = self.open_seq(fx, &seq);
                fx.line(&match add {
                    Some(f) => format!("{acc} = {f}({acc}, {el}, {line});"),
                    None => format!("{acc} += {el};"),
                });
                self.close_loop(fx);
                Val::b(acc)
            }
            B::SumBy(f) => {
                let acc = fx.tmp_plain(self.cty(ty));
                let add = self.checked_add(ty);
                fx.line(&format!("{acc} = 0;"));
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (_, el) = self.open_seq(fx, &seq);
                let r = self.lambda_call(fx, f, &clo, &[el]);
                fx.line(&match add {
                    Some(f) => format!("{acc} = {f}({acc}, {}, {line});", r.c),
                    None => format!("{acc} += {};", r.c),
                });
                self.close_loop(fx);
                Val::b(acc)
            }
            B::Min2 | B::Max2 => {
                let (x, y) = (
                    self.stable(fx, vals[0].clone(), at(0)),
                    self.stable(fx, vals[1].clone(), at(1)),
                );
                // the first argument wins ties, as in Python
                let op = if b == B::Min2 { "<" } else { ">" };
                let better = match self.kind(ty) {
                    TyKind::Int | TyKind::Float | TyKind::Num(_) | TyKind::Bool => {
                        format!("({} {op} {})", y.c, x.c)
                    }
                    _ => format!("(cmp_{}({}, {}) {op} 0)", self.key(ty), y.c, x.c),
                };
                Val::b(format!("({better} ? {} : {})", y.c, x.c))
            }
            B::MinOf | B::MaxOf => Val::b(format!(
                "best_{k0}({}, {}, {line})",
                a[0],
                i32::from(b == B::MaxOf)
            )),
            B::MinBy(f) | B::MaxBy(f) => {
                let want_max = matches!(b, B::MaxBy(_));
                let kty = self.fns[f as usize].ret;
                let (kc, kk) = (self.cty(kty), self.key(kty));
                let best = fx.tmp_plain("int64_t".into());
                let bk = fx.tmp(kc.clone(), kty, true);
                fx.line(&format!("{best} = -1;"));
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (i, el) = self.open_seq(fx, &seq);
                let r = self.lambda_call(fx, f, &clo, &[el]);
                let rv = self.take(fx, r, kty);
                let cmp = match self.kind(kty) {
                    TyKind::Int | TyKind::Float | TyKind::Num(_) | TyKind::Bool => {
                        format!("(nk {} {bk})", if want_max { ">" } else { "<" })
                    }
                    _ => format!(
                        "(cmp_{kk}(nk, {bk}) {} 0)",
                        if want_max { ">" } else { "<" }
                    ),
                };
                fx.line(&format!("{{ {kc} nk = {rv}; if ({best} < 0 || {cmp}) {{ release_{kk}({bk}); {bk} = nk; {best} = {i}; }} else release_{kk}(nk); }}"));
                self.close_loop(fx);
                fx.line(&format!(
                    "if ({best} < 0) rt_panic({line}, \"{} of an empty list\");",
                    if want_max { "max" } else { "min" }
                ));
                match &seq {
                    Seq::Range { lo, step, .. } => Val::b(format!("({lo} + {best} * {step})")),
                    Seq::List(c, _) => Val::b(format!("{c}->data[{best}]")),
                    Seq::Pieces { .. } | Seq::ListRev(..) | Seq::Slice { .. } => {
                        unreachable!("not walked as pieces or backwards")
                    }
                }
            }
            B::Sort if vals[0].owned => {
                let v = self.take(fx, vals[0].clone(), at(0));
                owned!(format!("sort_own_{k0}({v})"))
            }
            B::Sort => owned!(format!("sort_{k0}({})", a[0])),
            B::SortBy(f) => {
                let top = match fx.top_k {
                    Some((p, k)) if p == args.as_ptr() as usize => {
                        fx.top_k = None;
                        Some(k)
                    }
                    _ => None,
                };
                let kty = self.fns[f as usize].ret;
                self.ensure_sortperm(kty);
                let (kc, kk) = (self.cty(kty), self.key(kty));
                let n = fx.tmp_plain("int64_t".into());
                fx.line(&format!("{n} = {};", self.seq_len(&seq)));
                let keys = fx.tmp_plain(format!("{kc} *"));
                let perm = fx.tmp_plain("int64_t *".into());
                fx.line(&format!("{keys} = ({kc} *)rt_alloc(sizeof({kc}) * (size_t)({n} + 1)); {perm} = (int64_t *)rt_alloc(sizeof(int64_t) * (size_t)({n} * 2 + 1));"));
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (i, el) = self.open_seq(fx, &seq);
                let r = self.lambda_call(fx, f, &clo, &[el]);
                let rv = self.take(fx, r, kty);
                fx.line(&format!("{keys}[{i}] = {rv}; {perm}[{i}] = {i};"));
                self.close_loop(fx);
                // How many sorted elements the result keeps: all, or k for `[:k]`.
                let lim = if let Some(k) = top {
                    let lim = fx.tmp_plain("int64_t".into());
                    fx.line(&format!(
                        "{lim} = sorttop_{kk}({keys}, {perm}, {perm} + {n}, {n}, INT64_C({k}));"
                    ));
                    lim
                } else {
                    fx.line(&format!(
                        "sortperm_{kk}({keys}, {perm}, {perm} + {n}, {n});"
                    ));
                    n.clone()
                };
                let res = self.new_owned(fx, ty, &format!("{lim} ? alloc_{rk}({lim}) : NULL"));
                fx.line(&format!(
                    "for (int64_t si = 0; si < {lim}; si++) {}->data[si] = retain_{}({}->data[{perm}[si]]); if ({lim}) {}->len = {lim}; for (int64_t si = 0; si < {n}; si++) release_{kk}({keys}[si]); rt_free({keys}); rt_free({perm});",
                    res.c,
                    self.key(self.elem(at(0))),
                    a[0],
                    res.c
                ));
                res
            }
            B::Rev => match self.kind(at(0)) {
                TyKind::Str => owned!(format!("str_rev({})", a[0])),
                _ if vals[0].owned => {
                    let v = self.take(fx, vals[0].clone(), at(0));
                    owned!(format!("rev_own_{k0}({v})"))
                }
                _ => owned!(format!("rev_{k0}({})", a[0])),
            },
            B::MapF(f) if self.fold_sink_for(fx, args).is_some() => {
                let l = self.fold_sink_for(fx, args).expect("checked");
                fx.fold_sink = None;
                self.fold_start(fx, l);
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (_, el) = self.open_seq(fx, &seq);
                let r = self.lambda_call(fx, f, &clo, &[el]);
                let rv = self.take(fx, r, self.elem(ty));
                self.fold_step(fx, l, &rv);
                self.close_loop(fx);
                self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)))
            }
            B::Filter(f) if self.fold_sink_for(fx, args).is_some() => {
                let l = self.fold_sink_for(fx, args).expect("checked");
                fx.fold_sink = None;
                self.fold_start(fx, l);
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (_, el) = self.open_seq(fx, &seq);
                let rt = self.fns[f as usize].ret;
                let r = self.lambda_call(fx, f, &clo, std::slice::from_ref(&el));
                let c = self.cond_of(&r, rt);
                fx.line(&format!("if ({c}) {{"));
                fx.indent += 1;
                self.fold_step(fx, l, &el);
                fx.indent -= 1;
                fx.line("}");
                self.close_loop(fx);
                self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)))
            }
            B::MapF(f) if self.parses_int(f).is_some() && is_ws_pieces(&seq) => {
                // `s.split.map{int(_)}`: each piece read in place, without a string of its own
                let line = self.parses_int(f).expect("matched");
                let Seq::Pieces { src, .. } = &seq else {
                    unreachable!("matched")
                };
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                let (pos, v) = (
                    fx.tmp_plain("int64_t".into()),
                    fx.tmp_plain("int64_t".into()),
                );
                fx.line(&format!("{pos} = 0;"));
                fx.line(&format!(
                    "while (rt_next_ws_int({src}, &{pos}, &{v}, {line})) push_{rk}(&{}, {v});",
                    res.c
                ));
                res
            }
            B::MapF(f) => {
                let sized = !matches!(seq, Seq::Pieces { .. });
                let res = if sized {
                    let n = fx.tmp_plain("int64_t".into());
                    fx.line(&format!("{n} = {};", self.seq_len(&seq)));
                    self.new_owned(fx, ty, &format!("{n} ? alloc_{rk}({n}) : NULL"))
                } else {
                    self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)))
                };
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (_, el) = self.open_seq(fx, &seq);
                let r = self.lambda_call(fx, f, &clo, &[el]);
                let rv = self.take(fx, r, self.elem(ty));
                if sized {
                    fx.line(&format!("{}->data[{}->len++] = {rv};", res.c, res.c));
                } else {
                    fx.line(&format!("push_{rk}(&{}, {rv});", res.c));
                }
                self.close_loop(fx);
                res
            }
            B::Filter(f) => {
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (_, el) = self.open_seq(fx, &seq);
                let rt = self.fns[f as usize].ret;
                let r = self.lambda_call(fx, f, &clo, std::slice::from_ref(&el));
                let c = self.cond_of(&r, rt);
                fx.line(&format!(
                    "if ({c}) push_{rk}(&{}, retain_{}({el}));",
                    res.c,
                    self.key(self.elem(ty))
                ));
                self.close_loop(fx);
                res
            }
            B::Fold(f) => {
                let acc = fx.tmp(self.cty(ty), ty, self.managed(ty));
                let init = self.take(fx, vals[1].clone(), ty);
                fx.line(&format!("{acc} = {init};"));
                let clo = self.addressable(fx, vals[2].clone(), at(2));
                let (_, el) = self.open_seq(fx, &seq);
                let f = self.fold_target(f);
                let consumes_acc = self.consumed[f as usize][0];
                let r = if consumes_acc {
                    // This private accumulator is dead once this iteration's call begins.
                    // Transfer its one reference, preserving any other owners (seed, input or
                    // captures). The element is still borrowed; an owning callee gets a retain.
                    let prev = fx.tmp_plain(self.cty(ty));
                    fx.line(&format!("{prev} = {acc}; memset(&{acc}, 0, sizeof {acc});"));
                    let element = self.borrowed_argument(f, 1, &el);
                    let call = self.call_code(f, &clo, &[prev, element]);
                    self.call_result(fx, ty, call)
                } else {
                    self.lambda_call(fx, f, &clo, &[acc.clone(), el])
                };
                let rv = self.take(fx, r, ty);
                if self.managed(ty) && !consumes_acc {
                    fx.line(&format!(
                        "{{ {} nv = {rv}; release_{}({acc}); {acc} = nv; }}",
                        self.cty(ty),
                        self.key(ty)
                    ));
                } else {
                    fx.line(&format!("{acc} = {rv};"));
                }
                self.close_loop(fx);
                Val {
                    c: acc,
                    owned: self.managed(ty),
                }
            }
            B::Any(f) | B::All(f) | B::CountBy(f) | B::FindBy(f) => {
                let r0 = fx.tmp_plain(self.cty(ty));
                let init = match b {
                    B::Any(_) => "false",
                    B::All(_) => "true",
                    B::CountBy(_) => "0",
                    _ => "-1",
                };
                fx.line(&format!("{r0} = {init};"));
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (i, el) = self.open_seq(fx, &seq);
                let rt = self.fns[f as usize].ret;
                let r = self.lambda_call(fx, f, &clo, &[el]);
                let c = self.cond_of(&r, rt);
                let cv = fx.tmp_plain("bool".into());
                fx.line(&format!("{cv} = {c};"));
                // release this iteration's temporaries before a possible `break`
                self.pop_frame(fx);
                fx.frames.push(vec![]);
                match b {
                    B::Any(_) => fx.line(&format!("if ({cv}) {{ {r0} = true; break; }}")),
                    B::All(_) => fx.line(&format!("if (!{cv}) {{ {r0} = false; break; }}")),
                    B::CountBy(_) => fx.line(&format!("if ({cv}) {r0}++;")),
                    _ => fx.line(&format!("if ({cv}) {{ {r0} = {i}; break; }}")),
                }
                self.close_loop(fx);
                Val::b(r0)
            }
            B::GroupBy(f) => {
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                let TyKind::Map(kty, lty) = self.kind(ty) else {
                    unreachable!()
                };
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (_, el) = self.open_seq(fx, &seq);
                let r = self.lambda_call(fx, f, &clo, std::slice::from_ref(&el));
                let kv = self.stable(fx, r, kty);
                fx.line(&format!(
                    "push_{}(slot_{rk}(&{}, {}), retain_{}({el}));",
                    self.key(lty),
                    res.c,
                    kv.c,
                    self.key(self.elem(at(0)))
                ));
                self.close_loop(fx);
                res
            }
            B::Count => Val::b(format!("count_{k0}({}, {})", a[0], a[1])),
            B::Find => Val::b(format!("find_{k0}({}, {})", a[0], a[1])),
            B::StrCount => Val::b(format!("str_count({}, {})", a[0], a[1])),
            B::StrFind => Val::b(format!("str_find({}, {})", a[0], a[1])),
            B::Freq => {
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                if self.kind(at(0)) == TyKind::Str {
                    let cs = fx.tmp_plain("RtStrs".into());
                    fx.line(&format!("{cs} = str_chars({});", a[0]));
                    fx.line(&format!("for (int64_t ci = 0; ci < {cs}.n; ci++) {{ (*slot_{rk}(&{}, {cs}.p[ci]))++; release_str({cs}.p[ci]); }} rt_free({cs}.p);", res.c));
                } else {
                    let (_, el) = self.open_seq(fx, &seq);
                    fx.line(&format!("(*slot_{rk}(&{}, {el}))++;", res.c));
                    self.close_loop(fx);
                }
                res
            }
            B::Uniq => {
                let e = self.elem(at(0));
                let set_ty = self.t.set(e);
                self.ensure(set_ty);
                let sk = self.key(set_ty);
                let seen = fx.tmp(self.cty(set_ty), set_ty, true);
                fx.line(&format!("{seen} = NULL;"));
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                let (_, el) = self.open_seq(fx, &seq);
                fx.line(&format!(
                    "if (!has_{sk}({seen}, {el})) {{ *slot_{sk}(&{seen}, {el}) = 1; push_{rk}(&{}, retain_{}({el})); }}",
                    res.c,
                    self.key(e)
                ));
                self.close_loop(fx);
                res
            }
            B::Flat => {
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                let (_, el) = self.open_seq(fx, &seq);
                fx.line(&format!("extend_{rk}(&{}, {el});", res.c));
                self.close_loop(fx);
                res
            }
            B::Enumerate => {
                let n = fx.tmp_plain("int64_t".into());
                fx.line(&format!("{n} = {};", self.seq_len(&seq)));
                let res = self.new_owned(fx, ty, &format!("{n} ? alloc_{rk}({n}) : NULL"));
                let tup = self.elem(ty);
                let (i, el) = self.open_seq(fx, &seq);
                fx.line(&format!(
                    "{}->data[{}->len++] = (({}){{{i}, retain_{}({el})}});",
                    res.c,
                    res.c,
                    self.cty(tup),
                    self.key(self.elem(at(0)))
                ));
                self.close_loop(fx);
                res
            }
            B::Zip => {
                let n = fx.tmp_plain("int64_t".into());
                let k1 = self.key(at(1));
                fx.line(&format!(
                    "{n} = len_{k0}({}) < len_{k1}({}) ? len_{k0}({}) : len_{k1}({});",
                    a[0], a[1], a[0], a[1]
                ));
                let res = self.new_owned(fx, ty, &format!("{n} ? alloc_{rk}({n}) : NULL"));
                let tup = self.elem(ty);
                fx.line(&format!(
                    "for (int64_t zi = 0; zi < {n}; zi++) {}->data[{}->len++] = (({}){{retain_{}({}->data[zi]), retain_{}({}->data[zi])}});",
                    res.c,
                    res.c,
                    self.cty(tup),
                    self.key(self.elem(at(0))),
                    a[0],
                    self.key(self.elem(at(1))),
                    a[1]
                ));
                res
            }
            B::Join if fx.print_join == Some(args.as_ptr() as usize) => {
                fx.print_join = None;
                let ek = self.key(self.elem(at(0)));
                let (i, el) = self.open_seq(fx, &seq);
                if args.len() == 2 {
                    fx.line(&format!("if ({i}) print_str({});", a[1]));
                }
                fx.line(&format!("print_{ek}({el});"));
                self.close_loop(fx);
                Val::b("")
            }
            B::Join => {
                let sb = self.new_owned(fx, Ty::STR, "NULL");
                let ek = self.key(self.elem(at(0)));
                let (i, el) = self.open_seq(fx, &seq);
                if args.len() == 2 {
                    fx.line(&format!("if ({i}) sb_addstr(&{}, {});", sb.c, a[1]));
                }
                fx.line(&format!("str_{ek}(&{}, {el});", sb.c));
                self.close_loop(fx);
                sb
            }
            B::Range => {
                let (lo, hi, st) = match a.len() {
                    1 => ("0".to_string(), a[0].clone(), "1".to_string()),
                    2 => (a[0].clone(), a[1].clone(), "1".to_string()),
                    _ => (a[0].clone(), a[1].clone(), a[2].clone()),
                };
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                fx.line(&format!(
                    "{{ int64_t rs = {st}; if (rs == 0) rt_panic({line}, \"range step cannot be zero\"); for (int64_t ri = {lo}; rs > 0 ? ri < {hi} : ri > {hi}; rt_range_next(&ri, rs, {hi})) push_{rk}(&{}, ri); }}",
                    res.c
                ));
                res
            }
            B::SetNew => Val::b(format!("(({})NULL)", self.cty(ty))),
            B::SetFrom => {
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                let (_, el) = self.open_seq(fx, &seq);
                fx.line(&format!("*slot_{rk}(&{}, {el}) = 1;", res.c));
                self.close_loop(fx);
                res
            }
            B::Abs => Val::b(match self.kind(ty) {
                TyKind::Int => format!("rt_abs({}, {line})", a[0]),
                TyKind::Num(Num::F32) => format!("fabsf({})", a[0]),
                TyKind::Num(k) => format!("rt_abs_{}({}, {line})", k.name(), a[0]),
                _ => format!("fabs({})", a[0]),
            }),
            // f32 arguments give f32 results: computed as float, then rounded once
            B::Sqrt => Val::b(self.real(ty, format!("sqrt({})", a[0]))),
            B::Sin => Val::b(self.real(ty, format!("sin({})", a[0]))),
            B::Cos => Val::b(self.real(ty, format!("cos({})", a[0]))),
            B::Tan => Val::b(self.real(ty, format!("tan({})", a[0]))),
            B::Exp => Val::b(self.real(ty, format!("exp({})", a[0]))),
            B::Log => Val::b(self.real(ty, format!("log({})", a[0]))),
            B::Atan2 => Val::b(self.real(ty, format!("atan2({}, {})", a[0], a[1]))),
            B::Floor => Val::b(format!("rt_f2i(floor({}), {line})", a[0])),
            B::Ceil => Val::b(format!("rt_f2i(ceil({}), {line})", a[0])),
            B::Round => Val::b(format!("rt_f2i(nearbyint({}), {line})", a[0])),
            B::ToInt => Val::b(match self.kind(at(0)) {
                TyKind::Str => format!("rt_parse_int({}, {line})", a[0]),
                TyKind::Float => format!("rt_f2i(trunc({}), {line})", a[0]),
                _ => format!("((int64_t){})", a[0]),
            }),
            B::ParseIntBase => Val::b(format!("rt_parse_int_base({}, {}, {line})", a[0], a[1])),
            B::ToFloatB => Val::b(match self.kind(at(0)) {
                TyKind::Str => format!("rt_parse_float({}, {line})", a[0]),
                _ => format!("((double){})", a[0]),
            }),
            B::ToStr => match self.kind(at(0)) {
                TyKind::Str => owned!(format!("retain_str({})", a[0])),
                TyKind::Int => owned!(format!("to_str_int({})", a[0])),
                TyKind::Float => owned!(format!("to_str_float({})", a[0])),
                TyKind::Num(k) => owned!(format!("to_str_{}({})", k.name(), a[0])),
                TyKind::Bool => owned!(format!("to_str_bool({})", a[0])),
                _ => {
                    let s = self.new_owned(fx, Ty::STR, "NULL");
                    fx.line(&format!("str_{k0}(&{}, {});", s.c, a[0]));
                    s
                }
            },
            B::Ord => Val::b(format!("rt_ord({}, {line})", a[0])),
            B::Chr => owned!(format!("rt_chr({}, {line})", a[0])),
            B::ReadFile => owned!(format!("rt_read_file({}, {line})", a[0])),
            B::WriteFile => {
                fx.line(&format!("rt_write_file({}, {}, {line});", a[0], a[1]));
                Val::b("")
            }
            B::Exit => {
                fx.line(&format!("rt_exit({});", a[0]));
                Val::b("")
            }
            B::Panic => {
                fx.line(&format!("rt_user_panic({}, {line});", a[0]));
                Val::b("")
            }
            B::Split => owned!(format!("pieces_ws_{rk}({})", a[0])),
            B::SplitSep => match byte_literal(&args[1]) {
                Some(c) => owned!(format!("pieces_byte_{rk}({}, {c})", a[0])),
                None => owned!(format!("pieces_sep_{rk}({}, {}, {line})", a[0], a[1])),
            },
            B::Lines => owned!(format!("pieces_line_{rk}({})", a[0])),
            B::Words => owned!(format!("pieces_word_{rk}({})", a[0])),
            B::Chars => owned!(format!("pieces_char_{rk}({})", a[0])),
            B::Trim => owned!(format!("str_trim({})", a[0])),
            B::Upper | B::Lower => {
                let up = matches!(b, B::Upper);
                // A temporary nothing else holds, such as `stdin` in `stdin.lower`, changes in
                // place: no second copy of a large input.
                if vals[0].owned {
                    let v = self.take(fx, vals[0].clone(), at(0));
                    owned!(format!("str_case_own({v}, {up})"))
                } else {
                    owned!(format!("str_case({}, {up})", a[0]))
                }
            }
            B::Replace => owned!(format!("str_replace({}, {}, {})", a[0], a[1], a[2])),
            B::Starts => Val::b(format!("str_starts({}, {})", a[0], a[1])),
            B::Ends => Val::b(format!("str_ends({}, {})", a[0], a[1])),
            B::IsDigit => Val::b(format!("str_isdigit({})", a[0])),
            B::IsAlpha => Val::b(format!("str_isalpha({})", a[0])),
            B::IsAlnum => Val::b(format!("str_isalnum({})", a[0])),
            B::IsSpace => Val::b(format!("str_isspace({})", a[0])),
            B::IsUpper => Val::b(format!("str_cased({}, true)", a[0])),
            B::IsLower => Val::b(format!("str_cased({}, false)", a[0])),
            B::MapGet => Val::b(format!(
                "getor{}_{k0}({}, {}, {})",
                if self.char_key(fx, &args[1]) { "1" } else { "" },
                a[0],
                a[1],
                a[2]
            )),
            B::Keys | B::Values | B::Items => {
                let res = self.new_owned(
                    fx,
                    ty,
                    &format!("len_{k0}({}) ? alloc_{rk}(len_{k0}({})) : NULL", a[0], a[0]),
                );
                let TyKind::Map(kt, vt) = self.kind(at(0)) else {
                    unreachable!()
                };
                let item = match b {
                    B::Keys => format!("retain_{}(e->k)", self.key(kt)),
                    B::Values => format!("retain_{}(e->v)", self.key(vt)),
                    _ => format!(
                        "(({}){{retain_{}(e->k), retain_{}(e->v)}})",
                        self.cty(self.elem(ty)),
                        self.key(kt),
                        self.key(vt)
                    ),
                };
                fx.line(&format!(
                    "for (int64_t mi = 0; {} && mi < {}->n; mi++) {{ {}_e *e = &{}->e[mi]; if (e->live) {}->data[{}->len++] = {item}; }}",
                    a[0],
                    a[0],
                    self.cty(at(0)),
                    a[0],
                    res.c,
                    res.c
                ));
                res
            }
            B::Transpose => {
                self.ensure_transpose(at(0));
                owned!(format!("transpose_{k0}({})", a[0]))
            }
            B::Push
            | B::Pop
            | B::PopAt
            | B::Insert
            | B::MapPop
            | B::SetAdd
            | B::SetRemove
            | B::HeapPush
            | B::HeapPop => {
                unreachable!("mutating builtins are BuiltinMut")
            }
        }
    }

    fn builtin_mut(
        &mut self,
        fx: &mut Fx<'a>,
        b: Builtin,
        place: &'a TPlace,
        args: &'a [TExpr],
        ty: Ty,
        line: usize,
    ) -> Val {
        use Builtin as B;
        if let (Some(p), B::Push) = (fx.score_map, b) {
            if let Some((_, key, value)) = score_fold::append(&self.t, place, args, p.local) {
                let map = fx.lv(p.local);
                let k = self.key(self.score_types.expect("private score map").map);
                // Both operands are leaf reads. The normal slot retains the key after lookup.
                let key = self.expr(fx, key).c;
                let v = self.expr(fx, value).c;
                fx.line(&format!("score_append(slot_{k}(&{map}, {key}), {v});"));
                return Val::b("");
            }
        }
        if let TPlaceKind::Local(l) = place.kind {
            if fx.packed_heaps.contains(&l) {
                let k = self.key(place.ty);
                let dst = fx.lv(l);
                return match b {
                    B::HeapPush => {
                        let mut vals = self.operands(fx, args);
                        let v = self.take(fx, vals.pop().expect("heap argument"), args[0].ty);
                        fx.line(&format!("hp_push_{k}(&{dst}, {v});"));
                        Val::b("")
                    }
                    B::HeapPop => self.call_result(fx, ty, format!("hp_pop_{k}(&{dst}, {line})")),
                    _ => unreachable!("private heap whitelist"),
                };
            }
        }
        fx.borrow_keys = !place_mutates(place) && !args.iter().any(contains_mutation);
        let p = self.place_ptr(fx, place);
        fx.borrow_keys = false;
        if indexed_place(place) && args.iter().any(|arg| !is_pure(arg)) {
            // Resolve the receiver before its arguments (including its bounds checks), but do
            // not keep a pointer to a container slot across a call that could move that slot.
            // Rewalking the path after the arguments uses the same already-evaluated keys.
            fx.line(&format!("(void)({p});"));
        }
        let vals = self.operands(fx, args);
        let mut a = Vec::new();
        for (v, arg) in vals.into_iter().zip(args) {
            let v = match b {
                B::Push | B::Insert | B::HeapPush if a.len() + 1 == args.len() => {
                    let t = self.take(fx, v, arg.ty);
                    Val::b(t)
                }
                _ => self.stable(fx, v, arg.ty),
            };
            a.push(v.c);
        }
        let k = self.key(place.ty);
        match b {
            B::Push => {
                fx.line(&format!("push_{k}({p}, {});", a[0]));
                Val::b("")
            }
            B::Insert => {
                fx.line(&format!("insert_{k}({p}, {}, {});", a[0], a[1]));
                Val::b("")
            }
            B::Pop => self.call_result(fx, ty, format!("pop_{k}({p}, {line})")),
            B::PopAt => self.call_result(fx, ty, format!("popat_{k}({p}, {}, {line})", a[0])),
            B::MapPop => self.call_result(fx, ty, format!("pop_{k}({p}, {}, {line})", a[0])),
            B::HeapPush => {
                fx.line(&format!("heappush_{k}({p}, {});", a[0]));
                Val::b("")
            }
            B::HeapPop => self.call_result(fx, ty, format!("heappop_{k}({p}, {line})")),
            B::SetAdd => {
                fx.line(&format!("*slot_{k}({p}, {}) = 1;", a[0]));
                Val::b("")
            }
            B::SetRemove => {
                fx.line(&format!("remove_{k}({p}, {});", a[0]));
                Val::b("")
            }
            _ => unreachable!(),
        }
    }
}

impl Fx<'_> {
    fn filtered_equality(&self, e: &TExpr) -> Option<Val> {
        self.filtered_equality
            .iter()
            .rev()
            .find(|(target, _)| std::ptr::eq(*target, e))
            .map(|(_, value)| Val::b(value.clone()))
    }

    /// A local's value as a C lvalue (`&` parameters are pointers).
    fn lv(&self, l: LocalId) -> String {
        if self.inout.contains(&l) {
            format!("(*{})", local_name(self.f, l))
        } else {
            local_name(self.f, l)
        }
    }

    /// Even an unused scalar can be a deferred, checked expression (e.g. division or indexing).
    /// Expressions already emitted as statements return an empty string or a temporary.
    fn discard(&mut self, v: Val) {
        if !v.c.is_empty() {
            self.line(&format!("(void)({});", v.c));
        }
    }

    fn line(&mut self, s: &str) {
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
        self.out.push_str(s);
        self.out.push('\n');
    }

    /// A fresh temporary, released at the end of the current frame when `owned`.
    fn tmp(&mut self, cty: String, ty: Ty, owned: bool) -> String {
        let n = format!("t{}", self.ntmp);
        self.ntmp += 1;
        self.decls
            .push(format!("{cty} {n}; memset(&{n}, 0, sizeof {n});"));
        if owned {
            self.frames
                .last_mut()
                .expect("inside a statement")
                .push((n.clone(), ty));
        }
        n
    }

    fn tmp_plain(&mut self, cty: String) -> String {
        self.tmp(cty, Ty::UNIT, false)
    }

    /// Stop tracking an owned temporary whose reference was moved elsewhere; whether it was tracked.
    fn disarm(&mut self, name: &str) -> bool {
        for frame in self.frames.iter_mut().rev() {
            if let Some(i) = frame.iter().position(|(n, _)| n == name) {
                frame.remove(i);
                return true;
            }
        }
        false
    }
}

// ================================================================ helpers

fn local_name(f: &TFn, l: LocalId) -> String {
    let n: String = f.locals[l as usize]
        .0
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("v{l}_{n}")
}

fn is_simple(c: &str) -> bool {
    !c.is_empty()
        && c.chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '[' || ch == ']')
}

fn c_float(f: f64) -> String {
    if f.is_nan() {
        return "NAN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 {
            "INFINITY".into()
        } else {
            "(-INFINITY)".into()
        };
    }
    let s = format!("{f:?}");
    // Keep an enclosing unary minus separate even for -0.0.
    if f.is_sign_negative() {
        format!("({s})")
    } else {
        s
    }
}

fn c_char(c: char) -> String {
    match c {
        '\'' => "\\'".into(),
        '\\' => "\\\\".into(),
        c if c.is_ascii_graphic() || c == ' ' => c.to_string(),
        c => format!("\\{:03o}", (c as u32) & 0xff),
    }
}

/// Escape bytes for a C string literal (octal escapes never swallow following digits).
fn c_escape(s: &str) -> String {
    let mut out = String::new();
    for &b in s.as_bytes() {
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'?' => out.push_str("\\?"),
            b'\n' => out.push_str("\\n"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            _ => write!(out, "\\{:03o}", b).unwrap(),
        }
    }
    out
}

/// Whether evaluating a place's subscripts can change a variable.
fn place_mutates(p: &TPlace) -> bool {
    match &p.kind {
        TPlaceKind::Index(base, i) => contains_mutation(i) || place_mutates(base),
        TPlaceKind::Field(base, _) => place_mutates(base),
        TPlaceKind::Local(_) | TPlaceKind::Global(_) => false,
    }
}

fn indexed_place(p: &TPlace) -> bool {
    match &p.kind {
        TPlaceKind::Index(..) => true,
        TPlaceKind::Field(base, _) => indexed_place(base),
        TPlaceKind::Local(_) | TPlaceKind::Global(_) => false,
    }
}

/// Whether `e` reads one of these variables.
fn reads_roots(e: &TExpr, roots: &[Root]) -> bool {
    let mut found = false;
    visit_expr(e, &mut |n| {
        if let Node::Expr(x) = n {
            found |= match x.kind {
                TExprKind::Local(l) => roots.contains(&Root::Local(l)),
                TExprKind::Global(g) => roots.contains(&Root::Global(g)),
                _ => false,
            };
        }
    });
    found
}

/// An operand that changes no variable and can leave the expression only by stopping the program
/// (a failed index or division): variables, literals, fields, indexing, arithmetic, `len` and
/// `str`. No calls, blocks or recovery (`?`, `??`).
fn plain_operand(e: &TExpr) -> bool {
    match &e.kind {
        TExprKind::Int(_)
        | TExprKind::Float(_)
        | TExprKind::Bool(_)
        | TExprKind::Str(_)
        | TExprKind::Local(_)
        | TExprKind::Global(_)
        | TExprKind::Capture(_) => true,
        TExprKind::ToFloat(x)
        | TExprKind::Field(x, _)
        | TExprKind::TupleGet(x, _)
        | TExprKind::Unary(_, x) => plain_operand(x),
        TExprKind::Binary(_, a, b) | TExprKind::Index(a, b) => plain_operand(a) && plain_operand(b),
        TExprKind::Builtin(Builtin::Len | Builtin::ToStr, args) => args.iter().all(plain_operand),
        _ => false,
    }
}

fn is_pure(e: &TExpr) -> bool {
    match &e.kind {
        TExprKind::Int(_)
        | TExprKind::Float(_)
        | TExprKind::Bool(_)
        | TExprKind::Local(_)
        | TExprKind::Global(_)
        | TExprKind::Capture(_) => true,
        TExprKind::ToFloat(x) | TExprKind::Field(x, _) | TExprKind::TupleGet(x, _) => is_pure(x),
        _ => false,
    }
}

/// Whether evaluating `e` can change a variable: through a mutating builtin, an `&` argument, or
/// the statements in the blocks of an `if`, `match` or `??`.
fn contains_mutation(e: &TExpr) -> bool {
    let mut found = false;
    visit_expr(e, &mut |n| {
        if let Node::Expr(x) = n {
            found |= matches!(
                x.kind,
                TExprKind::BuiltinMut(..)
                    | TExprKind::If(..)
                    | TExprKind::Match(..)
                    | TExprKind::OrElse(..)
                    | TExprKind::Ref(..)
            );
        }
    });
    found
}

/// The locals a pattern binds.
fn pat_binds(p: &TPat, out: &mut HashSet<LocalId>) {
    match p {
        TPat::Bind(l) => {
            out.insert(*l);
        }
        TPat::Tuple(items) | TPat::List(items) | TPat::Variant(_, items) | TPat::Or(items) => {
            items.iter().for_each(|i| pat_binds(i, out))
        }
        TPat::Ok(x) | TPat::Err(x) => pat_binds(x, out),
        TPat::Wild | TPat::Int(_) | TPat::Str(_) | TPat::Bool(_) => {}
    }
}

/// Whether a pattern of `arms` binds a variable that the matched expression reads.
fn rebinds_scrutinee(scrut: &TExpr, arms: &[TArm]) -> bool {
    let mut bound = HashSet::new();
    arms.iter().for_each(|a| pat_binds(&a.pat, &mut bound));
    let mut found = false;
    if !bound.is_empty() {
        visit_expr(scrut, &mut |n| match n {
            Node::Expr(TExpr {
                kind: TExprKind::Local(l),
                ..
            }) => found |= bound.contains(l),
            Node::Place(p) => {
                if let Root::Local(l) = p.root() {
                    found |= bound.contains(&l);
                }
            }
            Node::Expr(_) | Node::Stmt(_) => {}
        });
    }
    found
}

/// Locals that are assigned or mutated anywhere in the function: every place is the target of an
/// assignment, a mutating builtin or an `&` argument, wherever it stands (in an index, a loop
/// header, or a block nested in an expression); loops and patterns assign their variables.
fn assigned_locals(f: &TFn) -> HashSet<LocalId> {
    fn vars_of(v: &ForVars, out: &mut HashSet<LocalId>) {
        match v {
            ForVars::One(l) => {
                out.insert(*l);
            }
            ForVars::Tuple(ls) => out.extend(ls.iter().copied()),
        }
    }
    let mut out = HashSet::new();
    visit_block(&f.body, &mut |n| match n {
        Node::Place(p) => {
            if let Root::Local(l) = p.root() {
                out.insert(l);
            }
        }
        Node::Stmt(TStmt::For(h, _)) => match h {
            TFor::Range { var, .. }
            | TFor::Str { var, .. }
            | TFor::Keys { var, .. }
            | TFor::Set { var, .. } => {
                out.insert(*var);
            }
            TFor::List { vars, .. } => vars_of(vars, &mut out),
            TFor::Enumerate { index, vars, .. } => {
                out.insert(*index);
                vars_of(vars, &mut out);
            }
            TFor::Items { key, value, .. } => {
                out.insert(*key);
                out.insert(*value);
            }
        },
        Node::Stmt(TStmt::Match(_, arms))
        | Node::Expr(TExpr {
            kind: TExprKind::Match(_, arms),
            ..
        }) => arms.iter().for_each(|a| pat_binds(&a.pat, &mut out)),
        Node::Stmt(_) | Node::Expr(_) => {}
    });
    out
}

/// Every type that appears in a function, wherever it stands.
fn collect_fn_types(f: &TFn, out: &mut Vec<Ty>) {
    out.push(f.ret);
    if let Some(e) = f.env {
        out.push(e);
    }
    out.extend(f.locals.iter().map(|l| l.1));
    visit_block(&f.body, &mut |n| match n {
        Node::Expr(e) => out.push(e.ty),
        Node::Place(p) => out.push(p.ty),
        Node::Stmt(_) => {}
    });
}

#[allow(dead_code)]
fn origin_is_func(t: &TypeTable, ty: Ty) -> bool {
    matches!(t.kind(ty), TyKind::Closure(c) if matches!(t.closures[*c as usize].origin, ClosureOrigin::Func(_)))
}
