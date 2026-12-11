//! A separable checked integer stencil is recognized by the typed expression, not its names.
use thorn::{compile_to_c, diag::Source, Options};

const GRID: &str = r#"nearby_cell(g,r,c)=
 acc=0
 for i in range(r-2,r+3):
  for j in range(c-1,c+2):
   if (i!=r||j!=c)&&i>=0&&j>=0&&i<g.len&&j<g[0].len:acc+=g[i][j]
 acc==5?37:g[r][c]
g=[[1,2],[3,4],[5,6]]
print(range(g.len).map{r->range(g[0].len).map{c->nearby_cell(g,r,c)}})
"#;

fn emitted(code: &str, v1: bool) -> String {
    compile_to_c(&mut Source::new("grid.th", code), Options { v1 }).unwrap()
}

#[test]
fn rectangular_window_and_checked_fallback_both_emitted() {
    for v1 in [false, true] {
        let c = emitted(GRID, v1);
        let p = &c[c.find("/* ---- program ---- */").unwrap()..];
        assert!(p.contains("if (stencil_ok_"));
        assert!(p.contains("= stencil_run_"));
        assert!(p.contains("f_nearby_cell_"));
    }
}

#[test]
fn refuses_non_additive_step_or_unproved_post_expression() {
    let non_additive = GRID.replace("acc+=g[i][j]", "acc-=g[i][j]");
    let call_in_post = format!(
        "identity_cell(x)=x\n{}",
        GRID.replace("37:g[r][c]", "37:identity_cell(g[r][c])")
    );
    for p in [&non_additive, &call_in_post] {
        for v1 in [false, true] {
            assert!(!emitted(p, v1).contains("stencil_run_"));
        }
    }
}
