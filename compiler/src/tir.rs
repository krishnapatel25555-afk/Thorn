//! Typed intermediate representation produced by the checker and consumed by code generation.
//!
//! Every generic function is instantiated per argument-type combination, so the TIR is fully
//! monomorphic: every expression has a concrete type and every call names one function instance.

use crate::ast::{BinOp, UnOp};
use crate::diag::Span;
use crate::types::{Ty, TypeTable};

pub type LocalId = u32;
pub type FnId = u32;
pub type GlobalId = u32;

pub struct TProgram {
    pub types: TypeTable,
    pub fns: Vec<TFn>,
    pub main: FnId,
    pub globals: Vec<(String, Ty)>,
}

pub struct TFn {
    /// Unique C-safe name for this instance.
    pub name: String,
    pub params: Vec<LocalId>,
    /// Parameters declared `&p` (v1): the caller's place, changed in place. Parallel to `params`.
    pub inout: Vec<bool>,
    /// Closure type when this instance is a lambda body (its captures are the environment).
    pub env: Option<Ty>,
    pub ret: Ty,
    pub locals: Vec<(String, Ty)>,
    pub body: TBlock,
    pub span: Span,
}

#[derive(Default)]
pub struct TBlock {
    pub stmts: Vec<TStmt>,
    /// The block's value (the trailing expression), when it has one.
    pub value: Option<Box<TExpr>>,
}

pub enum TStmt {
    Expr(TExpr),
    Assign(TPlace, TExpr),
    /// `place op= value` (for maps: a missing key starts from the zero value).
    Compound(TPlace, BinOp, TExpr),
    If(Vec<(TExpr, TBlock)>, Option<TBlock>),
    While(TExpr, TBlock),
    For(TFor, TBlock),
    Match(TExpr, Vec<TArm>),
    Break,
    Continue,
    Return(Option<TExpr>),
}

pub enum ForVars {
    One(LocalId),
    /// Destructure each element (a tuple) into these locals.
    Tuple(Vec<LocalId>),
}

pub enum TFor {
    Range {
        var: LocalId,
        start: TExpr,
        end: TExpr,
        step: Option<TExpr>,
    },
    List {
        vars: ForVars,
        list: TExpr,
    },
    /// `for i,x in xs.enumerate`
    Enumerate {
        index: LocalId,
        vars: ForVars,
        list: TExpr,
    },
    Str {
        var: LocalId,
        s: TExpr,
    },
    Keys {
        var: LocalId,
        map: TExpr,
    },
    Items {
        key: LocalId,
        value: LocalId,
        map: TExpr,
    },
    Set {
        var: LocalId,
        set: TExpr,
    },
}

pub struct TArm {
    pub pat: TPat,
    pub body: TBlock,
}

pub enum TPat {
    Wild,
    Bind(LocalId),
    Int(i128),
    Str(String),
    Bool(bool),
    Variant(u32, Vec<TPat>),
    Tuple(Vec<TPat>),
    /// A list of exactly this many elements.
    List(Vec<TPat>),
    Or(Vec<TPat>),
    /// `Ok(p)` / `Err(p)` on a result (v1).
    Ok(Box<TPat>),
    Err(Box<TPat>),
}

pub struct TPlace {
    pub ty: Ty,
    pub kind: TPlaceKind,
}

pub enum TPlaceKind {
    Local(LocalId),
    Global(GlobalId),
    /// Field `idx` of a record-typed place.
    Field(Box<TPlace>, u32),
    /// Element of a list (int index) or value of a map (key) held in a place.
    Index(Box<TPlace>, Box<TExpr>),
}

pub struct TExpr {
    pub ty: Ty,
    pub span: Span,
    pub kind: TExprKind,
}

pub enum TInterp {
    Lit(String),
    Val(TExpr, Option<String>),
}

