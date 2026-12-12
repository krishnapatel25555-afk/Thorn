//! Source-general ASCII sort join recognition and the ordinary fallback.
use thorn::{compile_to_c, diag::Source, Options};

const MARKER: &str = "#if !defined(THORN_NO_ASCII_SORT_JOIN)";

fn c(source: &str, v1: bool) -> String {
    compile_to_c(&mut Source::new("key.th", source), Options { v1 }).unwrap()
}

#[test]
fn recognizes_a_borrowed_key_in_both_modes() {
    for v1 in [false, true] {
        for suffix in [".join", ".join(\"\")"] {
            let body = format!("canonical(x)=x.chars.sort{suffix}\nprint(canonical(stdin))\n");
            let code = c(&body, v1);
            assert_eq!(code.matches(MARKER).count(), 1);
            let fast = code.split_once(MARKER).unwrap().1;
            assert!(fast.contains("->ascii == 1") && fast.contains("->len <= 16"));
            let fallback = fast.split_once("#endif").unwrap().1;
            assert!(fallback.contains("pieces_char_") && fallback.contains("sort_own_"));
        }
    }
}

#[test]
fn leaves_observable_or_other_sort_and_join_shapes_alone() {
    for v1 in [false, true] {
        for code in [
            "print(stdin.chars.sort.join)\n",
            "key(x)=x.chars.sort.join(\":\")\nprint(key(stdin))\n",
            "key(x)=x.chars.sort{ord(_)}.join\nprint(key(stdin))\n",
            "relay(x)=x\nkey(x)=relay(x).chars.sort.join\nprint(key(stdin))\n",
            "key(x)=\n  print(\"before\")\n  x.chars.sort.join\nprint(key(stdin))\n",
        ] {
            assert!(!c(code, v1).contains(MARKER), "{code}");
        }
    }
    assert!(!c(
        "key(&x:str)=x.chars.sort.join\ns=stdin\nprint(key(&s))\n",
        true
    )
    .contains(MARKER));
}
