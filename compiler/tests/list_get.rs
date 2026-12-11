//! Keep the checked index ahead of the list data access in generated C.
use thorn::{compile_to_c, diag::Source, Options};

#[test]
fn list_get_checks_before_access() {
    for v1 in [false, true] {
        let mut src = Source::new("list_get.th", "xs=[10,20]\ni=1\nprint(xs[i])\n");
        let c = compile_to_c(&mut src, Options { v1 }).unwrap();
        let mut lines = c.lines();
        lines
            .find(|line| {
                line.starts_with("static inline int64_t get_") && line.contains("int line) {")
            })
            .expect("generated integer list getter");
        let check = lines.next().unwrap();
        assert!(check.starts_with("    i = rt_index(i, len_") && check.ends_with("(l), line);"));
        assert_eq!(lines.next(), Some("    return l->data[i];"));
    }
}
