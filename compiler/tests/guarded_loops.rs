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
        "f(x)=x+1\na=[1,2,3]\nfor i in range(3):a[i]=a[i]+f(a[i])\nprint(a)\n",
        "f(&a)=\n for i in range(3):a[i]=a[i]+a[i]\n 0\na=[1,2,3];print(f(&a))\n",
    ] {
        assert!(!emits(p, true), "unexpected fast path: {p}");
        if !p.contains('&') {
            assert!(!emits(p, false), "unexpected fast path in v0: {p}");
        }
    }
}

/// More than one list, indexes offset by a constant or by a local the loop never assigns, loops
/// that count down, branches and top-level numbers.
#[test]
fn applies_to_affine_indexes_over_several_lists() {
    for p in [
        "a=[1,2,3];b=[3,2,1]\nfor i in range(3):a[i]=a[i]+b[i]\nprint(a)\n",
        "a=[1,2,3,4]\nfor i in range(3):a[i+1]=a[i+1]+a[i]\nprint(a)\n",
        "n=int(stdin)\na=[0]*(n+1)\nfor i in range(n,0,-1):a[i]=a[i-1]+i\nprint(a)\n",
        "n=int(stdin)\nw=2\nd=[1]*n\nfor c in range(n-1,w-1,-1):\n q=d[c-w]+1\n if q>d[c]:d[c]=q\nprint(d)\n",
        "n=int(stdin)\nx=3.0\nr=[0.0]*n;y=[1.5]*n\nfor j in range(n):r[j]+=x*y[j]\nprint(r)\n",
        "B=10\nn=int(stdin)\na=[7]*n\nfor i in range(n):\n if a[i]<0:break\n a[i]=min(a[i]%B,max(a[i],1))\nprint(a)\n",
        "n=int(stdin)\nk=1\na=[1]*(n+2)\nfor i in range(n):a[i]=a[k+1]+(i>0?a[i]:0)\nprint(a)\n",
    ] {
        assert!(emits(p, false), "no fast path: {p:?}");
        assert!(emits(p, true), "no fast path in v1: {p:?}");
    }
}

/// An index that may change while the loop runs, or that is not increasing in its counter, keeps
/// the checks.
#[test]
fn excludes_indexes_without_an_affine_form() {
    for p in [
        // the offset changes inside the loop
        "n=int(stdin)\nw=1\na=[0]*n\nfor i in range(1,n):\n a[i]=a[i-w]+1\n w=1\nprint(a)\n",
        // two counters, a counter subtracted, an index read from a list
        "a=[0]*9\nfor i in range(3):\n for j in range(3):a[i+j]=a[i]+1\nprint(a)\n",
        "n=int(stdin)\na=[0]*n\nfor i in range(n):a[n-1-i]=a[i]+1\nprint(a)\n",
        "n=int(stdin)\nw=n-1\na=[0]*n\nfor i in range(n):a[w-i]=a[i]+1\nprint(a)\n",
        "n=int(stdin)\na=[0]*n\nfor i in range(n):a[a[i]]=a[i]+1\nprint(a)\n",
        // a list of strings, and a counter assigned in the loop
        "n=int(stdin)\na=[\"x\"]*n\nb=[0]*n\nfor i in range(n):b[i]=a[i].len\nprint(b)\n",
        // the offset is the variable of a loop inside: it changes from step to step
        "n=int(stdin)\na=[0]*(n+1)\nw=0\nfor i in range(n):\n a[i]=a[i+w]+1\n for w in range(3):a[w]+=1\nprint(a)\n",
    ] {
        assert!(!emits(p, false), "unexpected fast path: {p:?}");
        assert!(!emits(p, true), "unexpected fast path in v1: {p:?}");
    }
}

/// Bounds or a step known only at run time (or a start below zero, or a step other than 1) are
/// checked by the test at entry: for the sign of the step, the least and greatest index within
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
                guard.contains(" > 0 ? (") && guard.contains("rt_gin(") && guard.contains("len_"),
                "entry test without run-time bounds: {guard}"
            );
        }
    }
}