pub enum TExprKind {
    Int(i128),
    Float(f64),
    Bool(bool),
    Str(String),
    Unit,
    Local(LocalId),
    Global(GlobalId),
    /// A captured variable, read from the closure environment of the current lambda.
    Capture(u32),
    Interp(Vec<TInterp>),
    List(Vec<TExpr>),
    Map(Vec<(TExpr, TExpr)>),
    Tuple(Vec<TExpr>),
    /// Record constructor; the record is identified by `ty`.
    Record(Vec<TExpr>),
    /// Enum variant constructor; the enum is identified by `ty`.
    Variant(u32, Vec<TExpr>),
    Field(Box<TExpr>, u32),
    TupleGet(Box<TExpr>, u32),
    Unary(UnOp, Box<TExpr>),
    /// Operands already have matching types (the checker inserts `ToFloat` where needed),
    /// except `in` (element, container) and repetition (`str*int`, `list*int`).
    Binary(BinOp, Box<TExpr>, Box<TExpr>),
    And(Box<TExpr>, Box<TExpr>),
    Or(Box<TExpr>, Box<TExpr>),
    Cond(Box<TExpr>, Box<TExpr>, Box<TExpr>),
    ToFloat(Box<TExpr>),
    /// v1: a number, `bool` or `str` converted to the number type of this expression. It is
    /// checked (a runtime error, or an error value under `Recover`) unless every value of the
    /// source type is a value of the target.
    /// `T(s,base)` parses a string in that base.
    Convert(Box<TExpr>, Option<Box<TExpr>>),
    /// Non-bool value used as a condition (non-zero / non-empty).
    Truthy(Box<TExpr>),
    Call(FnId, Vec<TExpr>),
    /// Build a closure value from its captured values (type is the closure type).
    MakeClosure(Vec<TExpr>),
    /// Call the lambda instance `FnId` with the closure value as environment.
    CallClosure(FnId, Box<TExpr>, Vec<TExpr>),
    /// v1: a function value (the type is a function type) made from an exact function: the
    /// closure value, and the instance `FnId` a call runs.
    MakeFn(FnId, Box<TExpr>),
    /// v1: call a function value; the arguments are borrowed.
    CallFn(Box<TExpr>, Vec<TExpr>),
    /// The environment of the running function, whole: the function value that a builtin's
    /// adapter instance calls (see `Checker::fn_adapter`).
    EnvSelf,
    Builtin(Builtin, Vec<TExpr>),
    /// A builtin that mutates a place (`xs.push(v)`, `m.pop(k)`, `s.add(x)`).
    BuiltinMut(Builtin, TPlace, Vec<TExpr>),
    Index(Box<TExpr>, Box<TExpr>),
    Slice(Box<TExpr>, Option<Box<TExpr>>, Option<Box<TExpr>>),
    If(Vec<(TExpr, TBlock)>, TBlock),
    Match(Box<TExpr>, Vec<TArm>),
    /// `Ok(v)` / `Err(e)`: build a result (the type is the result type).
    MakeOk(Box<TExpr>),
    MakeErr(Box<TExpr>),
    /// A builtin call or index that would panic on bad data, run so that it returns a
    /// `T!str` result instead (only directly under `Try` or `OrElse`).
    Recover(Box<TExpr>),
    /// `x?`: the success value of the result `x`; on an error, return it from the function (in
    /// the program body: print it and exit with status 1).
    Try(Box<TExpr>),
    /// `x??fallback`: the success value of `x`, or the fallback block's value (which may also
    /// diverge with `break`, `continue` or `return`).
    OrElse(Box<TExpr>, TBlock),
    /// `&place` as an argument for an `&` parameter: the callee changes the place (v1).
    Ref(Box<TPlace>),
}

/// Project-only structured worker primitives. No handles escape these scopes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskOp {
    Map(FnId),
    Serve(FnId),
    Cancelled,
    Cancel,
    Drain,
    Worker,
    Wait,
}

