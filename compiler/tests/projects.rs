//! Run the shipped binary in an independent directory (not a fixture already
//! containing a build result). Keep this covered on each of the CI platforms.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

mod tasks;

pub struct Scratch(pub PathBuf);
impl Scratch {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        loop {
            let p = std::env::temp_dir().join(format!(
                "thorn projects {} {}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&p) {
                Ok(()) => return Self(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
    fn invoke(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_thorn"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> String {
        let o = self.invoke(args);
        assert!(o.status.success(), "{args:?}: {o:?}");
        String::from_utf8(o.stdout).unwrap().replace("\r\n", "\n")
    }
    fn write(&self, path: &str, text: &str) {
        fs::write(self.0.join(path), text).unwrap()
    }
    fn project() -> Self {
        let mut dir = Self::new();
        dir.ok(&["new", "race-day"]);
        assert!(!dir.invoke(&["new", "race-day"]).status.success());
        dir.0.push("race-day");
        dir
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if self.0.ends_with("race-day") {
            self.0.pop();
        }
        fs::remove_dir_all(&self.0).unwrap()
    }
}

#[test]
fn starter_from_scratch_and_test_failures() {
    let dir = Scratch::project();
    assert_eq!(
        dir.ok(&["check", "--diagnostic-format=json"]),
        "{\"version\":1,\"diagnostics\":[]}\n"
    );
    assert_eq!(dir.ok(&["run"]), "Hello, world!\n");
    assert_eq!(dir.ok(&["run", "--", "--v1"]), "Hello, --v1!\n");
    dir.ok(&["build"]);
    let exe = dir
        .0
        .join("target/race_day")
        .with_extension(std::env::consts::EXE_EXTENSION);
    let o = Command::new(exe).arg("A").output().unwrap();
    assert!(o.status.success());
    assert_eq!(String::from_utf8(o.stdout).unwrap().trim(), "Hello, A!");
    assert!(dir.ok(&["test"]).contains("1 passed"));
    dir.write("tests/failure.th", "exit(5)\n");
    let o = dir.invoke(&["test"]);
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("1 of 2 tests failed"));
    assert!(String::from_utf8_lossy(&o.stdout).contains("ok greeting.th"));
}

#[test]
fn diamond_init_and_content_invalidation() {
    let dir = Scratch::project();
    dir.write("src/main.th", "use a\nuse b\nprint(a.x,b.y)\n");
    dir.write("src/a.th", "use shared\nx=shared.identity(3)\n");
    dir.write("src/b.th", "use shared\ny=shared.identity(\"car\")\n");
    dir.write(
        "src/shared.th",
        "init()=\n print(\"init\")\n 0\nz=init()\nidentity(x)=x\n",
    );
    assert_eq!(dir.ok(&["run"]), "init\n3 car\n");
    dir.write("src/shared.th", "identity(x)=x+x\n");
    assert_eq!(dir.ok(&["run"]), "6 carcar\n");
    dir.write("src/shared.th", "identity(x)=x.no_such_field\n");
    let bad = dir.invoke(&["check", "--diagnostic-format=json"]);
    assert!(!bad.status.success() && bad.stderr.is_empty());
    let json = String::from_utf8(bad.stdout).unwrap();
    assert!(
        json.contains("shared.th") && json.contains("THORN_TYPE"),
        "{json}"
    );
    fs::remove_file(dir.0.join("src/shared.th")).unwrap();
    assert!(!dir.invoke(&["run"]).status.success());
}

#[test]
fn invalid_manifest_and_cycles_fail_without_running() {
    let dir = Scratch::project();
    dir.write("src/main.th", "use a\n");
    dir.write("src/a.th", "use b\n");
    dir.write("src/b.th", "use a\n");
    let bad = dir.invoke(&["check"]);
    assert!(String::from_utf8_lossy(&bad.stderr).contains("modules use each other"));
    dir.write("thorn.toml", "[package]\nname=\"a\"\nname=\"b\"\n");
    let o = dir.invoke(&["check", "--diagnostic-format", "json"]);
    assert!(!o.status.success() && o.stderr.is_empty());
    assert!(String::from_utf8_lossy(&o.stdout).contains("duplicate key name"));
}

#[test]
fn laps_checks_the_bundled_library_and_runs_both_tests() {
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/laps");
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_thorn"))
            .current_dir(&example)
            .args(args)
            .output()
            .unwrap()
    };
    for args in [&["check", "--library"][..], &["test"]] {
        let o = cli(args);
        assert!(o.status.success(), "{o:?}");
    }
    let o = cli(&["run", "--", "fixtures/laps.csv"]);
    assert!(o.status.success(), "{o:?}");
    assert_eq!(
        String::from_utf8(o.stdout).unwrap().trim(),
        r#"{"file":"laps.csv","results":[{"car":"Vega","laps":3,"best_ms":71425,"mean_ms":72248},{"car":"Comet","laps":3,"best_ms":72190,"mean_ms":72553}]}"#
    );
    let missing = cli(&["run", "--", "fixtures/not-found.csv"]);
    assert_eq!(missing.status.code(), Some(1));
}

#[test]
fn std_algorithms_and_unicode() {
    let d = Scratch::project();
    d.write("src/main.th",r#"use std.collections as c
use std.math as m
use std.path as p
use std.files as f
use std.strings as s
use std.unicode as u
xs=[3,1,3,4]
if c.chunks(xs,3)!=[[3,1,3],[4]]:panic("chunks")
if c.distinct(xs)!=[3,1,4]||c.intersection(xs,[1,3])!=[3,1]:panic("set order")
if c.binary_search([1,3,3,5],3)!=1||c.binary_search([3],2)!=-1:panic("search")
if c.indexed(["a"])!=[(0,"a")]:panic("indexed")
positive(n:int)=n>0
if c.partition([-1,2,0],positive)!=([2],[-1,0]):panic("partition")
if m.clamp(10,1,3)!=3||m.gcd(12,-18)!=6||m.hypot(3.0,4.0)!=5.0:panic("math")
if m.mean([2.0,3.0])? !=2.5||m.lerp(1.0,2.0,0.5)!=1.5:panic("statistics")
if p.clean("a/b/../c")!="a/c"||p.clean("/../b")!="/b"||p.extension(".data")!="":panic("paths")
if !p.absolute("C:/a")||!p.absolute("z:/")||p.absolute("5:/a")||p.join("base","1:/x")!="base/1:/x":panic("drive prefix")
if s.cut("🏁-car","-")!=("🏁","car",true)||s.collapse("a  b  ")!="a b":panic("strings")
text="aé中🏁\0"
if u.bytes(text)!=11||u.decode(u.encode(text))? !=text||u.from_points(u.points(text))? !=text:panic("UTF-8")
bad:[[u8]]=[[128],[192,128],[224,128,128],[237,160,128],[244,144,128,128],[226,130],[240,145,65,66]]
for seq in bad:
 match u.decode(seq):
  Ok(_):panic("invalid bytes accepted")
  Err(_):print("rejected")
f.save("sample.txt",text)?
if f.text("sample.txt")? !=text:panic("file roundtrip")
if (f.text("sample.txt\0extra")??"blocked")!="blocked":panic("NUL path")
match f.text("🏁"*1024):
 Ok(_):panic("long path")
 Err(e):
  if !e.starts("file name exceeds"):panic(e)
"#);
    d.ok(&["check", "--library"]);
    d.ok(&["run"]);
}

#[test]
fn abi_text_ownership_errors_and_header_changes() {
    let d = Scratch::project();
    d.write(
        "thorn.toml",
        "[package]\nname=\"race_day\"\nversion=\"0.1.0\"\nedition=\"v1\"\nnative=\"bridge-v1\"\n",
    );
    fs::create_dir(d.0.join("native")).unwrap();
    d.write(
        "native/bridge.abi",
        "gain(float):float\nflag(bool):bool\ncount():int\nreply(str,int):str!str\n",
    );
    d.write("native/tuning.h", "#define GAIN 2.0\n");
    d.write(
        "native/bridge.c",
        r#"
#include "thorn.h"
#include "tuning.h"
#include <stdlib.h>
#include <string.h>
static int64_t released = 0;
static void dispose(const char *p) { ++released; free((void*)p); }
double th_user_gain(double x){ return x*GAIN; }
bool th_user_flag(bool b){ return !b; }
int64_t th_user_count(void){ return released; }
ThornResult th_user_reply(ThornView s,int64_t mode){
    char *out=malloc(s.len+1);
    if(!out) abort();
    memcpy(out,s.data,s.len);
    if(mode==2) out[0]=(char)0xff;
    return (ThornResult){mode!=1,out,s.len,dispose};
}
"#,
    );
    d.write(
        "src/main.th",
        r#"use native
print(native.gain(1.5),native.flag(true))
s="Café 🏁\0"
if native.reply(s,0)? !=s:panic("bad Unicode")
if native.reply("",0)? !="":panic("bad empty")
match native.reply("problem",1):
 Err(e):print(e)
 Ok(_):panic("error expected")
if (native.reply("x",2)??"invalid")!="invalid":panic("invalid UTF-8 accepted")
print(native.count())
"#,
    );
    d.ok(&["check", "--library"]);
    assert_eq!(d.ok(&["run"]), "3.0 false\nproblem\n4\n");
    d.write("native/tuning.h", "#define GAIN 4.0\n");
    assert_eq!(d.ok(&["run"]), "6.0 false\nproblem\n4\n");
    d.write("native/bridge.abi", "reply(pointer):str\n");
    assert!(!d.invoke(&["check"]).status.success());
}

#[test]
fn time_and_process_use_the_shipped_executable() {
    let d = Scratch::project();
    d.write(
        "src/main.th",
        r#"use std.process
use std.time
t=time.monotonic_ms()?
time.sleep_ms(3)?
if time.monotonic_ms()? <t||time.unix_ms()? <=0:panic("clock")
process.check(args[0],["version"])?
if process.status(args[0],["not a command"])? ==0:panic("missing failure")
if (process.status("not a program\0",[])??-1)!=-1:panic("bad executable")
"#,
    );
    d.ok(&["check", "--library"]);
    // The nested command's output must reach this pipe even on Windows,
    // where the child does not necessarily have an attached console.
    let child = d.ok(&["run", "--", env!("CARGO_BIN_EXE_thorn")]);
    assert_eq!(child, format!("thorn {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn pitwall_real_loopback_with_both_clients() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::{Child, Stdio};
    use std::time::Duration;
    struct Stop(Child);
    impl Drop for Stop {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let app = Scratch::project();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/pitwall");
    for file in ["src/app.th", "src/main.th", "tests/routes.th", "thorn.toml"] {
        fs::copy(source.join(file), app.0.join(file)).unwrap();
    }
    fs::remove_file(app.0.join("tests/greeting.th")).unwrap();
    app.ok(&["test"]);
    app.ok(&["build"]);
    let mut server = Stop(
        Command::new(
            app.0
                .join("target/pitwall")
                .with_extension(std::env::consts::EXE_EXTENSION),
        )
        .args(["0", "6"])
        .current_dir(&app.0)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap(),
    );
    let mut out = BufReader::new(server.0.stdout.take().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let _ = tx.send(line);
    });
    let port = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("no port")
        .trim()
        .parse::<u16>()
        .unwrap();
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    assert_eq!(text,"HTTP/1.0 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 5\r\nConnection: close\r\n\r\nready");
    // The example responds to an unknown method with a 404 and a message.
    // The transport must withhold that message on HEAD.
    let mut head = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    head.set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    head.write_all(b"HEAD /no HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let mut reply = String::new();
    head.read_to_string(&mut reply).unwrap();
    assert!(
        reply.starts_with("HTTP/1.0 404 ") && reply.ends_with("\r\n\r\n"),
        "{reply:?}"
    );
    // A 304 may advertise the size of the selected representation, even
    // though the peer correctly sends no bytes after its headers.
    let service = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let metadata_port = service.local_addr().unwrap().port();
    let metadata = std::thread::spawn(move || {
        let (mut stream, _) = service.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        for line in BufReader::new(&stream).lines() {
            if line.unwrap().is_empty() {
                break;
            }
        }
        stream
            .write_all(
                b"HTTP/1.1 304 Not Modified\r\nContent-Length: 42\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
    });
    let d = Scratch::project();
    d.write(
        "src/main.th",
        r#"use std.http
p=int(args[0])?
a=http.get("127.0.0.1",p,"/health")?
if a.status!=200||a.body!="ready":panic("bad GET")
b=http.get("localhost",p,"/no")?
if b.status!=404:panic("status")
lap="{\"car\":\"🏁Ω\",\"ms\":234}"
c=http.post("127.0.0.1",p,"/laps","application/json",lap)?
if c.status!=201||c.content_type!="application/json"||c.body!=lap:panic("body")
if http.post("127.0.0.1",p,"/laps","application/json","{}")?.status!=400:panic("input")
cached=http.get("127.0.0.1",int(args[1])?,"/data")?
if cached.status!=304||cached.body!="":panic("304 response")
"#,
    );
    d.ok(&["check", "--library"]);
    d.ok(&["run", "--", &port.to_string(), &metadata_port.to_string()]);
    metadata.join().unwrap();
    for _ in 0..200 {
        if let Some(exit) = server.0.try_wait().unwrap() {
            assert!(exit.success());
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("server failed to exit");
}

#[test]
fn source_packages_lock_and_recheck_transitive_inputs() {
    let d = Scratch::project();
    fs::create_dir(d.0.join("vendor")).unwrap();
    for dir in ["vendor/telemetry", "vendor/times", "vendor/other"] {
        d.ok(&["new", "--lib", dir]);
        for cmd in ["check", "build", "test"] {
            let o = Command::new(env!("CARGO_BIN_EXE_thorn"))
                .current_dir(d.0.join(dir))
                .arg(cmd)
                .output()
                .unwrap();
            assert!(o.status.success(), "{o:?}");
        }
    }
    for package in ["telemetry", "other"] {
        d.write(&format!("vendor/{package}/thorn.toml"),&format!("[package]\nname=\"{package}\"\nversion=\"1.2.3\"\nedition=\"v1\"\n[dependencies]\ntimes=\"../times\"\n"));
        d.write(
            &format!("vendor/{package}/src/lib.th"),
            "use pkg.times\nuse helper\nvalue()=times.twice(helper.sample())\n",
        );
        d.write(&format!("vendor/{package}/src/helper.th"), "sample()=21\n");
    }
    d.ok(&["add", "vendor/telemetry"]);
    d.ok(&["add", "vendor/other"]);
    let pins = d.ok(&["deps"]);
    assert_eq!(pins.matches("package times ").count(), 1);
    assert_eq!(pins, d.ok(&["lock"]));
    d.write(
        "src/main.th",
        "use pkg.telemetry\nuse pkg.other\nprint(telemetry.value()+other.value())\n",
    );
    assert_eq!(d.ok(&["run"]), "84\n");
    d.write("vendor/times/src/lib.th", "twice(n:int)=n*2\r\n");
    assert_eq!(d.ok(&["run"]), "84\n");
    d.write("vendor/times/src/lib.th", "twice(n:int)=n*3\n");
    for cmd in ["check", "build", "test", "run", "deps"] {
        let out = d.invoke(&[cmd]);
        assert!(
            !out.status.success() && String::from_utf8_lossy(&out.stderr).contains("stale"),
            "{out:?}"
        );
    }
    d.ok(&["new", "--lib", "vendor/unrelated"]);
    let m = fs::read(d.0.join("thorn.toml")).unwrap();
    assert!(!d.invoke(&["add", "vendor/unrelated"]).status.success());
    assert_eq!(m, fs::read(d.0.join("thorn.toml")).unwrap());
    assert_ne!(pins, d.ok(&["lock"]));
    assert_eq!(d.ok(&["run"]), "126\n");
    for path in ["pkg.times", "pkg.telemetry.helper", "std._host"] {
        d.write("src/main.th", &format!("use {path}\n"));
        assert!(!d.invoke(&["check"]).status.success());
    }
    d.write("src/main.th", "use pkg.telemetry\n");
    d.write("vendor/times/src/lib.th", "use native\n");
    d.ok(&["lock"]);
    let o = d.invoke(&["check"]);
    assert!(
        !o.status.success() && String::from_utf8_lossy(&o.stderr).contains("only the application")
    );
    d.write(
        "vendor/times/thorn.toml",
        "[package]\nname=\"times\"\nversion=\"1.2.3\"\nedition=\"v1\"\nnative=\"bridge-v1\"\n",
    );
    let o = d.invoke(&["lock"]);
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("native bridge"));
    d.write("vendor/times/thorn.toml","[package]\nname=\"times\"\nversion=\"1.2.3\"\nedition=\"v1\"\n[dependencies]\ntelemetry=\"../telemetry\"\n");
    let o = d.invoke(&["lock"]);
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("cycle"));
}

#[test]
fn nested_projects_keep_their_pins_and_module_identity() {
    let d = Scratch::project();
    let lib = "twice(n:int)  = n*2\n";
    for path in ["src/units", "tests/measure"] {
        d.ok(&["new", "--lib", path]);
        d.write(&format!("{path}/src/lib.th"), lib);
        d.write(&format!("{path}/src/helper.th"), "sample()=21\n");
        d.ok(&["add", path]);
    }
    let pins = d.ok(&["deps"]);
    d.write(
        "src/main.th",
        "use pkg.units\nuse pkg.measure\nprint( units.twice(3),measure.twice(4) )\n",
    );
    d.ok(&["fmt"]);
    d.ok(&["fmt", "--check"]);
    for path in ["src/units", "tests/measure"] {
        assert_eq!(
            fs::read_to_string(d.0.join(path).join("src/lib.th")).unwrap(),
            lib
        );
    }
    assert_eq!(d.ok(&["deps"]), pins);
    assert_eq!(d.ok(&["run"]), "6 8\n");
    d.write(
        "src/main.th",
        "use units.src.helper\nprint(helper.sample())\n",
    );
    let bad = d.invoke(&["check"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("cannot find project module"));
}

#[test]
fn formatting_checks_then_publishes_only_valid_files() {
    let d = Scratch::project();
    let path = d.0.join("src/main.th");
    let text="# note\r\nif    true:\r\n    a  = [1,  2]\r\n    print( a , \"# {a} 🏁\" )   # trailing\r\n";
    d.write("src/main.th", text);
    let before = d.ok(&["run"]);
    assert!(!d.invoke(&["fmt", "--check"]).status.success());
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    d.write("tests/bad.th", "(\n");
    assert!(!d.invoke(&["fmt"]).status.success());
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    fs::remove_file(d.0.join("tests/bad.th")).unwrap();
    d.ok(&["fmt"]);
    d.ok(&["fmt", "--check"]);
    d.ok(&["fmt", "--check", "--v1", "src/main.th"]);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "# note\r\nif true:\r\n a=[1,2]\r\n print(a,\"# {a} 🏁\") # trailing\r\n"
    );
    assert_eq!(d.ok(&["run"]), before);
}

#[test]
fn editor_uses_unsaved_imports_and_never_changes_disk() {
    use std::io::Write;
    use std::process::Stdio;
    let d = Scratch::project();
    let mut server = Command::new(env!("CARGO_BIN_EXE_thorn"))
        .arg("lsp")
        .current_dir(&d.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = server.stdin.take().unwrap();
    let dir = d.0.to_str().unwrap().replace('\\', "/").replace(' ', "%20");
    let base = if cfg!(windows) {
        format!("file:///{dir}/src")
    } else {
        format!("file://{dir}/src")
    };
    for body in [
        r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}"#,
        r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#,
        r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"BASE/main.th","version":1,"text":"use greeting\nprint(greeting.hello(\"R\"))\n"}}}"#,
        r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"BASE/greeting.th","version":1,"text":"hello(name:str)=\"🏁\"+absent\n"}}}"#,
        r#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":"BASE/greeting.th","version":2},"contentChanges":[{"text":"hello(name:str) = name\r\n"}]}}"#,
        r#"{"jsonrpc":"2.0","method":"textDocument/formatting","id":"a","params":{"textDocument":{"uri":"BASE/greeting.th"}}}"#,
        r#"{"jsonrpc":"2.0","method":"textDocument/documentSymbol","id":1,"params":{"textDocument":{"uri":"BASE/greeting.th"}}}"#,
        r#"{"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":"BASE/greeting.th"}}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#,
        r#"{"jsonrpc":"2.0","method":"exit"}"#,
    ] {
        let text = body.replace("BASE", &base);
        write!(stdin, "Content-Length: {}\r\n\r\n{}", text.len(), text).unwrap();
    }
    drop(stdin);
    let output = server.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let result = String::from_utf8(output.stdout).unwrap();
    assert!(
        result.contains("utf-16")
            && result.contains(r#""name":"hello""#)
            && result.contains(r#""newText":"hello(name:str)=name\r\n""#),
        "{result}"
    );
    let diagnostic = result
        .split("Content-Length: ")
        .find(|msg| msg.contains("THORN_TYPE"))
        .unwrap();
    assert!(
        diagnostic.contains("greeting.th") && diagnostic.contains(r#""character":21"#),
        "{diagnostic}"
    );
    assert_eq!(result.matches("THORN_TYPE").count(), 1);
    assert!(result.ends_with(r#"{"jsonrpc":"2.0","id":2,"result":null}"#));
    assert_eq!(d.ok(&["run"]), "Hello, world!\n");
}

#[test]
fn warm_graph_matches_clean_after_signature_callback_and_panic_edits() {
    let d = Scratch::project();
    let compare = |args: &[&str]| {
        let warm = d.invoke(args);
        let cold_dir = Scratch::new();
        let cold = Command::new(env!("CARGO_BIN_EXE_thorn"))
            .current_dir(&d.0)
            .env("THORN_CACHE", &cold_dir.0)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(warm.status.code(), cold.status.code());
        assert_eq!(warm.stdout, cold.stdout);
        assert_eq!(warm.stderr, cold.stderr);
        warm
    };
    d.write("src/main.th", "use data\nprint(data.Lap(7).ms)\n");
    d.write("src/data.th", "type Lap(ms:int)\n");
    assert_eq!(d.ok(&["run"]), "7\n");
    d.write("src/data.th", "type Lap(time:int)\n");
    assert!(!compare(&["check", "--diagnostic-format=json"])
        .status
        .success());
    d.write(
        "src/main.th",
        "use data\nlog=[1]\nshow()=len(log)\ndata.run(&log,show)\n",
    );
    d.write("src/data.th", "run(&xs,f:()->int)=xs.push(f())\n");
    let blocked = compare(&["check", "--diagnostic-format=json"]);
    assert!(
        !blocked.status.success()
            && String::from_utf8_lossy(&blocked.stdout).contains("half-changed"),
        "{blocked:?}"
    );
    d.write("src/main.th", "use data\nprint(data.sample(4))\n");
    d.write("src/data.th", "sample(i:int)=\n xs=[0,1]\n xs[i]\n");
    let panic = compare(&["run"]);
    assert_eq!(panic.status.code(), Some(101));
    assert!(
        String::from_utf8_lossy(&panic.stderr).contains("data.th:3"),
        "{panic:?}"
    );
}

#[test]
fn bridge_example_builds_with_its_vendored_source_pin() {
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/bridge");
    for args in [&["deps"][..], &["test"], &["run", "--", "Vega"]] {
        let result = Command::new(env!("CARGO_BIN_EXE_thorn"))
            .current_dir(&example)
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        if args[0] == "run" {
            assert_eq!(
                String::from_utf8(result.stdout).unwrap().trim(),
                "car: Vega 71.425"
            );
        }
    }
}
