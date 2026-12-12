//! Splits a generated program into two C files that compile at the same time.
//!
//! Most of a build is the C compiler optimizing one translation unit on one thread (rustc
//! compiles a crate in parallel units). A program's type-specialized map insertion and sort
//! routines are large, and each call does enough work (hashing and probing, or a whole sort)
//! that a call costs little next to it. They move to a second file, compiled beside the first.
//!
//! Both files hold the whole program text, so every type, declaration and small helper is in
//! each, as `static` copies. The first replaces each moved definition with a declaration; the
//! second keeps them, with external linkage, and leaves out `main`, so its C compiler discards
//! the rest as unused. Nothing is split when a moved routine could reach a variable at file
//! scope, of which the two files would each have a copy of their own.

use std::collections::{HashMap, HashSet};

/// The two files, without the runtime's `#include`.
pub struct Parts {
    /// The program, with the moved routines only declared.
    pub main: String,
    /// The moved routines, and copies of what they use.
    pub helpers: String,
}

/// The routines worth a file of their own, by the prefix the code generator names them with
/// (followed by the type's number): map insertion and the sorts.
const MOVED: [&str; 5] = ["slot_T", "set_T", "msort_T", "sortperm_T", "sorttop_T"];

fn is_moved(name: &str) -> bool {
    MOVED.iter().any(|p| {
        name.strip_prefix(p)
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Every identifier in a line of C, including those in strings and comments, which only makes
/// what counts as used larger.
fn idents(line: &str) -> impl Iterator<Item = &str> {
    let b = line.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < b.len() {
            if (b[i].is_ascii_alphabetic() || b[i] == b'_') && (i == 0 || !ident_byte(b[i - 1])) {
                let start = i;
                while i < b.len() && ident_byte(b[i]) {
                    i += 1;
                }
                return Some(&line[start..i]);
            }
            i += 1;
        }
        None
    })
}

/// The function a line at column 0 declares or defines: the identifier before its first
/// parenthesis, unless an `=` comes first (an initialized variable).
fn fn_name(line: &str) -> Option<&str> {
    let head = &line[..line.find('(')?];
    if head.contains('=') {
        return None;
    }
    let start = head
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(0, |i| i + 1);
    Some(&head[start..]).filter(|n| !n.is_empty())
}

fn at_column_0(line: &str) -> bool {
    line.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && !["typedef", "struct", "union", "enum"]
            .iter()
            .any(|k| line.starts_with(k))
}

/// The function whose definition starts on this line and ends at the next line that is `}`.
fn def_start(line: &str) -> Option<&str> {
    let t = line.trim_end();
    (at_column_0(t) && t.ends_with('{') && !t.contains(';'))
        .then(|| fn_name(t))
        .flatten()
}

/// A whole definition on one line, such as `static inline bool has_T3(T3 m, Str k) { ... }`.
fn one_line_def(line: &str) -> Option<&str> {
    let t = line.trim_end();
    let (paren, brace) = (t.find('(')?, t.find('{')?);
    (at_column_0(t) && paren < brace && t.ends_with('}'))
        .then(|| fn_name(t))
        .flatten()
}

/// The function a prototype such as `static T3 alloc_T3(int64_t cap);` declares.
fn prototype(line: &str) -> Option<&str> {
    let t = line.trim_end();
    (at_column_0(t) && t.ends_with(");") && !t.contains('{'))
        .then(|| fn_name(t))
        .flatten()
}

/// A variable at file scope that the program can change, which each file would have a copy
/// of: `static Str lit_3;` but not `static const RtSpec spec_0 = {...};`.
fn mutable_global(line: &str) -> Option<&str> {
    let t = line.trim_end();
    if !t.starts_with("static ") || t.starts_with("static const ") || !t.ends_with(';') {
        return None;
    }
    let head = t.split('=').next().unwrap_or(t);
    let head = head.split('[').next().unwrap_or(head);
    if head.contains('(') {
        // A prototype; or a function pointer, which `idents` would name by its type: the
        // caller treats an unknown variable as a reason not to split.
        return prototype(t).is_none().then_some("");
    }
    idents(head).last()
}

fn destatic(line: &str) -> &str {
    line.strip_prefix("static inline ")
        .or_else(|| line.strip_prefix("static "))
        .unwrap_or(line)
}

/// The two files, or `None` when there is nothing worth moving or the text is not in the shape
/// the code generator writes.
pub fn split<'a>(body: &'a str) -> Option<Parts> {
    let lines: Vec<&'a str> = body.split('\n').collect();
    // Definitions over several lines, by name: their first and last lines.
    let mut defs: HashMap<&str, (usize, usize)> = HashMap::new();
    let mut one_line: HashMap<&str, usize> = HashMap::new();
    let mut globals: HashSet<&str> = HashSet::new();
    // Functions named outside every function, as in a table of function values.
    let mut roots: Vec<&str> = vec!["thorn_main", "main", "init_lits"];
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        if let Some(name) = def_start(l) {
            let end = (i + 1..lines.len()).find(|&j| lines[j] == "}")?;
            if one_line.contains_key(name) || defs.insert(name, (i, end)).is_some() {
                return None;
            }
            i = end + 1;
            continue;
        }
        if let Some(name) = one_line_def(l) {
            if defs.contains_key(name) || one_line.insert(name, i).is_some() {
                return None;
            }
        } else if prototype(l).is_none() {
            match mutable_global(l) {
                Some("") => return None,
                Some(g) => {
                    globals.insert(g);
                }
                None => roots.extend(idents(l)),
            }
        }
        i += 1;
    }
    let text = |name: &str| -> &[&str] {
        match (defs.get(name), one_line.get(name)) {
            (Some(&(a, b)), _) => &lines[a..=b],
            (None, Some(&k)) => &lines[k..=k],
            (None, None) => &[],
        }
    };
    let is_fn = |w: &str| defs.contains_key(w) || one_line.contains_key(w);
    // The functions these can run, themselves included.
    let reach = |from: Vec<&'a str>| -> HashSet<&'a str> {
        let mut seen = HashSet::new();
        let mut stack: Vec<&'a str> = from.into_iter().filter(|w| is_fn(w)).collect();
        while let Some(n) = stack.pop() {
            if seen.insert(n) {
                for line in text(n) {
                    stack.extend(idents(line).filter(|w| is_fn(w) && !seen.contains(w)));
                }
            }
        }
        seen
    };
    // What the program can run, from main and the tables outside functions.
    let used = reach(roots);
    let moved: HashSet<&str> = used
        .iter()
        .copied()
        .filter(|n| defs.contains_key(n) && is_moved(n))
        .collect();
    if moved.is_empty() || !defs.contains_key("main") {
        return None;
    }
    // The moved routines and everything they call must keep away from file-scope variables.
    for n in reach(moved.iter().copied().collect()) {
        if text(n)
            .iter()
            .any(|line| idents(line).any(|w| globals.contains(w)))
        {
            return None;
        }
    }
    let main_start = defs.get("main").map(|&(a, _)| a);
    let mut main = String::with_capacity(body.len() + 64);
    let mut helpers = String::with_capacity(body.len() + 64);
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        if let Some(name) = def_start(l).filter(|n| moved.contains(n)) {
            let (_, end) = defs[name];
            let header = destatic(l).trim_end();
            main.push_str(header.strip_suffix('{')?.trim_end());
            main.push_str(";\n");
            helpers.push_str(header);
            helpers.push('\n');
            for line in &lines[i + 1..=end] {
                helpers.push_str(line);
                helpers.push('\n');
            }
            i = end + 1;
            continue;
        }
        if Some(i) == main_start {
            let (_, end) = defs["main"];
            for line in &lines[i..=end] {
                main.push_str(line);
                main.push('\n');
            }
            i = end + 1;
            continue;
        }
        let line = match prototype(l) {
            Some(n) if moved.contains(n) => destatic(l),
            _ => l,
        };
        main.push_str(line);
        helpers.push_str(line);
        if i + 1 < lines.len() {
            main.push('\n');
            helpers.push('\n');
        }
        i += 1;
    }
    Some(Parts { main, helpers })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRAM: &str = "\
typedef struct T3_ *T3;
static Str lit_0;
static const RtSpec spec_0 = {1, 2};
static int64_t *slot_T3(T3 *p, Str k);
static void msort_T4(T4 *p);
static inline bool has_T3(T3 m, Str k) { return find_T3(m, k) >= 0; }
static int64_t find_T3(T3 m, Str k) {
    return -1;
}
static int64_t *slot_T3(T3 *p, Str k) {
    if (find_T3(*p, k) >= 0) return NULL;
    return NULL;
}
static void msort_T4(T4 *p) {
    (void)p;
}
static void thorn_main(void) {
    slot_T3(&m, lit_0);
}
int main(int argc, char **argv) {
    thorn_main();
    return 0;
}
";

    #[test]
    fn moves_used_map_insertion_and_keeps_unused_sorts() {
        let p = split(PROGRAM).expect("split");
        // The main file declares the moved routine instead of defining it.
        assert!(p.main.contains("int64_t *slot_T3(T3 *p, Str k);\n"));
        assert!(!p.main.contains("static int64_t *slot_T3"));
        assert!(!p.main.contains("if (find_T3(*p, k) >= 0)"));
        assert!(p.main.contains("int main(int argc"));
        // msort_T4 is never called: it stays where it was, static, in both.
        assert!(p.main.contains("static void msort_T4(T4 *p) {"));
        // The helpers file defines it with external linkage, has what it calls, and no main.
        assert!(p
            .helpers
            .contains("int64_t *slot_T3(T3 *p, Str k) {\n    if (find_T3"));
        assert!(!p.helpers.contains("static int64_t *slot_T3"));
        assert!(p.helpers.contains("static int64_t find_T3(T3 m, Str k) {"));
        assert!(!p.helpers.contains("int main("));
    }

    #[test]
    fn nothing_to_move() {
        let program = PROGRAM.replace("    slot_T3(&m, lit_0);\n", "");
        assert!(split(&program).is_none());
    }

    #[test]
    fn a_moved_routine_reaching_a_global_is_not_split() {
        let program = PROGRAM.replace("    return -1;", "    return lit_0 ? 0 : -1;");
        assert!(split(&program).is_none());
    }

    #[test]
    fn duplicate_definitions_are_not_split() {
        let single = "static inline bool has_T3(T3 m, Str k) { return false; }";
        let multi = "static int64_t find_T3(T3 m, Str k) { return 0; }";
        for extra in [single, multi] {
            assert!(split(&format!("{extra}\n{PROGRAM}")).is_none());
            assert!(split(&format!("{PROGRAM}{extra}\n")).is_none());
        }
    }

    #[test]
    fn unterminated_definition_is_not_split() {
        let program = PROGRAM.replace(
            "int main(int argc, char **argv) {\n    thorn_main();\n    return 0;\n}\n",
            "int main(void) {\n",
        );
        assert!(split(&program).is_none());
    }

    #[test]
    fn names() {
        assert!(is_moved("slot_T12") && is_moved("sorttop_T3"));
        assert!(!is_moved("slot_T") && !is_moved("slot_Tx") && !is_moved("unique_T3"));
        assert_eq!(
            fn_name("static int64_t *slot_T3(T3 *p, Str k) {"),
            Some("slot_T3")
        );
        assert_eq!(fn_name("static const RtSpec s = f(1);"), None);
        assert_eq!(mutable_global("static Str lit_0;"), Some("lit_0"));
        assert_eq!(mutable_global("static int64_t g0 = 0;"), Some("g0"));
        assert_eq!(mutable_global("static int64_t tbl[4];"), Some("tbl"));
        assert_eq!(mutable_global("static const RtSpec spec_0 = {1};"), None);
        assert_eq!(mutable_global("static void (*fp)(int);"), Some(""));
        assert_eq!(
            idents("a1 0x1F _b(c);").collect::<Vec<_>>(),
            ["a1", "_b", "c"]
        );
    }
}
