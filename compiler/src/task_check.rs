//! A worker may use its message, copied scalar environment, task controls and
//! worker-local data. Check the resolved call graph, not names or annotations.
use crate::diag::{Diag, Result};
use crate::tir::*;
use crate::types::{TyKind, TypeTable};
use std::collections::HashSet;

pub fn check(types: &TypeTable, fns: &[TFn]) -> Result<()> {
    let mut seen = HashSet::new();
    let mut work = Vec::new();
    let mut error = None;
    for f in fns {
        visit_block(&f.body, &mut |n| {
            let Node::Expr(TExpr {
                kind: TExprKind::Builtin(Builtin::Task(TaskOp::Map(id) | TaskOp::Serve(id)), args),
                ..
            }) = n
            else {
                return;
            };
            let job = &args[4];
            if types.is_managed(job.ty) || !matches!(types.kind(job.ty), TyKind::Closure(_)) {
                error.get_or_insert_with(|| Diag::new(job.span, "a task needs an exact function with no managed captures")
                    .help("pass a named function or a lambda capturing only scalar data; send strings as messages"));
            }
            if !matches!(
                types.kind(fns[*id as usize].ret),
                TyKind::Str | TyKind::Result(crate::types::Ty::STR, crate::types::Ty::STR)
            ) {
                error.get_or_insert_with(|| {
                    Diag::new(job.span, "a worker must return str or str!str")
                });
            }
            work.push(*id);
        });
    }
    while let Some(id) = work.pop() {
        if !seen.insert(id) {
            continue;
        }
        let f = &fns[id as usize];
        visit_block(&f.body, &mut |node| {
            if error.is_some() {
                return;
            }
            let (where_, reason) = match node {
                Node::Place(p) if matches!(p.root(), Root::Global(_)) => {
                    (f.span, "access a global place")
                }
                Node::Expr(e) => {
                    use TExprKind::*;
                    let reason = match &e.kind {
                        Global(_) => "read a top-level value",
                        CallFn(..) => "call a dynamic function",
                        Call(id, _) | CallClosure(id, ..) => {
                            work.push(*id);
                            return;
                        }
                        Builtin(b, _) => {
                            use crate::tir::Builtin as B;
                            match b {
                                B::Native(_) => "call host or native code",
                                B::Task(TaskOp::Map(_) | TaskOp::Serve(_)) => {
                                    "start another worker scope"
                                }
                                B::Print | B::ReadFile | B::WriteFile | B::Stdin | B::Args => {
                                    "use process I/O or arguments"
                                }
                                B::Exit | B::Panic => {
                                    "exit or panic (including implicit list unpacking checks)"
                                }
                                _ => {
                                    work.extend(b.lambda());
                                    return;
                                }
                            }
                        }
                        _ => return,
                    };
                    (e.span, reason)
                }
                _ => return,
            };
            error =
                Some(Diag::new(where_, format!("a task cannot {reason}")).help(
                    "keep effects in the owner; use worker-local values and return data or Err",
                ));
        });
    }
    error.map_or(Ok(()), Err)
}
