use super::Scratch;

// Worker messages must be independent (including lazy string hashes and
// ASCII tests), joined in input order, and released on early failures.
#[test]
fn task_scope_orders_cancels_and_joins() {
    let d = Scratch::project();
    d.write(
        "src/main.th",
        r#"use std.tasks as t
transform(s:str):str!str=
 old=s
 index={s:1,"🏁":2}
 s+=":"
 if old=="broken":return Err("bad row")
 if !("🏁" in index):return Err("bad hash")
 s+old.upper
pause(s:str)=
 if s=="cancel":t.cancel()
 t.wait(2000)
 s
ids(s:str)=
 t.wait(25)
 str(t.worker())
inputs=["a","b","🚀","\0",""]*32
offset=17
for i in range(6):
 actual=t.map(inputs,4,1,0,transform)?
 if actual!=inputs.map{_+":"+_.upper}:panic("bad result")
 if inputs[0]!="a":panic("mutated input")
if t.map(["a","b"],1,1,0,{_+str(offset)})? !=["a17","b17"]:panic("capture")
if t.map([],2,1,0,transform)?.len!=0:panic("empty")
if t.map(["x"]*24,3,3,0,ids)?.uniq.len<2:panic("no overlap")
if t.worker()!=0||t.cancel()||t.drain()||t.cancelled()||t.wait(0):panic("owner context")
for n in [0,65]:
 if (t.map(inputs,n,1,0,transform)??[]).len!=0:panic("worker bound")
for n in [-1,0,4097]:
 if (t.map(inputs,1,n,0,transform)??[]).len!=0:panic("queue bound")
match t.map(["x","broken"]+inputs,2,1,0,transform):
 Err(e):print(e)
 Ok(_):panic("worker failed")
match t.map(["cancel"]+inputs,2,1,0,pause):
 Err(e):print(e)
 Ok(_):panic("cancel ignored")
match t.map(inputs,2,1,20,pause):
 Err(e):print(e)
 Ok(_):panic("deadline ignored")
print((t.map(["x"],2,1,0,transform)?)[0])
"#,
    );
    d.ok(&["check", "--library"]);
    assert_eq!(
        d.ok(&["run"]),
        "bad row\ntask scope cancelled\ntask scope deadline expired\nx:X\n"
    );
}

#[test]
fn task_effects_are_checked_transitively() {
    let d = Scratch::project();
    for (program, expected) in [
        (
            "top=\"a\"\ninner(x)=top+x\njob(x)=inner(x)",
            "read a top-level value",
        ),
        ("job(x)=\n print(x)\n x", "process I/O"),
        (
            "inner(x)=\n print(x)\n x\njob(x)=[x].map(inner)[0]",
            "process I/O",
        ),
        ("job(x)=(t.map([x],1,1,0,{_})?)[0]", "another worker scope"),
        ("bad(x)=\n exit(2)\n x\njob(x)=bad(x)", "exit or panic"),
        (
            "id(x)=x\ncall(f:str->str,x)=f(x)\njob(x)=call(id,x)",
            "dynamic function",
        ),
        ("job(x)=x.len", "str"),
        ("job(x)=args[0]", "process I/O"),
    ] {
        d.write(
            "src/main.th",
            &format!("use std.tasks as t\n{program}\nprint(t.map([\"a\"],2,1,0,job)?)\n"),
        );
        let out = d.invoke(&["check", "--diagnostic-format=json"]);
        let json = String::from_utf8_lossy(&out.stdout);
        assert!(
            !out.status.success() && json.contains("THORN_TYPE") && json.contains(expected),
            "{program}: {json}"
        );
    }
    for captured in ["\"shared\"", "[42]", "{\"a\":2}"] {
        d.write(
            "src/main.th",
            &format!(
                "use std.tasks\ns={captured}\nprint(tasks.map([\"a\"],2,1,0,{{_+str(s)}})?)\n"
            ),
        );
        let out = d.invoke(&["check"]);
        assert!(
            !out.status.success()
                && String::from_utf8_lossy(&out.stderr).contains("managed captures"),
            "{out:?}"
        );
    }
    d.write("src/main.th","use std.tasks as t\nuse std.time\njob(x)=str(time.unix_ms()?)\nprint(t.map([\"a\"],1,1,0,job)?)\n");
    let bad = d.invoke(&["check"]);
    assert!(
        !bad.status.success() && String::from_utf8_lossy(&bad.stderr).contains("host or native"),
        "{bad:?}"
    );
}

#[test]
fn task_traps_keep_checked_semantics() {
    let d = Scratch::project();
    d.write(
        "src/main.th",
        r#"use std.tasks
job(x:str)=str(100//int(x))
print(tasks.map(["0"],1,1,0,job)?)
"#,
    );
    let o = d.invoke(&["run"]);
    assert_eq!(o.status.code(), Some(101), "{o:?}");
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("division by zero"),
        "{o:?}"
    );
}

#[test]
fn invalid_serve_closes_the_owned_listener() {
    let d = Scratch::project();
    d.write(
        "src/main.th",
        r#"use std.http
respond(r:http.Request)=http.Response(200,"text/plain","ok")
match http.serve(1,1,1,1000,respond):
 Err(e):print(e)
 Ok(_):panic("missing listener accepted")
for i in range(3):
 http.listen(0)?
 match http.serve(1,0,1,1000,respond):
  Err(e):print(e)
  Ok(_):panic("bad worker count accepted")
"#,
    );
    assert_eq!(
        d.ok(&["run"]),
        format!(
            "serve requires an idle HTTP listener\n{}",
            "workers must be between 1 and 64\n".repeat(3)
        )
    );
}
