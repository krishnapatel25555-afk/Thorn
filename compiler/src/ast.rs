//! Abstract syntax tree produced by the parser.
//!
//! Every expression carries a `NodeId` that is unique within the program; the type checker uses
//! it to find lambdas and to remember inference results between passes.

use crate::diag::Span;

pub type NodeId = u32;

#[derive(Debug, Default)]
pub struct Program {
    pub bindings: Vec<crate::native::Binding>,
    pub fns: Vec<FnDef>,
    pub types: Vec<TypeDef>,
    /// Top-level statements, in order: the body of the program.
    pub main: Block,
    /// `use name` lines (v1): the modules this file imports, in order.
    pub uses: Vec<Use>,
    /// In a program merged from modules (v1), spans before this offset are in the main file and
    /// the rest in modules; 0 for a program of one file.
    pub main_end: u32,
    /// Import lists of merged module files by source start offset, sorted by that offset.
    /// The main file retains its own list in `uses`.
    pub module_uses: Vec<(u32, Vec<Use>)>,
}

/// `use lib.geo` or `use lib.geo as g` (v1).
#[derive(Debug, Clone)]
pub struct Use {
    /// The module's path, `lib.geo`: the file `lib/geo.th` in the main file's folder.
    pub path: String,
    /// The name this file uses for the module: the path's last part, or the name after `as`.
    pub alias: String,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FnDef {
    pub name: String,
    pub span: Span,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: Block,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Option<TypeExpr>,
    pub span: Span,
    /// `&name` (v1): the function changes the caller's variable in place.
    pub inout: bool,
}

#[derive(Debug, Clone)]
pub struct TypeDef {
    pub name: String,
    pub span: Span,
    pub kind: TypeDefKind,
}

#[derive(Debug, Clone)]
pub enum TypeDefKind {
    Record(Vec<FieldDef>),
    Enum(Vec<VariantDef>),
}

#[derive(Debug, Clone)]
pub struct FieldDef {
    pub name: String,
    pub ty: Option<TypeExpr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct VariantDef {
    pub name: String,
    pub fields: Vec<FieldDef>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum TypeExpr {
    Named(String, Span),
    List(Box<TypeExpr>),
    Map(Box<TypeExpr>, Box<TypeExpr>),
    Set(Box<TypeExpr>),
    Tuple(Vec<TypeExpr>),
    /// `T!E` (v1): a `T`, or an error `E`.
    Result(Box<TypeExpr>, Box<TypeExpr>),
    /// `(A,B)->R` or `A->R` (v1): a function value.
    Fn(Vec<TypeExpr>, Box<TypeExpr>),
}

#[derive(Debug, Clone, Default)]
pub struct Block {
    pub stmts: Vec<Stmt>,
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub span: Span,
    pub kind: StmtKind,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Expr(Expr),
    /// `target = value` or `target op= value`.
    Assign {
        target: Expr,
        op: Option<BinOp>,
        value: Expr,
    },
    /// `a, b = value`; in v1 the targets may also be places, `xs[i], xs[j] = value`
    Destructure {
        targets: Vec<Expr>,
        value: Expr,
    },
    While {
        cond: Expr,
        body: Block,
    },
    For {
        vars: Vec<(String, Span)>,
        iter: Expr,
        body: Block,
    },
    Break,
    Continue,
    Return(Option<Expr>),
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub id: NodeId,
    pub span: Span,
    pub kind: ExprKind,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    /// v1: `()`, the value of a function that returns nothing (`Ok(())`)
    Unit,
    Int(i128),
    Float(f64),
    Bool(bool),
    Str(Vec<StrPiece>),
    Name(String),
    /// `_` inside a lambda.
    Placeholder,
    List(Vec<Expr>),
    Map(Vec<(Expr, Expr)>),
    Tuple(Vec<Expr>),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `f(args)`: callee is a name.
    Call {
        name: String,
        name_span: Span,
        args: Vec<Expr>,
    },
    /// A value with a written type, from `x:[int]=[]`.
    Annotate(Box<Expr>, TypeExpr),
    /// Calling a function value that is not a plain name: `mk(2)(7)`, `fs[0](x)`, `_(x)`.
    Apply {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// `recv.name` (args = None) or `recv.name(args)`.
    Method {
        recv: Box<Expr>,
        name: String,
        name_span: Span,
        args: Option<Vec<Expr>>,
    },
    Index(Box<Expr>, Box<Expr>),
    Slice(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>),
    /// `{body}`, `{_*2}` or `{a,b->body}`; `params` is None when the parameter list is implicit.
    Lambda {
        params: Option<Vec<(String, Span)>>,
        body: Box<Expr>,
    },
    If {
        arms: Vec<(Expr, Block)>,
        els: Option<Block>,
    },
    Match {
        scrut: Box<Expr>,
        arms: Vec<MatchArm>,
    },
    /// `x?` (v1): the success value of `x`, or return its error from the function.
    Try(Box<Expr>),
    /// `x??y` (v1): the success value of `x`, or the fallback, a one-statement block that is
    /// an expression, `break`, `continue` or `return`.
    OrElse(Box<Expr>, Box<Block>),
    /// `&place` (v1): an argument the callee changes in place.
    Ref(Box<Expr>),
}

#[derive(Debug, Clone)]
pub enum StrPiece {
    Lit(String),
    Expr(Expr, Option<String>),
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pat: Pattern,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    Wild(Span),
    Bind(String, Span),
    Int(i128, Span),
    Str(String, Span),
    Bool(bool, Span),
    Variant(String, Vec<Pattern>, Span),
    Tuple(Vec<Pattern>, Span),
    /// `[a,b]`: a list of exactly that many elements.
    List(Vec<Pattern>, Span),
    Or(Vec<Pattern>, Span),
}

impl Pattern {
    pub fn span(&self) -> Span {
        match self {
            Pattern::Wild(s)
            | Pattern::Bind(_, s)
            | Pattern::Int(_, s)
            | Pattern::Str(_, s)
            | Pattern::Bool(_, s)
            | Pattern::Variant(_, _, s)
            | Pattern::Tuple(_, s)
            | Pattern::List(_, s)
            | Pattern::Or(_, s) => *s,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Mod,
    Pow,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Or,
    In,
    NotIn,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    /// Wrapping arithmetic (v1): `+%` `-%` `*%` `<<%`.
    WAdd,
    WSub,
    WMul,
    WShl,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        use BinOp::*;
        match self {
            Add => "+",
            Sub => "-",
            Mul => "*",
            Div => "/",
            FloorDiv => "//",
            Mod => "%",
            Pow => "**",
            Eq => "==",
            Ne => "!=",
            Lt => "<",
            Gt => ">",
            Le => "<=",
            Ge => ">=",
            And => "&&",
            Or => "||",
            In => "in",
            NotIn => "!in",
            BitAnd => "&",
            BitOr => "|",
            BitXor => "^",
            Shl => "<<",
            Shr => ">>",
            WAdd => "+%",
            WSub => "-%",
            WMul => "*%",
            WShl => "<<%",
        }
    }
}