/// Builtin operations. Variants carrying a `FnId` call that lambda instance per element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Native(u32),
    Task(TaskOp),
    Print,
    Len,
    // mutating
    Push,
    Pop,
    PopAt,
    Insert,
    MapPop,
    SetAdd,
    SetRemove,
    HeapPush,
    HeapPop,
    // lists
    Sum,
    SumBy(FnId),
    MinOf,
    MaxOf,
    MinBy(FnId),
    MaxBy(FnId),
    Min2,
    Max2,
    Sort,
    SortBy(FnId),
    Rev,
    MapF(FnId),
    Filter(FnId),
    Fold(FnId),
    Any(FnId),
    All(FnId),
    CountBy(FnId),
    FindBy(FnId),
    GroupBy(FnId),
    Count,
    Find,
    Freq,
    Uniq,
    Transpose,
    Flat,
    Enumerate,
    Zip,
    Join,
    Range,
    SetNew,
    SetFrom,
    // numbers
    Abs,
    Sqrt,
    Floor,
    Ceil,
    Round,
    Sin,
    Cos,
    Tan,
    Atan2,
    Exp,
    Log,
    Pi,
    // conversions
    ToInt,
    ParseIntBase,
    ToFloatB,
    ToStr,
    Ord,
    Chr,
    // I/O and process
    Stdin,
    Args,
    ReadFile,
    WriteFile,
    Exit,
    Panic,
    // strings
    Split,
    SplitSep,
    Lines,
    Words,
    Trim,
    Upper,
    Lower,
    Replace,
    Starts,
    Ends,
    Chars,
    StrCount,
    StrFind,
    IsDigit,
    IsAlpha,
    IsAlnum,
    IsSpace,
    IsUpper,
    IsLower,
    // maps
    MapGet,
    Keys,
    Values,
    Items,
}

impl Builtin {
    /// The lambda instance this builtin calls per element, if any.
    pub fn lambda(self) -> Option<FnId> {
        use Builtin::*;
        match self {
            Task(TaskOp::Map(f) | TaskOp::Serve(f)) => Some(f),
            SumBy(f) | MinBy(f) | MaxBy(f) | SortBy(f) | MapF(f) | Filter(f) | Fold(f) | Any(f)
            | All(f) | CountBy(f) | FindBy(f) | GroupBy(f) => Some(f),
            _ => None,
        }
    }
}

/// The variable a place belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Root {
    Local(LocalId),
    Global(GlobalId),
}

impl TPlace {
    pub fn root(&self) -> Root {
        match &self.kind {
            TPlaceKind::Local(l) => Root::Local(*l),
            TPlaceKind::Global(g) => Root::Global(*g),
            TPlaceKind::Field(b, _) | TPlaceKind::Index(b, _) => b.root(),
        }
    }
}

