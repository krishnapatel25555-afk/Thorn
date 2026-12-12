//! An immutable local enables checked cursor code, mutating or escaping does not.
use thorn::{compile_to_c, diag::Source, Options};

const GATE: &str = "if (rt_unicode_view(&uview";

fn emitted(src: &str, v1: bool) -> String {
    compile_to_c(&mut Source::new("walk.th", src), Options { v1 }).unwrap()
}

#[test]
fn bounded_unicode_walk_keeps_the_three_checked_read_forms() {
    let src = "walk(s)=\n i=0;j=-1;r=\"\"\n while i<s.len:\n  if s[i]==s[j]:c=s[i];r+=c\n  r+=s[i:j]\n  i+=1\n r\nprint(walk(stdin))\n";
    for v1 in [false, true] {
        let c = emitted(src, v1);
        assert_eq!(c.matches(GATE).count(), 1);
        let program = c.split_once("/* ---- program ---- */").unwrap().1;
        for read in [
            "rt_unicode_ch(&uview",
            "rt_unicode_at(&uview",
            "rt_unicode_slice(&uview",
            "rt_ch_at(",
            "str_at(",
            "str_slice(",
        ] {
            assert!(program.contains(read), "missing {read}");
        }
    }
}

#[test]
fn mutable_escaping_and_failing_operands_stay_ordinary() {
    let prefix = "walk(s)=\n i=0;j=-1;r=\"\";xs=[]\n while i<s.len:\n";
    let suffix = "  i+=1\n r\nprint(walk(stdin))\n";
    for (bad, v1) in [
        ("  r+=s[i]\n  s=\"changed\"\n", false),
        ("  r+=s[i]\n  xs.push(s)\n", false),
        ("  r+=s[i]\n  r+=s[j]??\"handled\"\n", true),
        ("  r+=s[i]\n  if i>1:return r\n", false),
    ] {
        assert!(!emitted(&format!("{prefix}{bad}{suffix}"), v1).contains(GATE));
    }
    let callback = "f(x)=x+\"!\"\nwalk(s)=\n i=0;r=\"\"\n while i<s.len:\n  r=f(s[i])\n  i+=1\n r\nprint(walk(stdin))\n";
    let inout = "walk(s,&q)=\n i=0;r=\"\"\n while i<s.len:\n  r+=s[i]\n  q=\"changed\"\n  i+=1\n r\ns=stdin\nprint(walk(s,&s))\n";
    assert!(!emitted(callback, false).contains(GATE));
    assert!(!emitted(inout, true).contains(GATE));
}
