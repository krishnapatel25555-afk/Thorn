//! Check overflow guards as arithmetic on counters, without allocating extreme sizes
//! or relying on the normal allocator, overcommit, or a particular address width.
use std::process::Command;
use thorn::driver::{build_cached, CCompiler};

#[test]
fn size_helpers_reject_unrepresentable_results() {
    let c = concat!(
        include_str!("../runtime/thorn_rt.h"),
        r#"
int main(int argc, char **argv) {
    if (argc == 1) {
        if (rt_array_bytes(24, 3, 4) != 36 || rt_array_bytes(9, 0, 8) != 9) return 1;
        if (rt_grow(4, 5) != 6 || rt_grow(INT64_MAX-1, INT64_MAX) != INT64_MAX) return 2;
        if (utf8_bounded_width('a', 4) != 1 || utf8_bounded_width(0xe2, 2) != 2) return 3;
        return 0;
    }
    if (argv[1][0] == 'h') (void)rt_array_bytes(SIZE_MAX, 1, 1);
    if (argv[1][0] == 'm') (void)rt_array_bytes(0, SIZE_MAX, 2);
    if (argv[1][0] == 'l') (void)rt_len_add(INT64_MAX, 1);
    return 4;
}
"#
    );
    let exe = build_cached(c, &CCompiler::find().unwrap(), "-O2").unwrap();
    assert!(Command::new(&exe).status().unwrap().success());
    for case in ["header", "multiply", "length"] {
        let r = Command::new(&exe).arg(case).output().unwrap();
        assert_eq!(r.status.code(), Some(101), "{case}");
        assert!(String::from_utf8_lossy(&r.stderr).contains("out of memory"));
    }
}
