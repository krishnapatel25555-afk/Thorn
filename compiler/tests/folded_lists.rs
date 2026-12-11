//! Which local lists are only measured, so folded instead of built (codegen/folds.rs). The same
//! results either way are covered by the golden tests `fold_*`.
use thorn::{compile_to_c, diag::Source, Options};

const MARK: &str = "/* folded list */";

fn folded(code: &str, v1: bool) -> bool {
    let mut s = Source::new("fold.th", code);
    compile_to_c(&mut s, Options { v1 }).unwrap().contains(MARK)
}

#[test]
fn measured_lists_are_folded() {
    for p in [
        "n=9\np=range(n).filter{_%2==0}\nprint(p.len,p.sum)\n",
        "xs=[1,2,3]\nq=xs.map{_*_}\nprint(q.sum)\n",
        "xs=[1.5,2.5]\nq=xs.map{_/2}\nprint(len(q),q.sum)\n",
        "f(n)=\n p=range(n).filter{_>2}\n p.len+p.sum\nprint(f(5))\n",
        "for k in range(3):\n p=range(k).map{_+k}\n if p.len>0:print(p.sum)\n",
    ] {
        assert!(folded(p, false), "expected a folded list: {p}");
        assert!(folded(p, true), "expected a folded list in v1: {p}");
    }
}

#[test]
fn other_uses_build_the_list() {
    for p in [
        // used otherwise: printed, walked, indexed, copied, captured, changed
        "p=range(5).filter{_>1}\nprint(p.len,p)\n",
        "p=range(5).filter{_>1}\nfor x in p:print(x)\nprint(p.sum)\n",
        "p=range(5).filter{_>1}\nprint(p[0],p.len)\n",
        "p=range(5).filter{_>1}\nq=p\nprint(q.len,p.len)\n",
        "p=range(5).filter{_>1}\nprint([1].map{p.len+_})\n",
        "p=range(5).filter{_>1}\np.push(9)\nprint(p.sum)\n",
        "p=range(5).filter{_>1}\np+=[1]\nprint(p.sum)\n",
        // assigned twice, or by something other than filter or map
        "p=range(5).filter{_>1}\np=range(2).map{_}\nprint(p.sum)\n",
        "p=[1,2,3]\nprint(p.len,p.sum)\n",
        // a use outside the block after the assignment
        "p=range(0).map{_}\nfor i in range(2):\n print(p.len)\n p=range(i).map{_}\n",
        "if true:\n p=range(3).map{_}\nprint(p.sum)\n",
        // a list of strings has no sum to fold
        "p=[\"a\"].filter{_!=\"\"}\nprint(p.len)\n",
    ] {
        assert!(!folded(p, false), "unexpected folded list: {p}");
    }
}
