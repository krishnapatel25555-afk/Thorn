//! Code-shape and bailout tests for guarded loops. Native behavior is covered by the golden tests.
use thorn::{compile_to_c, diag::Source, Options};

const MARK: &str = "/* guarded list loop */";
fn emits(code: &str, v1: bool) -> bool {
    let mut s = Source::new("guard.th", code);
    compile_to_c(&mut s, Options { v1 }).unwrap().contains(MARK)
}

#[test]
fn applies_in_both_modes() {
    let prog = "a=[1,2,3]\nfor i in range(3):a[i]=a[i]+a[i]\nprint(a)\n";
    assert!(emits(prog, false));
    assert!(emits(prog, true));
}

#[test]
fn excludes_effects_and_unproved_subscripts() {
    for p in [
        "a=[1,2,3]\nfor i in range(3):\n i=2\n a[i]=a[i]+a[i]\nprint(a)\n",
        "a=[1,2,3]\nfor i in range(3):\n a[i]=a[i]+a[i]\n a.push(4)\nprint(a)\n",
        "a=[1,2,3]\nfor i in range(3):\n a[i]=a[i]+a[i]\n b=a\nprint(a)\n",
        "a=[1,2,3]\nfor i in range(3):a[i]=a[i]+a[0-i]\nprint(a)\n",
        "a=[1,2,3];b=[3,2,1]\nfor i in range(3):a[i]=a[i]+b[i]\nprint(a)\n",
        "f(x)=x+1\na=[1,2,3]\nfor i in range(3):a[i]=a[i]+f(a[i])\nprint(a)\n",
        "f(&a)=\n for i in range(3):a[i]=a[i]+a[i]\n 0\na=[1,2,3];print(f(&a))\n",
    ] {
        assert!(!emits(p, true), "unexpected fast path: {p}");
        if !p.contains('&') {
            assert!(!emits(p, false), "unexpected fast path in v0: {p}");
        }
    }
}

/// Bounds or a step known only at run time (or a start below zero, or a step other than 1) are
/// checked by the test at entry: a step above zero, a start at zero or above and an end within
/// the list. Otherwise the loop runs with its checks.
#[test]
fn checks_runtime_bounds_at_entry() {
    for p in [
        "a=[1,2,3]\nfor i in range(-1,3):a[i]=a[i]+a[i]\nprint(a)\n",
        "a=[1,2,3]\nfor i in range(0,3,2):a[i]=a[i]+a[i]\nprint(a)\n",
        "n=int(stdin)\ns=[true]*(n+1)\nfor j in range(4,n+1,2):s[j]=false\nprint(s)\n",
        // an inner loop starting at an outer variable whose bounds are known only at run time:
        // the outer loop is not versioned, and the inner one checks its own start at entry
        "a=[1,2,3]\nfor j in range(-5,3):\n for k in range(j,3):a[k]=a[k]+a[k]\nprint(a)\n",
    ] {
        for v1 in [false, true] {
            let mut s = Source::new("guard.th", p);
            let c = compile_to_c(&mut s, Options { v1 }).unwrap();
            let guard = c
                .lines()
                .find(|l| l.contains(MARK))
                .unwrap_or_else(|| panic!("no fast path: {p}"));
            assert!(
                guard.contains(" > 0 && ")
                    && guard.contains(" >= 0 && ")
                    && guard.contains("->len)"),
                "entry test without run-time bounds: {guard}"
            );
        }
    }
}
