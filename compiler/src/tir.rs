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
    Int(i64),
    Str(String),
    Bool(bool),
    Variant(u32, Vec<TPat>),
    Tuple(Vec<TPat>),
    /// A list of exactly this many elements.
    List(Vec<TPat>),
    Or(Vec<TPat>),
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
    Int(i64),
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
    /// Non-bool value used as a condition (non-zero / non-empty).
    Truthy(Box<TExpr>),
    Call(FnId, Vec<TExpr>),
    /// Build a closure value from its captured values (type is the closure type).
    MakeClosure(Vec<TExpr>),
    /// Call the lambda instance `FnId` with the closure value as environment.
    CallClosure(FnId, Box<TExpr>, Vec<TExpr>),
    Builtin(Builtin, Vec<TExpr>),
    /// A builtin that mutates a place (`xs.push(v)`, `m.pop(k)`, `s.add(x)`).
    BuiltinMut(Builtin, TPlace, Vec<TExpr>),
    Index(Box<TExpr>, Box<TExpr>),
    Slice(Box<TExpr>, Option<Box<TExpr>>, Option<Box<TExpr>>),
    If(Vec<(TExpr, TBlock)>, TBlock),
    Match(Box<TExpr>, Vec<TArm>),
}

/// Builtin operations. Variants carrying a `FnId` call that lambda instance per element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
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
