//! Version only a bounded typed region walking one closed local string. The offset cache never
//! assumes an index stays monotone: a backwards request restarts from the original offset zero.
//! At a monotone access site, the bytes advanced are bounded by the source length.

use crate::ast::BinOp;
use crate::tir::*;
use crate::types::{Ty, TypeTable};

const MAX_NODES: u16 = 192;
const MAX_SITES: usize = 8;

pub(super) struct Plan<'a> {
    pub root: LocalId,
    sites: Vec<&'a TExpr>,
}

impl Plan<'_> {
    pub fn slot(&self, e: &TExpr) -> Option<usize> {
        self.sites.iter().position(|&site| std::ptr::eq(site, e))
    }
}

/// Satisfy the common counted-while shape, then check the entire region including nested
/// conditions and argument/target evaluation. No callback, recovery, global, aliasing reference,
/// escaping handle, or hidden binding may execute inside. Only selected string reads see the view.
pub(super) fn prove<'a>(
    t: &TypeTable,
    f: &TFn,
    cond: &'a TExpr,
    body: &'a TBlock,
) -> Option<Plan<'a>> {
    use TExprKind as E;
    let E::Binary(BinOp::Lt, counter, bound) = &cond.kind else {
        return None;
    };
    let E::Builtin(Builtin::Len, args) = &bound.kind else {
        return None;
    };
    let [src] = args.as_slice() else {
        return None;
    };
    let E::Local(root) = src.kind else {
        return None;
    };
    if !matches!(counter.kind, E::Local(_))
        || t.shallow(counter.ty) != Ty::INT
        || t.shallow(src.ty) != Ty::STR
        || f.env.is_some()
        || f.inout.iter().any(|v| *v)
    {
        return None;
    }
    let mut scan = Scan::new(t, root);
    scan.expr(cond)?;
    scan.block(body)?;
    // A bare repeated length loop is not worth cloning.
    (!scan.sites.is_empty()).then_some(Plan {
        root,
        sites: scan.sites,
    })
}

/// Descend through only the allowed node kinds. Returning None propagates immediately from
/// each child: a rejected effect or the first over-budget node never visits its descendants
/// or remaining siblings. This caps work per attempted loop, including deeply nested loops.
struct Scan<'t, 'a> {
    types: &'t TypeTable,
    root: LocalId,
    sites: Vec<&'a TExpr>,
    remaining: u16,
    #[cfg(test)]
    attempts: usize,
}

impl<'t, 'a> Scan<'t, 'a> {
    fn new(types: &'t TypeTable, root: LocalId) -> Self {
        Self {
            types,
            root,
            sites: Vec::new(),
            remaining: MAX_NODES,
            #[cfg(test)]
            attempts: 0,
        }
    }

    fn node(&mut self) -> Option<()> {
        #[cfg(test)]
        {
            self.attempts += 1;
        }
        self.remaining = self.remaining.checked_sub(1)?;
        Some(())
    }

    fn block(&mut self, b: &'a TBlock) -> Option<()> {
        for s in &b.stmts {
            self.stmt(s)?;
        }
        if let Some(e) = b.value.as_deref() {
            self.expr(e)?;
        }
        Some(())
    }

    fn stmt(&mut self, s: &'a TStmt) -> Option<()> {
        use TStmt as S;
        self.node()?;
        match s {
            S::Expr(e) => self.expr(e)?,
            S::Assign(p, e) | S::Compound(p, _, e) => {
                // Neither arm may install a special list representation in emitter state.
                if !matches!(self.types.shallow(p.ty), Ty::INT | Ty::BOOL | Ty::STR) {
                    return None;
                }
                self.place(p)?;
                self.expr(e)?;
            }
            S::If(arms, els) => {
                for (c, b) in arms {
                    self.expr(c)?;
                    self.block(b)?;
                }
                if let Some(b) = els {
                    self.block(b)?;
                }
            }
            S::While(c, b) => {
                self.expr(c)?;
                self.block(b)?;
            }
            S::Break | S::Continue => {}
            _ => return None,
        }
        Some(())
    }

    fn place(&mut self, p: &TPlace) -> Option<()> {
        self.node()?;
        matches!(p.kind, TPlaceKind::Local(l) if l != self.root).then_some(())
    }

    fn is_source(&self, e: &TExpr) -> bool {
        matches!(e.kind, TExprKind::Local(l) if l == self.root)
    }

    /// Only these direct source operands are exempt from the restriction on bare source reads.
    fn inspect_base(&mut self, e: &'a TExpr) -> Option<()> {
        if self.is_source(e) {
            self.node()
        } else {
            self.expr(e)
        }
    }