/// A node met by [`visit_block`].
#[derive(Clone, Copy)]
pub enum Node<'a> {
    Expr(&'a TExpr),
    Stmt(&'a TStmt),
    Place(&'a TPlace),
}

/// Visit every statement, expression and place in a block, outermost first, including the blocks
/// of `if`, `match` and `??`. Lambda bodies are separate functions and are not entered.
pub fn visit_block<'a>(b: &'a TBlock, f: &mut dyn FnMut(Node<'a>)) {
    for s in &b.stmts {
        visit_stmt(s, f);
    }
    if let Some(v) = &b.value {
        visit_expr(v, f);
    }
}

pub fn visit_stmt<'a>(s: &'a TStmt, f: &mut dyn FnMut(Node<'a>)) {
    f(Node::Stmt(s));
    match s {
        TStmt::Expr(e) | TStmt::Return(Some(e)) => visit_expr(e, f),
        TStmt::Assign(p, e) | TStmt::Compound(p, _, e) => {
            visit_place(p, f);
            visit_expr(e, f);
        }
        TStmt::If(arms, els) => {
            for (c, b) in arms {
                visit_expr(c, f);
                visit_block(b, f);
            }
            if let Some(b) = els {
                visit_block(b, f);
            }
        }
        TStmt::While(c, b) => {
            visit_expr(c, f);
            visit_block(b, f);
        }
        TStmt::For(h, b) => {
            match h {
                TFor::Range {
                    start, end, step, ..
                } => {
                    visit_expr(start, f);
                    visit_expr(end, f);
                    if let Some(s) = step {
                        visit_expr(s, f);
                    }
                }
                TFor::List { list: e, .. }
                | TFor::Enumerate { list: e, .. }
                | TFor::Str { s: e, .. }
                | TFor::Keys { map: e, .. }
                | TFor::Items { map: e, .. }
                | TFor::Set { set: e, .. } => visit_expr(e, f),
            }
            visit_block(b, f);
        }
        TStmt::Match(e, arms) => {
            visit_expr(e, f);
            for a in arms {
                visit_block(&a.body, f);
            }
        }
        TStmt::Return(None) | TStmt::Break | TStmt::Continue => {}
    }
}

pub fn visit_place<'a>(p: &'a TPlace, f: &mut dyn FnMut(Node<'a>)) {
    f(Node::Place(p));
    match &p.kind {
        TPlaceKind::Field(b, _) => visit_place(b, f),
        TPlaceKind::Index(b, i) => {
            visit_place(b, f);
            visit_expr(i, f);
        }
        TPlaceKind::Local(_) | TPlaceKind::Global(_) => {}
    }
}

pub fn visit_expr<'a>(e: &'a TExpr, f: &mut dyn FnMut(Node<'a>)) {
    f(Node::Expr(e));
    match &e.kind {
        TExprKind::Interp(parts) => {
            for p in parts {
                if let TInterp::Val(v, _) = p {
                    visit_expr(v, f);
                }
            }
        }
        TExprKind::List(items)
        | TExprKind::Tuple(items)
        | TExprKind::Record(items)
        | TExprKind::Variant(_, items)
        | TExprKind::Call(_, items)
        | TExprKind::MakeClosure(items)
        | TExprKind::Builtin(_, items) => items.iter().for_each(|i| visit_expr(i, f)),
        TExprKind::Map(entries) => {
            for (k, v) in entries {
                visit_expr(k, f);
                visit_expr(v, f);
            }
        }
        TExprKind::Field(x, _)
        | TExprKind::TupleGet(x, _)
        | TExprKind::Unary(_, x)
        | TExprKind::ToFloat(x)
        | TExprKind::Convert(x, None)
        | TExprKind::Truthy(x)
        | TExprKind::MakeOk(x)
        | TExprKind::MakeErr(x)
        | TExprKind::Recover(x)
        | TExprKind::Try(x) => visit_expr(x, f),
        TExprKind::Binary(_, a, b)
        | TExprKind::And(a, b)
        | TExprKind::Or(a, b)
        | TExprKind::Index(a, b)
        | TExprKind::Convert(a, Some(b)) => {
            visit_expr(a, f);
            visit_expr(b, f);
        }
        TExprKind::Cond(c, a, b) => {
            visit_expr(c, f);
            visit_expr(a, f);
            visit_expr(b, f);
        }
        TExprKind::CallClosure(_, c, args) | TExprKind::CallFn(c, args) => {
            visit_expr(c, f);
            args.iter().for_each(|i| visit_expr(i, f));
        }
        TExprKind::MakeFn(_, x) => visit_expr(x, f),
        TExprKind::BuiltinMut(_, p, args) => {
            visit_place(p, f);
            args.iter().for_each(|i| visit_expr(i, f));
        }
        TExprKind::Slice(b, lo, hi) => {
            visit_expr(b, f);
            lo.iter().for_each(|x| visit_expr(x, f));
            hi.iter().for_each(|x| visit_expr(x, f));
        }
        TExprKind::If(arms, els) => {
            for (c, b) in arms {
                visit_expr(c, f);
                visit_block(b, f);
            }
            visit_block(els, f);
        }
        TExprKind::Match(s, arms) => {
            visit_expr(s, f);
            for a in arms {
                visit_block(&a.body, f);
            }
        }
        TExprKind::OrElse(x, b) => {
            visit_expr(x, f);
            visit_block(b, f);
        }
        TExprKind::Ref(p) => visit_place(p, f),
        TExprKind::Int(_)
        | TExprKind::Float(_)
        | TExprKind::Bool(_)
        | TExprKind::Str(_)
        | TExprKind::Unit
        | TExprKind::Local(_)
        | TExprKind::Global(_)
        | TExprKind::Capture(_)
        | TExprKind::EnvSelf => {}
    }
}
