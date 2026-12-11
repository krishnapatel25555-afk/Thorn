//! CLI contract for dependency-free source checks and JSON diagnostics.

use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let next = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("thorn-check-{}-{next}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(err) => panic!("cannot create temporary fixture directory: {err}"),
            }
        }
    }

    fn write(&self, file: &str, input: &str) {
        std::fs::write(self.0.join(file), input).unwrap();
    }

    fn check(&self, flags: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_thorn"))
            .current_dir(&self.0)
            .env("THORN_CC", self.0.join("no-such-c-compiler"))
            .env("PATH", &self.0)
            .arg("check")
            .args(flags)
            .output()
            .unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn library_check_reports_uncalled_export_at_its_definition() {
    let s = Scratch::new();
    s.write("lib.th", "bad(x:int):str=x\nvalid(x:int):int=x+1\n");
    s.write("sample.th", "use lib\nprint(lib.valid(8))\n");
    let ordinary = s.check(&["--v1", "--diagnostic-format=json", "sample.th"]);
    assert!(ordinary.status.success());
    assert_eq!(ordinary.stdout, b"{\"version\":1,\"diagnostics\":[]}\n");

    let flags = [
        "--v1",
        "--library",
        "--diagnostic-format",
        "json",
        "sample.th",
    ];
    let bad = s.check(&flags);
    assert_eq!(bad.status.code(), Some(1));
    assert!(bad.stderr.is_empty(), "{bad:?}");
    let json = String::from_utf8(bad.stdout).unwrap();
    assert!(
        json.contains(
            r#""code":"THORN_TYPE","path":"lib.th","span":{"start":{"line":1,"column":16}"#
        ),
        "{json}"
    );
    assert!(json.contains("`lib.bad` returns int"), "{json}");
    let direct = s.check(&["--library", "--v1", "lib.th"]);
    assert_eq!(direct.status.code(), Some(1));
    assert!(String::from_utf8(direct.stderr)
        .unwrap()
        .contains("lib.th:1:16"));

    s.write("lib.th", "bad(x:int):str=str(x)\nvalid(x:int):int=x+1\n");
    let ok = s.check(&flags);
    assert!(ok.status.success() && ok.stderr.is_empty(), "{ok:?}");
    assert_eq!(
        String::from_utf8(ok.stdout).unwrap().trim(),
        r#"{"version":1,"diagnostics":[],"library":{"checked":["lib.bad","lib.valid"],"generic":[]}}"#
    );
}

#[test]
fn library_check_uses_declared_types_and_never_runs_initializers() {
    let s = Scratch::new();
    s.write("util.th", "data=read(\"absent.txt\")\n_unused(x:int):str=x\nsize():int=data.len\nid(x)=x\nmixed(x:int,y)=y.unknown\n");
    s.write("lib.th", "use util as u\nadd(&n:int):()=n+=1\ncount(n:int)=n==0?u.size():count(n-1)\nwrap(x:int):int=u.id(x)\n");
    s.write("sample.th", "use lib\n");
    let ok = s.check(&["--v1", "--library", "sample.th"]);
    assert!(ok.status.success() && ok.stderr.is_empty(), "{ok:?}");
    let text = String::from_utf8(ok.stdout).unwrap();
    assert!(
        text.contains("checked: lib.add, lib.count, lib.wrap, util.size"),
        "{text}"
    );
    assert!(text.contains("generic: util.id, util.mixed"), "{text}");
    assert!(!text.contains("_unused"));
    s.write("util.th", "size():int=\"oops\"\nid(x)=x\n");
    let bad = s.check(&["--v1", "--library", "sample.th"]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(String::from_utf8(bad.stderr)
        .unwrap()
        .contains("util.th:1:"));
}

#[test]
fn library_check_distinguishes_generic_exports_from_checked_instances() {
    let s = Scratch::new();
    let flags = ["--library", "--v1", "--diagnostic-format=json", "lib.th"];
    s.write("lib.th", "id(x)=x\nother(a:int,b)=b.missing\n");
    let generic = s.check(&flags);
    assert!(
        generic.status.success() && generic.stderr.is_empty(),
        "{generic:?}"
    );
    assert_eq!(
        String::from_utf8(generic.stdout).unwrap().trim(),
        r#"{"version":1,"diagnostics":[],"library":{"checked":[],"generic":["id","other"]}}"#
    );

    // An actual call from an uncalled, typed export supplies the missing type.
    s.write(
        "lib.th",
        "other(a:int,b)=b.missing\nuse_it(x:str)=other(1,x)\n",
    );
    let bad = s.check(&flags);
    assert_eq!(bad.status.code(), Some(1));
    let json = String::from_utf8(bad.stdout).unwrap();
    assert!(
        json.contains("THORN_TYPE") && json.contains("missing"),
        "{json}"
    );
    assert!(!json.contains("\"library\""));
}

#[test]
fn library_check_requires_v1_and_checks_reachable_private_helpers() {
    let s = Scratch::new();
    s.write("lib.th", "_bad(x:int):str=x\ncall(x:int):str=_bad(x)\n");
    let v0 = s.check(&["--library", "lib.th"]);
    assert_eq!(v0.status.code(), Some(1));
    assert!(String::from_utf8(v0.stderr)
        .unwrap()
        .contains("--library requires --v1"));
    let bad = s.check(&["--library", "--v1", "--", "lib.th"]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(String::from_utf8(bad.stderr)
        .unwrap()
        .contains("`_bad` returns int"));
}

#[test]
fn check_help_and_success_without_a_c_compiler() {
    let scratch = Scratch::new();
    scratch.write("ok.th", "print(\"café\")\r\n");
    let help = scratch.check(&["--help"]);
    assert!(help.status.success() && help.stderr.is_empty());
    assert!(String::from_utf8(help.stdout)
        .unwrap()
        .contains("--diagnostic-format text|json"));

    for flags in [vec!["ok.th"], vec!["ok.th", "--diagnostic-format", "text"]] {
        let result = scratch.check(&flags);
        assert!(result.status.success() && result.stdout.is_empty() && result.stderr.is_empty());
    }

    for flags in [
        vec!["--diagnostic-format", "json", "ok.th"],
        vec!["ok.th", "--diagnostic-format=json"],
    ] {
        let result = scratch.check(&flags);
        assert!(result.status.success() && result.stderr.is_empty());
        assert_eq!(result.stdout, b"{\"version\":1,\"diagnostics\":[]}\n");
    }

    let usage = scratch.check(&["ok.th", "--diagnostic-format", "yaml"]);
    assert_eq!(usage.status.code(), Some(1));
    assert!(usage.stdout.is_empty());
    assert!(String::from_utf8(usage.stderr)
        .unwrap()
        .contains("unknown diagnostic format"));
}

#[test]
fn check_type_error_keeps_text_default_and_offers_a_unicode_span() {
    let scratch = Scratch::new();
    let file = "café example.th";
    scratch.write(file, "# example\r\nprint(\"é\", missing_name)\r\n");
    let text = scratch.check(&[file]);
    assert_eq!(text.status.code(), Some(1));
    assert!(text.stdout.is_empty());
    let stderr = String::from_utf8(text.stderr).unwrap();
    assert!(stderr.starts_with("café example.th:2:12: error: unknown name `missing_name`\n"));
    assert!(stderr.contains("2 | print(\"é\", missing_name)\n"));
    assert!(stderr.contains("  |            ^^^^^^^^^^^^\n"));

    let json = scratch.check(&[file, "--diagnostic-format", "json"]);
    assert_eq!(json.status.code(), Some(1));
    assert!(json.stderr.is_empty());
    let stdout = String::from_utf8(json.stdout).unwrap();
    assert!(stdout.starts_with(concat!(
        r#"{"version":1,"diagnostics":[{"severity":"error","code":"THORN_TYPE","path":"café example.th","#,
        r#""span":{"start":{"line":2,"column":12},"end":{"line":2,"column":24}},"#,
        r#""message":"unknown name `missing_name`","help":"#
    )));
    assert!(stdout.ends_with("}]}\n"));
}

#[test]
fn check_json_distinguishes_parse_and_read_errors() {
    let scratch = Scratch::new();
    scratch.write("incomplete.th", "x=)\r\n");
    let parse = scratch.check(&["--diagnostic-format=json", "incomplete.th"]);
    assert_eq!(parse.status.code(), Some(1));
    assert!(parse.stderr.is_empty());
    let stdout = String::from_utf8(parse.stdout).unwrap();
    assert!(stdout.contains(concat!(
        r#""code":"THORN_PARSE","path":"incomplete.th","#,
        r#""span":{"start":{"line":1,"column":3},"end":{"line":1,"column":4}}"#
    )));

    let read = scratch.check(&["--diagnostic-format=json", "missing.th"]);
    assert_eq!(read.status.code(), Some(1));
    assert!(read.stderr.is_empty());
    let stdout = String::from_utf8(read.stdout).unwrap();
    assert!(stdout.contains(
        r#""code":"THORN_READ","path":"missing.th","span":null,"message":"cannot read source:"#
    ));
}

#[test]
fn v0_errors_point_to_v1_when_the_program_is_v1() {
    let scratch = Scratch::new();
    scratch.write("v1.th", "n=int(\"4\")??0\nprint(n)\n");
    scratch.write("bad.th", "print(nothing)\n");
    let hint = "compile it with `--v1`";
    let v0 = scratch.check(&["v1.th"]);
    assert!(!v0.status.success());
    assert!(String::from_utf8(v0.stderr).unwrap().contains(hint));
    let v1 = scratch.check(&["--v1", "v1.th"]);
    assert!(v1.status.success() && v1.stderr.is_empty());
    // a program that v1 rejects too gets no hint
    let bad = scratch.check(&["bad.th"]);
    assert!(!String::from_utf8(bad.stderr).unwrap().contains(hint));
}

#[test]
fn invalid_module_text_is_not_reported_as_a_missing_file() {
    let scratch = Scratch::new();
    scratch.write("main.th", "use palette\n");
    std::fs::write(scratch.0.join("palette.th"), b"# caf\xe9\n").unwrap();
    let result = scratch.check(&["--v1", "main.th"]);
    assert_eq!(result.status.code(), Some(1));
    let message = String::from_utf8(result.stderr).unwrap();
    assert!(message.contains("cannot read module `palette` from palette.th"));
    assert!(!message.contains("there is no file"));
}

#[test]
fn suggested_module_names_are_in_scope_at_the_error() {
    let scratch = Scratch::new();
    scratch.write("main.th", "use middle\nprint(middle.get())\n");
    scratch.write("palette.th", "color()=7\n");
    scratch.write("middle.th", "use palette as paint\nget()=color()\n");
    let message = |r: Output| {
        assert_eq!(r.status.code(), Some(1));
        String::from_utf8(r.stderr).unwrap()
    };
    assert!(message(scratch.check(&["--v1", "main.th"])).contains("write `paint.color`"));
    scratch.write("middle.th", "use palette as paint\nget()=paint.color()\n");
    assert!(scratch.check(&["--v1", "main.th"]).status.success());
    // A transitive import is not a usable local name. A directly imported definition
    // wins over an alphabetically earlier transitive module that also defines it.
    scratch.write("extra.th", "color()=11\n");
    scratch.write("other.th", "use extra\n");
    scratch.write("middle.th", "use other\nget()=color()\n");
    assert!(message(scratch.check(&["--v1", "main.th"])).contains("add `use extra`"));
    scratch.write(
        "middle.th",
        "use other\nuse palette as ink\nget()=color()\n",
    );
    assert!(message(scratch.check(&["--v1", "main.th"])).contains("write `ink.color`"));
}
