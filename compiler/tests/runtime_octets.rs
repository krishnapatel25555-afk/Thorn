//! Byte scans and string comparison expect the first byte in the low bits on every target.
use std::process::Command;
use thorn::driver::{build_cached, CCompiler};

#[test]
fn first_byte_is_least_significant() {
    let c = concat!(
        include_str!("../runtime/thorn_rt.h"),
        r#"
int main(void) {
    return rt_r8("ABCDEFGH") != UINT64_C(0x4847464544434241);
}
"#
    );
    let exe = build_cached(c, &CCompiler::find().unwrap(), "-O2").unwrap();
    assert!(Command::new(&exe).status().unwrap().success());
}
