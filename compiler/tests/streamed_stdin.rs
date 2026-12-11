//! When a loop reads standard input in blocks instead of whole. Native behavior, the same pieces
//! either way, is covered by the golden tests `stream_*`.
use thorn::{compile_to_c, diag::Source, Options};

fn streams(code: &str) -> bool {
    [false, true].into_iter().all(|v1| {
        let mut s = Source::new("stream.th", code);
        let c = compile_to_c(&mut s, Options { v1 }).unwrap();
        c.contains("rt_stdin_next_line(&") || c.contains("rt_stdin_next_ws(&")
    })
}

#[test]
fn streams_the_only_use_of_stdin() {
    for p in [
        "for l in stdin.lines:print(l)\n",
        "for w in stdin.split:print(w)\n",
        "n=0\nif n==0:\n for l in stdin.lines:n+=1\nprint(n)\n",
        "for i in range(3):print(i)\nfor l in stdin.lines:print(l)\nprint(1)\n",
        // A constant slice skips pieces first.
        "for l in stdin.lines[1:]:print(l)\n",
        "for w in stdin.split[0:]:print(w)\n",
    ] {
        assert!(streams(p), "expected a streamed loop: {p}");
    }
}

#[test]
fn keeps_the_input_when_it_can_be_seen_again() {
    for p in [
        // A second use of stdin, before or after the loop.
        "for l in stdin.lines:print(l)\nprint(stdin.len)\n",
        "print(stdin.len)\nfor l in stdin.lines:print(l)\n",
        "for l in stdin.lines:print(l)\nfor l in stdin.lines:print(l)\n",
        // The loop could run more than once.
        "for i in range(2):\n for l in stdin.lines:print(i,l)\n",
        "n=0\nwhile n<2:\n n+=1\n for l in stdin.lines:print(l)\n",
        "f()=\n for l in stdin.lines:print(l)\n 0\nprint(f())\n",
        // A use inside a function or a lambda.
        "f()=stdin.len\nfor l in stdin.lines:print(l,f())\n",
        "for l in stdin.lines:print([1].map{_+stdin.len})\n",
        // Not a plain loop over the pieces.
        "for i,l in stdin.lines.enumerate:print(i,l)\n",
        "print(stdin.lines.len)\n",
        // A slice that needs the end of the input, or a start not known yet.
        "for l in stdin.lines[-2:]:print(l)\n",
        "for l in stdin.lines[1:3]:print(l)\n",
        "k=1\nfor l in stdin.lines[k:]:print(l)\n",
    ] {
        assert!(!streams(p), "unexpected streamed loop: {p}");
    }
}
