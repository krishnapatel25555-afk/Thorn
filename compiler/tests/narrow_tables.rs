//! Which local int lists become narrow tables. Native behavior, the same results either way, is
//! covered by the golden tests `narrow_*`.
use thorn::{compile_to_c, diag::Source, Options};

fn narrow(code: &str, v1: bool) -> bool {
    let mut s = Source::new("narrow.th", code);
    compile_to_c(&mut s, Options { v1 })
        .unwrap()
        .contains("RtNarrow v")
}

#[test]
fn indexed_tables_are_narrow() {
    for p in [
        "t=[0]*5000\nt[3]=4\nt[3]+=1\nprint(t[3],len(t))\n",
        "n=5\nt=[-1]*(n+1)\nt[n]=n\nprint(t[n])\n",
        "f(n)=\n c=[0]*n\n for i in range(n):c[i]=i*i\n c[n-1]\nprint(f(4))\n",
        "t=[0]*3\nk=0\nwhile k<2:\n t=[k]*5000\n k+=1\nprint(t[0])\n",
    ] {
        assert!(narrow(p, false), "expected a narrow table: {p}");
        assert!(narrow(p, true), "expected a narrow table in v1: {p}");
    }
}

#[test]
fn other_uses_keep_the_list() {
    for p in [
        "t=[0]*3\nprint(t)\n",
        "t=[0]*3\nfor x in t:print(x)\n",
        "t=[0]*3\nu=t\nu[0]=1\nprint(t[0],u[0])\n",
        "t=[0]*3\nt.push(1)\nprint(t[3])\n",
        "t=[0]*3\nprint(t.sum)\n",
        "t=[0]*3\nprint([1,2].map{t[_]})\n",
        "f(x)=x[0]\nt=[0]*3\nprint(f(t))\n",
        "f()=\n t=[0]*3\n t\nprint(f()[0])\n",
        "t=[1,2,3]\nt[0]=5\nprint(t[0])\n",
        "t=[0]*3\nt=[1,2]\nprint(t[0])\n",
        "t=[0]*3\nt[0]/=2\nprint(t[0])\n",
        "t=[0.5]*3\nt[0]=1.5\nprint(t[0])\n",
        "t=[0]*3\nt[t.pop]=1\nprint(t[0])\n",
        // made only at small constant sizes: nothing to save
        "t=[0]*9\nt[3]=4\nt[3]+=1\nprint(t[3],len(t))\n",
        "t=[0]*3\nk=0\nwhile k<2:\n t=[k]*4096\n k+=1\nprint(t[0])\n",
    ] {
        assert!(!narrow(p, false), "unexpected narrow table: {p}");
    }
    for p in [
        "f(&x)=\n x[0]=1\n 0\nt=[0]*3\nprint(f(&t),t[0])\n",
        "t=[0]*3\nprint(t[5]??7)\n",
    ] {
        assert!(!narrow(p, true), "unexpected narrow table in v1: {p}");
    }
}
