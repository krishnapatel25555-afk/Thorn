//! Only a closed, contiguous Boolean-mask fold can use its checked word arm.
use thorn::{compile_to_c, diag::Source, Options};

const MARK: &str = "folded bool mask word count and index sum";

fn emits(src: &str, v1: bool) -> String {
    compile_to_c(&mut Source::new("mask.th", src), Options { v1 }).unwrap()
}

#[test]
fn closed_ascending_mask_measures_can_take_the_word_arm() {
    for (range, read) in [
        ("range(100)", "s[_]"),
        ("range(0,99)", "s[_]"),
        ("range(0,99,1)", "i->s[i]"),
    ] {
        let src = format!("s=[true]*100\np={range}.filter{{{read}}}\nprint(p.len,p.sum)\n");
        for v1 in [false, true] {
            let c = emits(&src, v1);
            assert_eq!(c.matches(MARK).count(), 1);
            assert!(c.contains("INT64_C(16384)"));
            assert!(c.contains("if (!mask_fold_done) {"));
            assert!(c.contains("rt_range_next("));
        }
    }
}

#[test]
fn do_not_optimize_nonunit_or_observable_filters() {
    for (r, f, out) in [
        ("range(1,99)", "s[_]", "p.len,p.sum"),
        ("range(-1,99)", "s[_]", "p.len,p.sum"),
        ("range(0*n,99)", "s[_]", "p.len,p.sum"),
        ("range(98,0,-1)", "s[_]", "p.len,p.sum"),
        ("range(0,99,2)", "s[_]", "p.len,p.sum"),
        ("range(0,99,n)", "s[_]", "p.len,p.sum"),
        ("range(0,99)", "s[_+1]", "p.len,p.sum"),
        ("range(0,99)", "s[_]&&check(_)", "p.len,p.sum"),
        ("range(0,99)", "s[_]", "p.len"),
        ("range(0,99)", "s[_]", "p[0],p.len,p.sum"),
    ] {
        let src = format!("check(x)=x<100\ns=[true]*100\nn=1\np={r}.filter{{{f}}}\nprint({out})\n");
        for v1 in [false, true] {
            assert!(!emits(&src, v1).contains(MARK), "{src}");
        }
    }
}
