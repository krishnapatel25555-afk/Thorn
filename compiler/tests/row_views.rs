//! Code-generation coverage for rectangular row-rotation views.
use thorn::{compile_to_c, diag::Source, Options};

const ROTATE: &str =
    "m=[[1,2,3],[4,5,6]]\nout=[]\nwhile m:\n out+=m[0]\n m=m[1:].transpose.rev\nprint(out,m)\n";

fn emit(src: &str, v1: bool) -> String {
    compile_to_c(&mut Source::new("row_view.th", src), Options { v1 }).unwrap()
}

#[test]
fn rectangular_rotation_has_a_guarded_view() {
    for v1 in [false, true] {
        let c = emit(ROTATE, v1);
        assert!(c.contains("rv_rect"));
        assert!(c.contains("transpose_"), "ordinary fallback");
    }
}

#[test]
fn observing_intermediate_matrix_keeps_ordinary_lowering() {
    let observed = ROTATE.replace(" out+=m[0]", " print(m)\n out+=m[0]");
    for v1 in [false, true] {
        let c = emit(&observed, v1);
        assert!(!c.contains("rv_rect"));
        assert!(c.contains("transpose_"));
    }
}
