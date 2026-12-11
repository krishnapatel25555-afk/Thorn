//! Non-allocating classifier tests for the precondition used before hashing or casting.
use std::process::Command;
use thorn::driver::{build_cached, CCompiler};

#[test]
fn signed_conversion_domain() {
    let c = concat!(
        include_str!("../runtime/thorn_rt.h"),
        r#"
int main(void) {
    return !(rt_fits_i64(-0x1p63) && rt_fits_i64(nextafter(0x1p63, 0)) &&
             !rt_fits_i64(0x1p63) && !rt_fits_i64(nextafter(-0x1p63, -INFINITY)) &&
             !rt_fits_i64(NAN) && !rt_fits_i64(INFINITY) && !rt_fits_i64(-INFINITY) &&
             hash_float(-0.0) == hash_float(0.0) && hash_float(7.0) == hash_int(7));
}
"#
    );
    let exe = build_cached(c, &CCompiler::find().unwrap(), "-O2").unwrap();
    assert!(Command::new(&exe).status().unwrap().success());
}
