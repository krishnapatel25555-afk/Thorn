//! A closed score map takes the private summary; observers keep ordinary lowering.
use thorn::{compile_to_c, diag::Source, Options};

const MARK: &str = "/* closed deferred integer score map */";
const CASE: &str = include_str!("../../tests/run/closed_score_summaries.th");
const USE: &str = "for k,m in scores.items.map";

fn emitted(src: &str, v1: bool) -> String {
    compile_to_c(&mut Source::new("score-fold.th", src), Options { v1 }).unwrap()
}

#[test]
fn only_the_private_owner_changes() {
    for v1 in [false, true] {
        let wanted = emitted(CASE, v1);
        assert_eq!(wanted.matches(MARK).count(), 1);
        assert!(wanted.contains("score_append(slot_"));
        assert!(wanted.contains("score_sum("));
        let mixed = CASE.replace(
            USE,
            &format!("other={{}}\nother[\"p\"].push(3)\nprint(other[\"p\"][0])\n{USE}"),
        );
        let mixed = emitted(&mixed, v1);
        assert_eq!(mixed.matches(MARK).count(), 1);
        assert!(mixed.lines().any(|line| line.contains("push_")
            && line.contains("slot_")
            && line.contains("_other")));
    }
}

#[test]
fn rejects_unproved_observers() {
    for v1 in [false, true] {
        for effect in [
            "save=scores\nprint(save[\"p\"].len)\n",
            "save=scores[\"p\"]\nprint(save[0])\n",
            "scores[\"p\"]=[9]\n",
            "scores[\"p\"][0]=9\n",
            "for k,m in scores.items.map{(_[0],_[1].sum/_[1].len)}:print(k,m)\n",
        ] {
            let prog = CASE.replace(USE, &format!("{effect}{USE}"));
            assert!(!emitted(&prog, v1).contains(MARK), "{effect}");
        }
        let later = format!("{CASE}print(scores[\"p\"].len)\n");
        assert!(!emitted(&later, v1).contains(MARK));
        let computed_score = CASE.replace(".push(v)", ".push(v+1)");
        assert!(!emitted(&computed_score, v1).contains(MARK));
        let over_budget = format!("{}{}", "work=0\n".repeat(1100), CASE);
        assert!(!emitted(&over_budget, v1).contains(MARK));
    }
}

#[test]
fn standalone_import_declines_even_without_project_metadata() {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let dir = std::env::temp_dir().join(format!(
        "thorn-score-import-{}-{}",
        std::process::id(),
        now.as_nanos()
    ));
    fs::create_dir_all(dir.join("mods")).unwrap();
    fs::write(
        dir.join("mods/scores.th"),
        "score_append(n:int)=n+2\nscore_items_len(n:int)=n+3\n",
    )
    .unwrap();
    let main = format!(
        "use mods.scores as score_project_lambda_1\n{CASE}print(score_project_lambda_1.score_append(7),score_project_lambda_1.score_items_len(7))\n"
    );
    let mut source = Source::new(dir.join("main.th").display().to_string(), main);
    let result = compile_to_c(&mut source, Options { v1: true });
    fs::remove_dir_all(dir).unwrap();
    assert_eq!(source.files().len(), 2);
    assert!(source.imports.is_empty() && source.project.is_none());
    assert!(!result.unwrap().contains(MARK));
}
