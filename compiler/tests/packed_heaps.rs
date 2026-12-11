//! Ensure compact integer pair heaps never change the normal list representation.
use thorn::{compile_to_c, diag::Source, Options};

fn packed(src: &str, v1: bool) -> bool {
    let mut s = Source::new("packed.th", src);
    let c = compile_to_c(&mut s, Options { v1 }).unwrap();
    c.split("/* ---- program ---- */")
        .last()
        .unwrap()
        .contains("hp_pop_")
}

#[test]
fn only_private_heaps_can_be_packed() {
    let prefix = "q=[(0,0)]\nq.heappush((2,4))\n";
    for v1 in [false, true] {
        assert!(packed(&format!("{prefix}print(q.heappop)"), v1));
        assert!(!packed(&format!("{prefix}r=q\nprint(r,q.heappop)"), v1));
        assert!(!packed("q=[(0,0),(1,2)]\nprint(q.heappop)\n", v1));
        assert!(!packed("q=[(0,1.0)]\nprint(q.heappop)\n", v1));
    }
}
