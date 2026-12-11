//! A private filtered character list may not escape mirrored equality.
use thorn::{compile_to_c, diag::Source, Options};

fn lowered(src: &str, v1: bool) -> bool {
    let mut src = Source::new("mirror.th", src);
    compile_to_c(&mut src, Options { v1 })
        .unwrap()
        .contains("/* closed filtered mirrored equality */")
}

#[test]
fn private_total_filter_can_be_replaced() {
    for v1 in [false, true] {
        assert!(lowered(
            "s=stdin\na=s.lower.chars.filter{_.isalnum}\nprint(a==a.rev?\"yes\":\"no\")",
            v1
        ));
        assert!(lowered(
            "s=stdin\na=s.upper.chars.filter{_.isalpha}\nprint(a.rev==a)",
            v1
        ));
        assert!(lowered(
            "s=stdin\na=s.chars.filter{_.isdigit}\nif a==a.rev:print(1)",
            v1
        ));
        assert!(lowered(
            "s=stdin\na=s.chars.filter{_.isalpha}\nb=a==a.rev\nprint(b)",
            v1
        ));
    }
}

#[test]
fn escapes_and_observable_callbacks_keep_the_list() {
    for v1 in [false, true] {
        let p = "s=stdin\na=s.lower.chars.filter{_.isalnum}\n";
        assert!(!lowered(&format!("{p}print(a==a.rev)\nprint(a.len)"), v1));
        assert!(!lowered(&format!("{p}print(a==a.rev)\na=[\"b\"]"), v1));
        assert!(!lowered(&format!("{p}b=a\nprint(a==b.rev)"), v1));
        assert!(!lowered(
            "class(c)=\n print(c)\n c.isalnum\ns=stdin\na=s.lower.chars.filter{class(_)}\nprint(a==a.rev)",
            v1
        ));
        assert!(!lowered(
            "want=stdin\ns=\"aba\"\na=s.chars.filter{_==want}\nprint(a==a.rev)",
            v1
        ));
    }
    assert!(!lowered(
        "f(&s)=\n a=s.chars.filter{_.isalnum}\n a==a.rev\nz=stdin\nprint(f(&z))",
        true
    ));
}
