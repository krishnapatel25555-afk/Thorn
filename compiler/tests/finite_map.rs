//! The byte table is only for transitively pure, sole-output character maps.
use thorn::{compile_to_c, diag::Source, Options};

fn emit(s: &str, v1: bool) -> String {
    compile_to_c(&mut Source::new("finite.th", s), Options { v1 }).unwrap()
}

#[test]
fn emits_the_finite_domain_and_the_original_map() {
    for v1 in [false, true] {
        let c = emit(
            "shift=int(\"2\")\nf(c,n)=chr((ord(c)+shift)%n)\nfor t in stdin.lines:print(t.chars.map{f(_,128)}.join(\"\"))\n",
            v1,
        );
        assert!(c.contains("finite_ascii_map_build_"));
        assert!(c.contains("return false;"));
        assert!(c.contains("str_next_char("));
        assert!(c.contains("= lambda_"));
    }
}

#[test]
fn refuses_effects_extra_operands_dynamic_separator_and_managed_captures() {
    for (p, v1) in [
        (
            r#"f(x)=
 print(x)
 x
for t in stdin.lines:print(t.chars.map{f(_)}.join)
"#,
            false,
        ),
        ("for t in stdin.lines:print(t.chars.map{_}.join,1)\n", false),
        (
            "for t in stdin.lines:print(t.chars.map{_}.join(\"-\"))\n",
            false,
        ),
        (
            "for t in stdin.lines:\n print(t.chars.map{_}.join)\n print(t)\n",
            false,
        ),
        (
            r#"step(&x)=
 x+="a"
 x
for t in stdin.lines:print(t.chars.map{c->step(&c)}.join)
"#,
            true,
        ),
        (
            r#"perform(prefix)=
 for t in stdin.lines:print(t.chars.map{prefix+_}.join)
perform("prefix")
"#,
            false,
        ),
    ] {
        assert!(!emit(p, v1).contains("finite_ascii_map_build_"), "{p}");
    }
}

#[test]
fn walks_a_private_suffix_but_never_an_escaped_or_rebound_list() {
    let sign = "/* closed input prefix and finite-map line suffix */";
    for v1 in [false, true] {
        let yes = "r=stdin.lines\nprint(r[0],r[1])\nfor x in r[2:]:print(x.chars.map{_}.join)\n";
        let c = emit(yes, v1);
        assert!(c.contains(sign));
        assert_eq!(c.matches(" = rt_stdin_take();").count(), 1);
        assert!(c.contains("finite_ascii_lines("));
        assert!(c.contains("<= PTRDIFF_MAX"));
        let (_, eager) = c
            .split_once("/* ordinary lines: release input before prefix statements */")
            .unwrap();
        let owned = eager.find(" = pieces_line_").unwrap();
        let release = eager.find("release_str(").unwrap();
        let prefix = eager.find(" = get_").unwrap();
        assert!(owned < release && release < prefix);
        let (_, fallback) = c
            .split_once("/* checked suffix: release input before callbacks */")
            .unwrap();
        let trim = fallback.find(" = pieces_fit_").unwrap();
        let release = fallback.find("release_str(").unwrap();
        let callback = fallback.find("= lambda_").unwrap();
        assert!(trim < release && release < callback);
        assert_eq!(c.matches("= lambda_").count(), 1);
        for no in [
            format!("{yes}print(r.len)\n"),
            format!("{yes}print(x)\n"),
            format!("{yes}print(stdin)\n"),
            yes.replace("r[1]", "r[2]"),
            yes.replace("r[1]", "r[-1]"),
            yes.replace("r[1]", "r[int(args[0])]"),
            yes.replace("r[1]", "r"),
            yes.replace("for x", "r.push(\"extra\")\nfor x"),
            yes.replace("r[2:]", "r[2:4]"),
            yes.replace(".map{_}", ".map{_+\"a\"}"),
        ] {
            assert!(!emit(&no, v1).contains(sign), "{no}");
        }
    }
    // Only the synthetic top-level is considered. Here the caller can still
    // read the assigned list through its inout argument once the loop ends.
    let inout = r#"load(&r:[str])=
 r=stdin.lines
 print(r[0])
 for x in r[1:]:print(x.chars.map{_}.join)
r=["old"]
load(&r)
print(r.len)
print(r[1])
"#;
    assert!(!emit(inout, true).contains(sign));
}

#[test]
fn redirected_output_has_the_same_visible_prefix_before_a_read() {
    use std::{fs, process::Command};
    let dir = std::env::temp_dir().join(format!("thorn-map-output-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    // Leave one byte pending. Flushing before a 1 KiB mapped chunk instead of
    // filling the buffer first used to make read() see 64513 rather than 65536.
    let row = "A".repeat(65536);
    let expected = format!("\n{}\n65536\n", "B".repeat(row.len()));
    for (start, input) in [
        ("r=stdin.lines\nprint(r[0])\nfor x in r[1:]", "\n"),
        ("print(\"\")\nfor x in stdin.lines", ""),
    ] {
        let program = format!(
            "f(c)=ord(c)==65?chr(66):c\n{start}:print(x.chars.map{{f(_)}}.join)\nprint(read(\"out\").len)\n"
        );
        fs::write(dir.join("rows.th"), program).unwrap();
        fs::write(dir.join("in"), format!("{input}{row}\n")).unwrap();
        for v1 in [false, true] {
            let result = Command::new(env!("CARGO_BIN_EXE_thorn"))
                .current_dir(&dir)
                .arg("run")
                .args(v1.then_some("--v1"))
                .arg("rows.th")
                .stdin(fs::File::open(dir.join("in")).unwrap())
                .stdout(fs::File::create(dir.join("out")).unwrap())
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
            assert!(result.stderr.is_empty(), "{result:?}");
            let out = fs::read_to_string(dir.join("out")).unwrap();
            assert_eq!(out.lines().last(), Some("65536"), "{start} v1={v1}");
            assert!(out == expected, "{start} v1={v1}");
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
