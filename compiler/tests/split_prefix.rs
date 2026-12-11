//! A closed fixed-prefix split may skip the list; other consumers remain ordinary.
use thorn::{compile_to_c, diag::Source, Options};

fn active(s: &str, v1: bool) -> bool {
    let mut src = Source::new("prefix.th", s);
    compile_to_c(&mut src, Options { v1 })
        .unwrap()
        .contains("one-byte split prefix")
}

#[test]
fn only_closed_fixed_byte_split_uses_are_lowered() {
    for v1 in [false, true] {
        assert!(active(
            "p=\"a,b,c\".split(\",\")\ns=p[2:].join(\",\")\nprint(p[0],p[1],s)\n",
            v1
        ));
        assert!(!active(
            "p=\"a,b,c\".split(\",\")\ns=p[2:].join(\",\")\nprint(p.len,s)\n",
            v1
        ));
        assert!(!active(
            "p=\"a,b,c\".split(\",\")\nprint(p[2:].join(\",\"))\n",
            v1
        ));
        assert!(!active(
            "p=\"a,b,c\".split(\",\")\ns=p[2:].join(\"|\")\nprint(p[1],s)\n",
            v1
        ));
    }
}
