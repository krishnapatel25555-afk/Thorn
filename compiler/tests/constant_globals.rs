//! Top-level numbers assigned once from a literal, before anything could read them, are read as
//! that literal. Behavior is covered by the golden test `const_globals`.
use thorn::{compile_to_c, diag::Source, Options};

/// The divisor `f` passes to `rt_mod`, as the C has it.
fn divisor(code: &str, v1: bool) -> String {
    let mut s = Source::new("consts.th", code);
    let c = compile_to_c(&mut s, Options { v1 }).unwrap();
    let body = &c[c.find("/* ---- types ---- */").expect("program part")..];
    let call = body
        .lines()
        .find(|l| l.contains("rt_mod("))
        .expect("no rt_mod");
    call[call.find("rt_mod(").unwrap()..]
        .split(", ")
        .nth(1)
        .unwrap()
        .to_string()
}

#[test]
fn reads_a_literal_assigned_once() {
    for p in [
        "B=1000\nf(x)=x%B\nprint(f(7777))\n",
        "xs=[3,1,2]\nB=1000\nys=xs.map{_*2}\nf(x)=x%B\nprint(ys,f(7777))\n",
        "A=2\nB=1000\nf(x)=x%B+A\nprint(f(7777))\n",
    ] {
        for v1 in [false, true] {
            assert_eq!(divisor(p, v1), "INT64_C(1000)", "{p:?}");
        }
    }
}

#[test]
fn keeps_a_variable_that_might_be_read_first_or_changes() {
    for (p, v1) in [
        ("B=1000\nB+=1\nf(x)=x%B\nprint(f(7777))\n", false),
        (
            "B=1000\nadd(&b)=b+=1\nadd(&B)\nf(x)=x%B\nprint(f(7777))\n",
            true,
        ),
        (
            "xs=[3,1,2]\nys=xs.map{_*2}\nB=1000\nf(x)=x%B\nprint(ys,f(7777))\n",
            false,
        ),
        (
            "xs=[3,1,2]\nxs.sort{-_}\nB=1000\nf(x)=x%B\nprint(xs,f(7777))\n",
            false,
        ),
        (
            "g()=1\nprint(g())\nB=1000\nf(x)=x%B\nprint(f(7777))\n",
            false,
        ),
        ("A=2\nm=A*3\nB=1000\nf(x)=x%B+A\nprint(f(7777),m)\n", false),
        ("n=int(\"5\")\nB=n*200\nf(x)=x%B\nprint(f(7777))\n", false),
    ] {
        let d = divisor(p, v1);
        assert!(d.starts_with('g'), "read as a constant: {p:?} gives {d}");
    }
}