fn c_of(code: &str, v1: bool) -> String {
    let mut s = Source::new("guard.th", code);
    compile_to_c(&mut s, Options { v1 }).unwrap()
}

/// Characters of a string compared with `==` or `!=` are read as bytes when the entry test finds
/// the string ASCII; any other use of a character keeps the loop checked.
#[test]
fn reads_compared_ascii_characters_as_bytes() {
    let ed = "ed(a,b)=\n p=range(b.len+1)\n for i in range(a.len):\n  c=[i+1]*(b.len+1)\n  for j in range(b.len):c[j+1]=min(min(p[j+1],c[j])+1,p[j]+(a[i]==b[j]?0:1))\n  p=c\n p[-1]\nprint(ed(stdin.trim,\"kitten\"))\n";
    for v1 in [false, true] {
        let c = c_of(ed, v1);
        let guard = c.lines().find(|l| l.contains(MARK)).expect("no fast path");
        assert!(
            guard.contains("str_is_ascii(") && guard.contains("str_bytes("),
            "{guard}"
        );
        assert!(c.contains("(RtCh){(unsigned char)"), "no byte read");
    }
    for p in [
        "s=stdin.trim\nb=[0]*s.len\nfor i in range(s.len):b[i]=s[i]<\"m\"?1:0\nprint(b)\n",
        "s=stdin.trim\nb=[0]*s.len\nfor i in range(s.len):b[i]=ord(s[i])\nprint(b)\n",
        "s=stdin.trim\nb=[0]*s.len\nfor i in range(s.len):b[i]=s[i]==\"é\"?1:0\nprint(b)\n",
    ] {
        assert!(!emits(p, false), "unexpected fast path: {p:?}");
    }
}

/// Reloads of a carried element, `tN = (list)->data[var + INT64_C(k)];`: a guarded read of an
/// offset index has parentheses inside the brackets, and the load before the loop an `if`.
fn reloads(c: &str) -> usize {
    c.lines()
        .map(str::trim)
        .filter(|l| l.starts_with('t') && l.contains(")->data[v") && l.contains(" + INT64_C("))
        .filter(|l| l.ends_with(")];") && !l.contains("if ("))
        .count()
}

/// A list written at `i+k` and read at `i+k-step` carries that element in a variable, reloaded at
/// the end of each step of its own loop only. A `continue` would skip the reload.
#[test]
fn carries_recurrences_in_a_variable() {
    let carried = [
        "n=int(stdin)\na=[0]*(n+1)\nfor i in range(n):a[i+1]=a[i]+i\nprint(a)\n",
        "n=int(stdin)\nb=[1]*n\nfor i in range(n-1,0,-1):b[i-1]=b[i]*2\nprint(b)\n",
        "n=int(stdin)\nd=[0.5]*(n+1)\nfor i in range(n):\n if d[i]>9.0:break\n d[i+1]=d[i]*1.5\nprint(d)\n",
    ];
    for p in carried {
        for v1 in [false, true] {
            assert_eq!(reloads(&c_of(p, v1)), 1, "{p:?}");
        }
    }
    // an inner loop reads the carried element; only the outer loop reloads it
    let nested = "n=int(stdin)\na=[1]*(n+1)\nb=[0]*3\nfor i in range(n):\n a[i+1]=a[i]*2\n for j in range(3):b[j]+=a[i]+j\nprint(a,b)\n";
    assert_eq!(reloads(&c_of(nested, false)), 1);
    for p in [
        // a continue, two forms of write, a step of 2
        "n=int(stdin)\na=[0]*(n+1)\nfor i in range(n):\n if a[i]>5:continue\n a[i+1]=a[i]+i\nprint(a)\n",
        "n=int(stdin)\na=[0]*(n+1)\nfor i in range(n):\n a[i+1]=a[i]+1\n a[i]=0\nprint(a)\n",
        "n=int(stdin)\na=[0]*(n+2)\nfor i in range(0,n,2):a[i+1]=a[i]+1\nprint(a)\n",
    ] {
        let c = c_of(p, false);
        assert!(c.contains(MARK), "no fast path: {p:?}");
        assert_eq!(reloads(&c), 0, "carried: {p:?}");
    }
}