    fn site(&mut self, e: &'a TExpr) -> Option<()> {
        if self.sites.len() == MAX_SITES
            || self.types.shallow(e.ty) != Ty::INT
            || !matches!(e.kind, TExprKind::Int(_) | TExprKind::Local(_))
        {
            return None;
        }
        self.sites.push(e);
        Some(())
    }

    fn expr(&mut self, e: &'a TExpr) -> Option<()> {
        use TExprKind as E;
        self.node()?;
        match &e.kind {
            E::Index(s, i) => {
                if self.is_source(s) {
                    self.site(i)?;
                }
                self.inspect_base(s)?;
                self.expr(i)?;
            }
            E::Slice(s, lo, hi) => {
                let selected = self.is_source(s);
                self.inspect_base(s)?;
                for b in lo.as_deref().into_iter().chain(hi.as_deref()) {
                    if selected {
                        self.site(b)?;
                    }
                    self.expr(b)?;
                }
            }
            E::Builtin(Builtin::Len, args) => {
                if let [s] = args.as_slice() {
                    self.inspect_base(s)?;
                } else {
                    for x in args {
                        self.expr(x)?;
                    }
                }
            }
            E::Local(l) if *l == self.root => return None,
            E::Int(_) | E::Bool(_) | E::Str(_) | E::Unit | E::Local(_) => {}
            E::Interp(parts) => {
                // The lexer coalesces adjacent literals. This check also bounds work if a
                // synthesized malformed TIR ever supplies more parts than the grammar allows.
                if parts.len() > 2 * usize::from(self.remaining) + 1 {
                    return None;
                }
                for part in parts {
                    if let TInterp::Val(x, _) = part {
                        self.expr(x)?;
                    }
                }
            }
            E::Unary(_, x) | E::Truthy(x) => self.expr(x)?,
            E::Binary(_, a, b) | E::And(a, b) | E::Or(a, b) => {
                self.expr(a)?;
                self.expr(b)?;
            }
            E::Cond(c, a, b) => {
                self.expr(c)?;
                self.expr(a)?;
                self.expr(b)?;
            }
            E::Builtin(
                Builtin::IsDigit
                | Builtin::IsAlpha
                | Builtin::IsAlnum
                | Builtin::IsSpace
                | Builtin::IsLower
                | Builtin::IsUpper
                | Builtin::Ord
                | Builtin::ToStr,
                args,
            ) => {
                for x in args {
                    self.expr(x)?;
                }
            }
            E::BuiltinMut(Builtin::Push, p, args) => {
                self.place(p)?;
                for x in args {
                    self.expr(x)?;
                }
            }
            _ => return None,
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::Span;

    fn int() -> TExpr {
        TExpr {
            ty: Ty::INT,
            span: Span::default(),
            kind: TExprKind::Int(0),
        }
    }

    #[test]
    fn a_deep_suffix_stops_on_the_first_over_budget_node() {
        let mut deep = TBlock {
            stmts: vec![TStmt::Return(Some(int()))],
            value: None,
        };
        for _ in 0..(2 * MAX_NODES) {
            deep = TBlock {
                stmts: vec![TStmt::While(int(), deep)],
                value: None,
            };
        }
        let body = TBlock {
            stmts: vec![TStmt::While(int(), deep), TStmt::Expr(int())],
            value: Some(Box::new(int())),
        };
        let t = TypeTable::new();
        let mut scan = Scan::new(&t, 0);
        assert_eq!(scan.block(&body), None);
        assert_eq!(scan.attempts, usize::from(MAX_NODES) + 1);
        assert_eq!(scan.remaining, 0);
    }

    #[test]
    fn a_write_to_the_source_does_not_visit_the_rhs_or_following_nodes() {
        let body = TBlock {
            stmts: vec![
                TStmt::Assign(
                    TPlace {
                        ty: Ty::STR,
                        kind: TPlaceKind::Local(0),
                    },
                    int(),
                ),
                TStmt::Expr(int()),
            ],
            value: Some(Box::new(int())),
        };
        let t = TypeTable::new();
        let mut scan = Scan::new(&t, 0);
        assert_eq!(scan.block(&body), None);
        assert_eq!(scan.attempts, 2);
    }

    #[test]
    fn the_last_budgeted_node_is_still_allowed() {
        let body = TBlock {
            stmts: (0..(MAX_NODES / 2)).map(|_| TStmt::Expr(int())).collect(),
            value: None,
        };
        let t = TypeTable::new();
        let mut scan = Scan::new(&t, 0);
        assert_eq!(scan.block(&body), Some(()));
        assert_eq!(scan.attempts, usize::from(MAX_NODES));
        assert_eq!(scan.remaining, 0);
    }
}
