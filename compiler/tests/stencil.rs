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

const REPEATED: &str = r#"update(g,r,c)=
 total=0
 for i in range(r-1,r+2):
  for j in range(c-1,c+2):
   if (i!=r||j!=c)&&i>=0&&j>=0&&i<g.len&&j<g[0].len:total+=g[i][j]
 total==3||total==2&&g[r][c]==1?1:0
cells=[[0,1],[1,0]]
limit(s)=
 print(s)
 2
k=91
for k in range(limit("once")):cells=range(cells.len).map{r->range(cells[0].len).map{c->update(cells,r,c)}}
print(k,cells)
"#;

#[test]
fn repeated_binary_stencil_shares_the_original_range_and_fallback() {
    for v1 in [false, true] {
        let c = emitted(REPEATED, v1);
        let p = &c[c.find("/* ---- program ---- */").unwrap()..];
        assert_eq!(p.matches("/* closed repeated binary stencil */").count(), 1);
        assert!(p.contains("> 1 && len_"));
        assert!(p.contains(">= 64 && byte_stencil_"));
        assert_eq!(p.matches("= f_limit_").count(), 1);
        assert!(p.contains("= stencil_run_"));
        assert!(p.contains("else ") && p.contains("= stencil_ok_"));
        assert!(p
            .lines()
            .any(|line| line.contains("v1_k = ") && line.ends_with(" - 1;")));
        assert!(c.contains("row->rc == 1"));
    }
}

#[test]
fn nonbinary_post_step_and_intermediate_observer_stay_ordinary() {
    let nonbinary = REPEATED.replace("?1:0", "?3:0");
    let step = REPEATED.replace("range(limit(\"once\"))", "range(0,limit(\"once\"),1)");
    let observation = REPEATED.replace(
        "for k in range(limit(\"once\")):cells",
        "for k in range(limit(\"once\")):\n print(k)\n cells",
    );
    let nested = REPEATED.replace(
        "for k in range(limit(\"once\")):cells",
        "if true:\n for k in range(limit(\"once\")):cells",
    );
    for source in [nonbinary, step, observation, nested] {
        for v1 in [false, true] {
            let c = emitted(&source, v1);
            assert!(!c.contains("byte_stencil_"));
            assert!(c.contains("stencil_run_"));
        }
    }
}

#[test]
fn deep_binary_rule_declines_and_keeps_the_ordinary_stencil() {
    let old = "total==3||total==2&&g[r][c]==1?1:0";
    let mut deep = old.to_string();
    for _ in 0..26 {
        deep = format!("(g[r][c]==0?0:({deep}))");
    }
    let c = emitted(&REPEATED.replace(old, &deep), false);
    assert!(c.contains("stencil_run_"));
    assert!(!c.contains("byte_stencil_"));
}
