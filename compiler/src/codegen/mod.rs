//! C code generation from the typed IR.
//!
//! Ownership model in the generated C: every variable, field and container slot owns one reference
//! to its value. Expression results are either *borrowed* (a reference someone else owns) or
//! *owned* (+1, held in a temporary that is released at the end of the statement unless it is moved
//! into a slot). Temporaries are declared at the top of the function, zeroed after release, and
//! released on every exit path, so no path leaks or double-frees.

mod templates;

use crate::ast::{BinOp, UnOp};
use crate::check::block_diverges;
use crate::diag::Source;
use crate::tir::*;
use crate::types::{ClosureOrigin, Ty, TyKind, TypeTable};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use templates::fill;

pub const RUNTIME: &str = include_str!("../../runtime/thorn_rt.h");

pub fn generate(p: TProgram, src: &Source) -> String {
    let mut g = Gen {
        t: p.types,
        fns: &p.fns,
        globals: &p.globals,
        src,
        fwd: String::new(),
        structs: String::new(),
        bodies: String::new(),
        protos: String::new(),
        helpers: String::new(),
        code: String::new(),
        emitted: HashSet::new(),
        struct_done: HashSet::new(),
        sortperm_done: HashSet::new(),
        lazy_done: HashSet::new(),
        lits: Vec::new(),
        lit_ids: HashMap::new(),
        specs: String::new(),
        spec_count: 0,
    };
    g.run(p.main)
}

struct Gen<'a> {
    t: TypeTable,
    fns: &'a [TFn],
    globals: &'a [(String, Ty)],
    src: &'a Source,
    fwd: String,
    structs: String,
    bodies: String,
    protos: String,
    helpers: String,
    code: String,
    emitted: HashSet<Ty>,
    struct_done: HashSet<Ty>,
    sortperm_done: HashSet<Ty>,
    /// Helpers generated on first use, by name.
    lazy_done: HashSet<String>,
    lits: Vec<String>,
    lit_ids: HashMap<String, usize>,
    specs: String,
    spec_count: usize,
}

/// What a list-consuming builtin walks: a list value (C expression and type) or a range of ints.
enum Seq {
    List(String, Ty),
    Range {
        lo: String,
        hi: String,
        step: String,
    },
}

/// A C expression and whether it carries an owned (+1) reference held in a temporary.
#[derive(Clone)]
struct Val {
    c: String,
    owned: bool,
}

impl Val {
    fn b(c: impl Into<String>) -> Val {
        Val {
            c: c.into(),
            owned: false,
        }
    }
}

struct Fx<'f> {
    f: &'f TFn,
    out: String,
    decls: Vec<String>,
    ntmp: u32,
    frames: Vec<Vec<(String, Ty)>>,
    loops: Vec<usize>,
    /// Locals (and owned parameters) released when the function exits.
    owned_locals: Vec<LocalId>,
    indent: usize,
}

impl<'a> Gen<'a> {
    // ============================================================ types

    fn kind(&self, t: Ty) -> TyKind {
        self.t.kind(self.t.shallow(t)).clone()
    }

    fn cty(&self, t: Ty) -> String {
        match self.kind(t) {
            TyKind::Int => "int64_t".into(),
            TyKind::Float => "double".into(),
            TyKind::Bool => "bool".into(),
            TyKind::Str => "Str".into(),
            TyKind::Unit | TyKind::Never => "void".into(),
            _ => format!("T{}", self.t.shallow(t).0),
        }
    }

    fn key(&self, t: Ty) -> String {
        match self.kind(t) {
            TyKind::Int => "int".into(),
            TyKind::Float => "float".into(),
            TyKind::Bool => "bool".into(),
            TyKind::Str => "str".into(),
            _ => format!("T{}", self.t.shallow(t).0),
        }
    }

    fn managed(&self, t: Ty) -> bool {
        self.t.is_managed(t)
    }

    fn is_void(&self, t: Ty) -> bool {
        matches!(self.kind(t), TyKind::Unit | TyKind::Never)
    }

    /// Emit declarations and helpers for `t` and everything it contains.
    fn ensure(&mut self, t: Ty) {
        let t = self.t.shallow(t);
        if !self.emitted.insert(t) {
            return;
        }
        let kind = self.kind(t);
        match &kind {
            TyKind::Int
            | TyKind::Float
            | TyKind::Bool
            | TyKind::Str
            | TyKind::Unit
            | TyKind::Never
            | TyKind::Var(_) => return,
            TyKind::List(e) | TyKind::Set(e) => self.ensure(*e),
            TyKind::Map(k, v) => {
                self.ensure(*k);
                self.ensure(*v);
            }
            TyKind::Tuple(items) => items.iter().for_each(|&i| self.ensure(i)),
            TyKind::Record(r) => {
                let fields: Vec<Ty> = self.t.records[*r as usize]
                    .fields
                    .iter()
                    .map(|f| f.1)
                    .collect();
                fields.into_iter().for_each(|f| self.ensure(f));
            }
            TyKind::Enum(e) => {
                let fields: Vec<Ty> = self.t.enums[*e as usize]
                    .variants
                    .iter()
                    .flat_map(|v| v.fields.iter().map(|f| f.1))
                    .collect();
                // forward-declare first: enum payloads may refer back to the enum itself
                let c = self.cty(t);
                writeln!(self.fwd, "typedef struct {c}_box {c}_box;\ntypedef struct {{ int32_t tag; {c}_box *box; }} {c};").unwrap();
                fields.into_iter().for_each(|f| self.ensure(f));
            }
            TyKind::Closure(c) => {
                let caps: Vec<Ty> = self.t.closures[*c as usize]
                    .captures
                    .iter()
                    .map(|f| f.1)
                    .collect();
                caps.into_iter().for_each(|f| self.ensure(f));
            }
        }
        let (c, k) = (self.cty(t), self.key(t));
        match kind {
            TyKind::List(e) => {
                writeln!(self.fwd, "typedef struct {c}_ *{c};").unwrap();
                let (ec, ek) = (self.cty(e), self.key(e));
                let pairs = [
                    ("$L", c.as_str()),
                    ("$K", k.as_str()),
                    ("$E", ec.as_str()),
                    ("$EK", ek.as_str()),
                ];
                self.bodies += &fill(templates::LIST_STRUCT, &pairs);
                self.protos += &fill(templates::LIST_PROTOS, &pairs);
                self.helpers += &fill(templates::LIST_BODY, &pairs);
                if self.t.supports_eq(e) {
                    self.protos += &fill(templates::LIST_EQ_PROTOS, &pairs);
                    self.helpers += &fill(templates::LIST_EQ_BODY, &pairs);
                }
                if self.t.supports_hash(e) {
                    writeln!(self.protos, "static uint64_t hash_{k}({c} a);").unwrap();
                    self.helpers += &fill(templates::LIST_HASH, &pairs);
                }
                if self.t.supports_ord(e) {
                    self.protos += &fill(templates::LIST_ORD_PROTOS, &pairs);
                    self.helpers += &fill(templates::LIST_ORD_BODY, &pairs);
                }
                if e == Ty::STR {
                    writeln!(self.protos, "static {c} from_strs_{k}(RtStrs v);").unwrap();
                    self.helpers += &fill(templates::LIST_FROM_STRS, &pairs);
                }
            }
            TyKind::Map(kt, vt) => self.emit_map(t, kt, Some(vt)),
            TyKind::Set(e) => self.emit_map(t, e, None),
            TyKind::Tuple(_) | TyKind::Record(_) | TyKind::Closure(_) => {
                writeln!(self.fwd, "typedef struct {c} {c};").unwrap();
                self.emit_struct(t);
            }
            TyKind::Enum(e) => self.emit_enum(t, e),
            _ => {}
        }
    }

    fn fields_of(&self, t: Ty) -> Vec<(String, Ty)> {
        match self.kind(t) {
            TyKind::Tuple(items) => items
                .iter()
                .enumerate()
                .map(|(i, &ty)| (format!("f{i}"), ty))
                .collect(),
            TyKind::Record(r) => self.t.records[r as usize]
                .fields
                .iter()
                .enumerate()
                .map(|(i, f)| (format!("f{i}"), f.1))
                .collect(),
            TyKind::Closure(c) => self.t.closures[c as usize]
                .captures
                .iter()
                .enumerate()
                .map(|(i, f)| (format!("c{i}"), f.1))
                .collect(),
            _ => vec![],
        }
    }

    /// By-value struct (tuple, record, closure environment) plus its helpers.
    fn emit_struct(&mut self, t: Ty) {
        if !self.struct_done.insert(t) {
            return;
        }
        let fields = self.fields_of(t);
        // fields held by value must be complete types first
        for (_, ft) in &fields {
            if matches!(
                self.kind(*ft),
                TyKind::Tuple(_) | TyKind::Record(_) | TyKind::Closure(_)
            ) {
                self.emit_struct(*ft);
            }
        }
        let (c, k) = (self.cty(t), self.key(t));
        let mut s = format!("struct {c} {{");
        if fields.is_empty() {
            s += " char unused;";
        }
        for (n, ft) in &fields {
            write!(s, " {} {n};", self.cty(*ft)).unwrap();
        }
        s += " };\n";
        self.structs += &s;
        let kind = self.kind(t);
        let mut retain = format!("static inline {c} retain_{k}({c} x) {{");
        let mut release = format!("static inline void release_{k}({c} x) {{");
        for (n, ft) in &fields {
            if self.managed(*ft) {
                write!(retain, " retain_{}(x.{n});", self.key(*ft)).unwrap();
                write!(release, " release_{}(x.{n});", self.key(*ft)).unwrap();
            }
        }
        retain += " return x; }\n";
        release += " (void)x; }\n";
        writeln!(
            self.protos,
            "static inline {c} retain_{k}({c} x);\nstatic inline void release_{k}({c} x);"
        )
        .unwrap();
        self.helpers += &retain;
        self.helpers += &release;
        if matches!(kind, TyKind::Closure(_)) {
            // containers of functions still get a printer (list helpers refer to it)
            writeln!(
                self.protos,
                "static inline void repr_{k}(Str *sb, {c} x) {{ (void)x; sb_adds(sb, \"<function>\"); }}\nstatic inline void str_{k}(Str *sb, {c} x) {{ repr_{k}(sb, x); }}"
            )
            .unwrap();
            return;
        }
        if self.t.supports_eq(t) {
            let cmp: Vec<String> = fields
                .iter()
                .map(|(n, ft)| format!("eq_{}(a.{n}, b.{n})", self.key(*ft)))
                .collect();
            writeln!(self.protos, "static bool eq_{k}({c} a, {c} b);").unwrap();
            writeln!(
                self.helpers,
                "static bool eq_{k}({c} a, {c} b) {{ return {}; }}",
                if cmp.is_empty() {
                    "true".into()
                } else {
                    cmp.join(" && ")
                }
            )
            .unwrap();
        }
        if self.t.supports_hash(t) {
            let mut h =
                format!("static uint64_t hash_{k}({c} x) {{ uint64_t h = 0x3c6ef372fe94f82bULL;");
            for (n, ft) in &fields {
                write!(h, " h = rt_combine(h, hash_{}(x.{n}));", self.key(*ft)).unwrap();
            }
            h += " return h; }\n";
            writeln!(self.protos, "static uint64_t hash_{k}({c} x);").unwrap();
            self.helpers += &h;
        }
        if self.t.supports_ord(t) {
            let mut s = format!("static int cmp_{k}({c} a, {c} b) {{ int c;");
            for (n, ft) in &fields {
                write!(
                    s,
                    " if ((c = cmp_{}(a.{n}, b.{n}))) return c;",
                    self.key(*ft)
                )
                .unwrap();
            }
            s += " return 0; }\n";
            writeln!(self.protos, "static int cmp_{k}({c} a, {c} b);").unwrap();
            self.helpers += &s;
        }
        // repr: tuples as (a, b), records as Name(x=1, y=2)
        let mut r = format!("static void repr_{k}(Str *sb, {c} x) {{");
        match &kind {
            TyKind::Record(rid) => {
                let rec = self.t.records[*rid as usize].clone();
                write!(r, " sb_adds(sb, \"{}(\");", rec.name).unwrap();
                for (i, (fname, ft)) in rec.fields.iter().enumerate() {
                    let sep = if i > 0 { ", " } else { "" };
                    write!(
                        r,
                        " sb_adds(sb, \"{sep}{fname}=\"); repr_{}(sb, x.f{i});",
                        self.key(*ft)
                    )
                    .unwrap();
                }
                r += " sb_addc(sb, ')'); }\n";
            }
            _ => {
                r += " sb_addc(sb, '(');";
                for (i, (n, ft)) in fields.iter().enumerate() {
                    if i > 0 {
                        r += " sb_add(sb, \", \", 2);";
                    }
                    write!(r, " repr_{}(sb, x.{n});", self.key(*ft)).unwrap();
                }
                if fields.len() == 1 {
                    r += " sb_addc(sb, ',');";
                }
                r += " sb_addc(sb, ')'); }\n";
            }
        }
        writeln!(self.protos, "static void repr_{k}(Str *sb, {c} x);\nstatic inline void str_{k}(Str *sb, {c} x) {{ repr_{k}(sb, x); }}").unwrap();
        self.helpers += &r;
    }

    fn emit_enum(&mut self, t: Ty, eid: u32) {
        let (c, k) = (self.cty(t), self.key(t));
        let en = self.t.enums[eid as usize].clone();
        let mut body = format!("struct {c}_box {{ int64_t rc; union {{ char unused;");
        for (vi, v) in en.variants.iter().enumerate() {
            if v.fields.is_empty() {
                continue;
            }
            body += " struct {";
            for (fi, (_, ft)) in v.fields.iter().enumerate() {
                write!(body, " {} f{fi};", self.cty(*ft)).unwrap();
            }
            write!(body, " }} v{vi};").unwrap();
        }
        body += " } u; };\n";
        self.bodies += &body;
        let mut h = String::new();
        writeln!(
            h,
            "static inline {c} retain_{k}({c} x) {{ if (x.box) {{ RT_CHECK_LIVE(x.box->rc); x.box->rc++; }} return x; }}"
        )
        .unwrap();
        let mut rel = format!("static void release_{k}({c} x) {{\n    if (!x.box) return;\n    RT_CHECK_LIVE(x.box->rc);\n    if (--x.box->rc == 0) {{\n        switch (x.tag) {{");
        for (vi, v) in en.variants.iter().enumerate() {
            let parts: Vec<String> = v
                .fields
                .iter()
                .enumerate()
                .filter(|(_, (_, ft))| self.managed(*ft))
                .map(|(fi, (_, ft))| format!("release_{}(x.box->u.v{vi}.f{fi});", self.key(*ft)))
                .collect();
            if !parts.is_empty() {
                write!(rel, " case {vi}: {} break;", parts.join(" ")).unwrap();
            }
        }
        rel += " default: break; }\n        rt_free(x.box);\n    }\n}\n";
        h += &rel;
        writeln!(
            self.protos,
            "static inline {c} retain_{k}({c} x);\nstatic void release_{k}({c} x);"
        )
        .unwrap();
        // constructors
        for (vi, v) in en.variants.iter().enumerate() {
            if v.fields.is_empty() {
                continue;
            }
            let params: Vec<String> = v
                .fields
                .iter()
                .enumerate()
                .map(|(fi, (_, ft))| format!("{} a{fi}", self.cty(*ft)))
                .collect();
            writeln!(
                self.protos,
                "static {c} mk_{k}_{vi}({});",
                params.join(", ")
            )
            .unwrap();
            let mut m = format!("static {c} mk_{k}_{vi}({}) {{ {c} x; x.tag = {vi}; x.box = ({c}_box *)rt_alloc(sizeof({c}_box)); x.box->rc = 1;", params.join(", "));
            for fi in 0..v.fields.len() {
                write!(m, " x.box->u.v{vi}.f{fi} = a{fi};").unwrap();
            }
            m += " return x; }\n";
            h += &m;
        }
        if self.t.supports_eq(t) {
            let mut e = format!("static bool eq_{k}({c} a, {c} b) {{ if (a.tag != b.tag) return false; if (a.box == b.box) return true; switch (a.tag) {{");
            for (vi, v) in en.variants.iter().enumerate() {
                if v.fields.is_empty() {
                    continue;
                }
                let parts: Vec<String> = v
                    .fields
                    .iter()
                    .enumerate()
                    .map(|(fi, (_, ft))| {
                        format!(
                            "eq_{}(a.box->u.v{vi}.f{fi}, b.box->u.v{vi}.f{fi})",
                            self.key(*ft)
                        )
                    })
                    .collect();
                write!(e, " case {vi}: return {};", parts.join(" && ")).unwrap();
            }
            e += " default: return true; } }\n";
            writeln!(self.protos, "static bool eq_{k}({c} a, {c} b);").unwrap();
            h += &e;
        }
        if self.t.supports_hash(t) {
            let mut e = format!("static uint64_t hash_{k}({c} x) {{ uint64_t h = hash_int(x.tag); switch (x.tag) {{");
            for (vi, v) in en.variants.iter().enumerate() {
                if v.fields.is_empty() {
                    continue;
                }
                let parts: String = v
                    .fields
                    .iter()
                    .enumerate()
                    .map(|(fi, (_, ft))| {
                        format!(
                            " h = rt_combine(h, hash_{}(x.box->u.v{vi}.f{fi}));",
                            self.key(*ft)
                        )
                    })
                    .collect();
                write!(e, " case {vi}:{parts} break;").unwrap();
            }
            e += " default: break; } return h; }\n";
            writeln!(self.protos, "static uint64_t hash_{k}({c} x);").unwrap();
            h += &e;
        }
        let mut r = format!("static void repr_{k}(Str *sb, {c} x) {{ switch (x.tag) {{");
        for (vi, v) in en.variants.iter().enumerate() {
            write!(r, " case {vi}: sb_adds(sb, \"{}\");", v.name).unwrap();
            if !v.fields.is_empty() {
                r += " sb_addc(sb, '(');";
                for (fi, (fname, ft)) in v.fields.iter().enumerate() {
                    let sep = if fi > 0 { ", " } else { "" };
                    write!(
                        r,
                        " sb_adds(sb, \"{sep}{fname}=\"); repr_{}(sb, x.box->u.v{vi}.f{fi});",
                        self.key(*ft)
                    )
                    .unwrap();
                }
                r += " sb_addc(sb, ')');";
            }
            r += " break;";
        }
        r += " default: break; } }\n";
        writeln!(self.protos, "static void repr_{k}(Str *sb, {c} x);\nstatic inline void str_{k}(Str *sb, {c} x) {{ repr_{k}(sb, x); }}").unwrap();
        h += &r;
        self.helpers += &h;
    }

    fn emit_map(&mut self, t: Ty, kt: Ty, vt: Option<Ty>) {
        let (c, k) = (self.cty(t), self.key(t));
        writeln!(self.fwd, "typedef struct {c}_ *{c};").unwrap();
        let (ktc, kk) = (self.cty(kt), self.key(kt));
        let (vtc, vk) = match vt {
            Some(v) => (self.cty(v), self.key(v)),
            None => ("uint8_t".to_string(), "u8".to_string()),
        };
        let pairs = [
            ("$M", c.as_str()),
            ("$K", k.as_str()),
            ("$KT", ktc.as_str()),
            ("$KK", kk.as_str()),
            ("$VT", vtc.as_str()),
            ("$VK", vk.as_str()),
        ];
        self.bodies += &fill(templates::MAP_STRUCT, &pairs);
        self.protos += &fill(templates::MAP_PROTOS, &pairs);
        self.helpers += &fill(templates::MAP_BODY, &pairs);
        self.helpers += &fill(
            if vt.is_some() {
                templates::MAP_REPR
            } else {
                templates::SET_REPR
            },
            &pairs,
        );
        if self.t.supports_eq(t) {
            writeln!(self.protos, "static bool eq_{k}({c} a, {c} b);").unwrap();
            self.helpers += &fill(templates::MAP_EQ, &pairs);
        }
    }

    fn ensure_sortperm(&mut self, key: Ty) {
        if self.sortperm_done.insert(key) {
            let (c, k) = (self.cty(key), self.key(key));
            writeln!(self.protos, "static void sortperm_{k}(const {c} *keys, int64_t *perm, int64_t *tmp, int64_t n);").unwrap();
            self.helpers += &fill(
                templates::SORT_PERM,
                &[("$E", c.as_str()), ("$EK", k.as_str())],
            );
        }
    }

    /// A bounded selection matches the full sort only with a total order.
    fn has_total_sort_order(&self, key: Ty) -> bool {
        match self.kind(key) {
            TyKind::Int | TyKind::Bool | TyKind::Str => true,
            TyKind::List(el) => self.has_total_sort_order(el),
            TyKind::Tuple(items) => items.into_iter().all(|t| self.has_total_sort_order(t)),
            // In particular, cmp_float treats NaN as equal to every value.
            _ => false,
        }
    }

    fn ensure_topperm(&mut self, key: Ty) {
        let (c, k) = (self.cty(key), self.key(key));
        if self.lazy_done.insert(format!("topperm_{k}")) {
            self.helpers += &fill(
                templates::TOP_PERM,
                &[("$E", c.as_str()), ("$EK", k.as_str())],
            );
        }
    }

    /// Count words straight from a string instead of building a temporary list.
    fn ensure_word_freq(&mut self, map: Ty) {
        let k = self.key(map);
        if self.lazy_done.insert(format!("freq_words_{k}")) {
            let m = self.cty(map);
            self.helpers += &fill(
                templates::MAP_WORD_FREQ,
                &[("$M", m.as_str()), ("$K", k.as_str())],
            );
        }
    }

    fn ensure_split_ints(&mut self, list: Ty) {
        let k = self.key(list);
        if self.lazy_done.insert(format!("parse_split_ints_{k}")) {
            let l = self.cty(list);
            self.helpers += &fill(
                templates::LIST_SPLIT_INTS,
                &[("$L", l.as_str()), ("$K", k.as_str())],
            );
        }
    }

    fn ensure_lower_alnum_chars(&mut self, list: Ty) {
        let k = self.key(list);
        if self.lazy_done.insert(format!("lower_alnum_chars_{k}")) {
            let l = self.cty(list);
            self.helpers += &fill(
                templates::LIST_LOWER_ALNUM_CHARS,
                &[("$L", l.as_str()), ("$K", k.as_str())],
            );
        }
    }

    fn ensure_eq_rev(&mut self, list: Ty) {
        let k = self.key(list);
        if self.lazy_done.insert(format!("eq_rev_{k}")) {
            let (l, ek) = (self.cty(list), self.key(self.elem(list)));
            self.helpers += &fill(
                templates::LIST_EQ_REV,
                &[("$L", l.as_str()), ("$K", k.as_str()), ("$EK", ek.as_str())],
            );
        }
    }

    /// `transpose` for a list of lists (rows shorter than the first are truncated, as with zip).
    fn ensure_transpose(&mut self, outer: Ty) {
        let k = self.key(outer);
        if !self.lazy_done.insert(format!("transpose_{k}")) {
            return;
        }
        let inner = self.elem(outer);
        let (l, ic, ik) = (self.cty(outer), self.cty(inner), self.key(inner));
        let ek = self.key(self.elem(inner));
        writeln!(self.protos, "static {l} transpose_{k}({l} g);").unwrap();
        write!(
            self.helpers,
            "static {l} transpose_{k}({l} g) {{
    int64_t rows = len_{k}(g);
    if (!rows) return NULL;
    int64_t cols = len_{ik}(g->data[0]);
    for (int64_t r = 1; r < rows; r++) if (len_{ik}(g->data[r]) < cols) cols = len_{ik}(g->data[r]);
    if (!cols) return NULL;
    {l} out = alloc_{k}(cols);
    for (int64_t c = 0; c < cols; c++) {{
        {ic} row = alloc_{ik}(rows);
        for (int64_t r = 0; r < rows; r++) row->data[r] = retain_{ek}(g->data[r]->data[c]);
        row->len = rows;
        out->data[c] = row;
    }}
    out->len = cols;
    return out;
}}
"
        )
        .unwrap();
    }

    // ============================================================ program

    fn run(&mut self, main: FnId) -> String {
        // every type mentioned anywhere gets its declarations and helpers
        let mut tys = Vec::new();
        for f in self.fns {
            collect_fn_types(f, &mut tys);
        }
        for (_, t) in self.globals {
            tys.push(*t);
        }
        for t in tys {
            self.ensure(t);
        }
        let mut fn_protos = String::new();
        for (i, f) in self.fns.iter().enumerate() {
            if i as FnId == main {
                continue;
            }
            writeln!(fn_protos, "{};", self.signature(f)).unwrap();
        }
        let mut globals = String::new();
        for (i, (name, t)) in self.globals.iter().enumerate() {
            writeln!(globals, "static {} g{i}; /* {name} */", self.cty(*t)).unwrap();
        }
        for (i, f) in self.fns.iter().enumerate() {
            let code = self.function(f, i as FnId == main);
            self.code += &code;
        }
        let mut lits = format!(
            "static Str lit[{}];\nstatic void init_lits(void) {{\n",
            self.lits.len().max(1)
        );
        for (i, s) in self.lits.iter().enumerate() {
            writeln!(
                lits,
                "    lit[{i}] = str_immortal(\"{}\", {});",
                c_escape(s),
                s.len()
            )
            .unwrap();
        }
        lits += "}\n";
        let file = c_escape(&self.src.path.replace('\\', "/"));
        let mut out = String::with_capacity(RUNTIME.len() + self.code.len() * 2);
        out += "/* generated by thorn: do not edit */\n";
        out += RUNTIME;
        out += "\n/* ---- types ---- */\nstatic inline uint8_t retain_u8(uint8_t x) { return x; }\nstatic inline void release_u8(uint8_t x) { (void)x; }\nstatic inline bool eq_u8(uint8_t a, uint8_t b) { return a == b; }\nstatic inline void repr_u8(Str *sb, uint8_t x) { (void)sb; (void)x; }\n";
        out += &self.fwd;
        out += &self.structs;
        out += &self.bodies;
        out += "\n/* ---- helpers ---- */\n";
        out += &self.protos;
        out += &self.helpers;
        out += "\n/* ---- program ---- */\n";
        out += &lits;
        out += &self.specs;
        out += &globals;
        out += &fn_protos;
        out += "static void thorn_main(void);\n";
        out += &self.code;
        write!(
            out,
            "\nint main(int argc, char **argv) {{\n    rt_init(argc, argv, \"{file}\");\n    init_lits();\n    thorn_main();\n    rt_finish();\n    return 0;\n}}\n"
        )
        .unwrap();
        out
    }

    fn signature(&self, f: &TFn) -> String {
        let ret = self.cty(f.ret);
        let mut params = Vec::new();
        if let Some(env) = f.env {
            params.push(format!("{} *env", self.cty(env)));
        }
        for &p in &f.params {
            params.push(format!(
                "{} {}",
                self.cty(f.locals[p as usize].1),
                local_name(f, p)
            ));
        }
        if params.is_empty() {
            params.push("void".into());
        }
        format!("static {ret} {}({})", f.name, params.join(", "))
    }

    fn lit(&mut self, s: &str) -> String {
        if s.is_empty() {
            return "((Str)NULL)".into();
        }
        if s.len() == 1 {
            return format!("str_char({})", s.as_bytes()[0]);
        }
        let n = self.lits.len();
        let id = *self.lit_ids.entry(s.to_string()).or_insert(n);
        if id == n {
            self.lits.push(s.to_string());
        }
        format!("lit[{id}]")
    }

    fn spec(&mut self, spec: &str) -> String {
        let s = crate::format::parse(spec).expect("validated by the checker");
        let name = format!("spec{}", self.spec_count);
        self.spec_count += 1;
        let ch = |c: char| {
            if c == '\0' {
                "0".to_string()
            } else {
                format!("'{}'", c_char(c))
            }
        };
        writeln!(
            self.specs,
            "static const RtSpec {name} = {{{}, {}, {}, {}, {}, {}, {}, {}}};",
            ch(s.fill),
            ch(s.align),
            ch(s.sign),
            s.zero,
            s.width,
            s.comma,
            s.precision.map(|p| p as i64).unwrap_or(-1),
            ch(s.ty)
        )
        .unwrap();
        name
    }

    fn line(&self, span: crate::diag::Span) -> usize {
        self.src.line_col(span.lo).0
    }

    // ============================================================ functions

    fn function(&mut self, f: &'a TFn, is_main: bool) -> String {
        // the base frame holds temporaries of the function's final value expression
        let mut fx = Fx {
            f,
            out: String::new(),
            decls: vec![],
            ntmp: 0,
            frames: vec![vec![]],
            loops: vec![],
            owned_locals: vec![],
            indent: 1,
        };
        let assigned = assigned_locals(f);
        for (i, (_, ty)) in f.locals.iter().enumerate() {
            let i = i as LocalId;
            let is_param = f.params.contains(&i);
            if !is_param {
                fx.decls
                    .push(format!("{} {} = {{0}};", self.cty(*ty), local_name(f, i)));
            }
            if self.managed(*ty) && (!is_param || assigned.contains(&i)) {
                fx.owned_locals.push(i);
                if is_param {
                    // a parameter the body changes becomes an owned copy
                    let n = local_name(f, i);
                    fx.line(&format!("{n} = retain_{}({n});", self.key(*ty)));
                }
            }
        }
        let body_value = self.block_stmts(&mut fx, &f.body);
        let ret_void = self.is_void(f.ret);
        match body_value {
            Some(v) if !ret_void => {
                let r = self.take(&mut fx, v, f.ret);
                let rv = fx.tmp_plain(self.cty(f.ret));
                fx.line(&format!("{rv} = {r};"));
                self.release_all(&mut fx);
                fx.line(&format!("return {rv};"));
            }
            _ if is_main => {
                // The process is about to exit, so freeing is wasted work; debug builds free
                // everything anyway so the allocation count can prove nothing leaked.
                fx.line("#ifdef THORN_DEBUG_ALLOC");
                self.release_all(&mut fx);
                for (i, (_, t)) in self.globals.iter().enumerate() {
                    if self.managed(*t) {
                        fx.line(&format!("release_{}(g{i});", self.key(*t)));
                    }
                }
                fx.line("#endif");
            }
            _ => {
                if !block_diverges(&f.body) || ret_void {
                    self.release_all(&mut fx);
                }
                if !ret_void {
                    fx.line("__builtin_unreachable();");
                }
            }
        }
        let sig = if is_main {
            "static void thorn_main(void)".to_string()
        } else {
            self.signature(f)
        };
        let mut s = format!("{sig} {{\n");
        for d in &fx.decls {
            writeln!(s, "    {d}").unwrap();
        }
        s += &fx.out;
        s += "}\n\n";
        s
    }

    /// Emit a block's statements; returns its trailing value expression (not yet taken).
    fn block_stmts(&mut self, fx: &mut Fx<'a>, b: &'a TBlock) -> Option<Val> {
        for s in &b.stmts {
            self.stmt(fx, s);
        }
        b.value.as_ref().map(|v| {
            if self.is_void(v.ty) {
                fx.frames.push(vec![]);
                let val = self.expr(fx, v);
                if !val.c.is_empty() {
                    fx.line(&format!("{};", val.c));
                }
                self.pop_frame(fx);
                Val::b("")
            } else {
                self.expr(fx, v)
            }
        })
    }

    fn release_all(&mut self, fx: &mut Fx<'a>) {
        let frames: Vec<(String, Ty)> = fx.frames.iter().flatten().cloned().collect();
        for (n, t) in frames.iter().rev() {
            fx.line(&format!("release_{}({n});", self.key(*t)));
        }
        let owned = fx.owned_locals.clone();
        for l in owned {
            let ty = fx.f.locals[l as usize].1;
            fx.line(&format!(
                "release_{}({});",
                self.key(ty),
                local_name(fx.f, l)
            ));
        }
    }

    fn pop_frame(&mut self, fx: &mut Fx<'a>) {
        let frame = fx.frames.pop().unwrap();
        for (n, t) in frame.iter().rev() {
            fx.line(&format!(
                "release_{}({n}); memset(&{n}, 0, sizeof {n});",
                self.key(*t)
            ));
        }
    }

    // ============================================================ statements

    fn stmt(&mut self, fx: &mut Fx<'a>, s: &'a TStmt) {
        fx.frames.push(vec![]);
        match s {
            TStmt::Expr(e) => {
                let v = self.expr(fx, e);
                fx.discard(v);
            }
            TStmt::Assign(place, value) => self.assign(fx, place, value),
            TStmt::Compound(place, op, value) => self.compound(fx, place, *op, value),
            TStmt::If(arms, els) => self.if_stmt(fx, arms, els.as_ref(), None),
            TStmt::While(cond, body) => {
                fx.line("for (;;) {");
                fx.indent += 1;
                fx.frames.push(vec![]);
                let c = self.expr(fx, cond);
                let cv = fx.tmp_plain("bool".into());
                fx.line(&format!("{cv} = {};", c.c));
                self.pop_frame(fx);
                fx.line(&format!("if (!{cv}) break;"));
                fx.loops.push(fx.frames.len());
                for st in &body.stmts {
                    self.stmt(fx, st);
                }
                fx.loops.pop();
                fx.indent -= 1;
                fx.line("}");
            }
            TStmt::For(header, body) => self.for_stmt(fx, header, body),
            TStmt::Match(scrut, arms) => {
                self.match_into(fx, scrut, arms, None);
            }
            TStmt::Break | TStmt::Continue => {
                let depth = *fx.loops.last().expect("checked: inside a loop");
                let pending: Vec<(String, Ty)> =
                    fx.frames[depth..].iter().flatten().cloned().collect();
                for (n, t) in pending.iter().rev() {
                    fx.line(&format!(
                        "release_{}({n}); memset(&{n}, 0, sizeof {n});",
                        self.key(*t)
                    ));
                }
                fx.line(if matches!(s, TStmt::Break) {
                    "break;"
                } else {
                    "continue;"
                });
            }
            TStmt::Return(value) => {
                let rv = match value {
                    Some(e) if !self.is_void(e.ty) => {
                        let v = self.expr(fx, e);
                        let r = self.take(fx, v, e.ty);
                        let rv = fx.tmp_plain(self.cty(e.ty));
                        fx.line(&format!("{rv} = {r};"));
                        Some(rv)
                    }
                    Some(e) => {
                        let v = self.expr(fx, e);
                        if !v.c.is_empty() {
                            fx.line(&format!("{};", v.c));
                        }
                        None
                    }
                    None => None,
                };
                self.release_all(fx);
                match rv {
                    Some(r) => fx.line(&format!("return {r};")),
                    None => fx.line("return;"),
                }
            }
        }
        self.pop_frame(fx);
    }

    fn assign(&mut self, fx: &mut Fx<'a>, place: &'a TPlace, value: &'a TExpr) {
        let v = self.expr(fx, value);
        let nv = self.take(fx, v, value.ty);
        // map element assignment replaces (or inserts) directly
        if let TPlaceKind::Index(base, key) = &place.kind {
            if let TyKind::Map(..) = self.kind(base.ty) {
                let k = self.expr(fx, key);
                let k = self.stable(fx, k, key.ty);
                let p = self.place_ptr(fx, base);
                fx.line(&format!("set_{}({p}, {}, {nv});", self.key(base.ty), k.c));
                return;
            }
        }
        let p = self.place_ptr(fx, place);
        let ct = self.cty(place.ty);
        if self.managed(place.ty) {
            fx.line(&format!(
                "{{ {ct} *pp = {p}; {ct} old = *pp; *pp = {nv}; release_{}(old); }}",
                self.key(place.ty)
            ));
        } else {
            fx.line(&format!("*{p} = {nv};"));
        }
    }

    fn compound(&mut self, fx: &mut Fx<'a>, place: &'a TPlace, op: BinOp, value: &'a TExpr) {
        let v = self.expr(fx, value);
        let v = self.stable(fx, v, value.ty);
        let pp = self.place_ptr(fx, place);
        let pv = fx.tmp_plain(format!("{} *", self.cty(place.ty)));
        fx.line(&format!("{pv} = {pp};"));
        let p = pv;
        let line = self.line(value.span);
        let k = self.kind(place.ty);
        let code = match (k, op) {
            (TyKind::Str, BinOp::Add) => format!("str_append({p}, {});", v.c),
            (TyKind::List(_), BinOp::Add) => {
                format!("extend_{}({p}, {});", self.key(place.ty), v.c)
            }
            (TyKind::Int, _) => {
                let f = match op {
                    BinOp::Add => "rt_add",
                    BinOp::Sub => "rt_sub",
                    BinOp::Mul => "rt_mul",
                    BinOp::FloorDiv => "rt_floordiv",
                    BinOp::Mod => "rt_mod",
                    _ => unreachable!("checked compound op"),
                };
                format!("*{p} = {f}(*{p}, {}, {line});", v.c)
            }
            (TyKind::Float, _) => match op {
                BinOp::Add => format!("*{p} += {};", v.c),
                BinOp::Sub => format!("*{p} -= {};", v.c),
                BinOp::Mul => format!("*{p} *= {};", v.c),
                BinOp::Div => format!("*{p} = rt_fdiv(*{p}, {}, {line});", v.c),
                BinOp::FloorDiv => format!("*{p} = rt_ffloordiv(*{p}, {}, {line});", v.c),
                BinOp::Mod => format!("*{p} = rt_fmod(*{p}, {}, {line});", v.c),
                _ => unreachable!("checked compound op"),
            },
            _ => unreachable!("checked compound op"),
        };
        fx.line(&code);
    }

    /// C expression of type `T*` addressing the place, making containers on the path unique.
    fn place_ptr(&mut self, fx: &mut Fx<'a>, p: &'a TPlace) -> String {
        match &p.kind {
            TPlaceKind::Local(l) => format!("&{}", local_name(fx.f, *l)),
            TPlaceKind::Global(g) => format!("&g{g}"),
            TPlaceKind::Field(base, i) => {
                let b = self.place_ptr(fx, base);
                format!("(&({b})->f{i})")
            }
            TPlaceKind::Index(base, idx) => {
                let b = self.place_ptr(fx, base);
                // Check an enclosing subscript before running effects in the next one. The path
                // contains saved keys, not interior pointers that the next expression could move.
                if indexed_place(base) && !is_pure(idx) {
                    fx.line(&format!("(void)({b});"));
                }
                let i = self.owned_tmp(fx, idx);
                let k = self.key(base.ty);
                match self.kind(base.ty) {
                    TyKind::Map(..) => format!("slot_{k}({b}, {i})"),
                    _ => format!("at_{k}({b}, {i}, {})", self.line(idx.span)),
                }
            }
        }
    }

    fn if_stmt(
        &mut self,
        fx: &mut Fx<'a>,
        arms: &'a [(TExpr, TBlock)],
        els: Option<&'a TBlock>,
        result: Option<(&str, Ty)>,
    ) {
        let mut closes = 0;
        for (i, (cond, body)) in arms.iter().enumerate() {
            let _ = i;
            let c = self.expr(fx, cond);
            fx.line(&format!("if ({}) {{", c.c));
            fx.indent += 1;
            self.branch(fx, body, result);
            fx.indent -= 1;
            fx.line("} else {");
            fx.indent += 1;
            closes += 1;
        }
        if let Some(b) = els {
            self.branch(fx, b, result);
        }
        for _ in 0..closes {
            fx.indent -= 1;
            fx.line("}");
        }
    }

    /// Emit a branch body; when `result` is set, move the body's value into it.
    fn branch(&mut self, fx: &mut Fx<'a>, b: &'a TBlock, result: Option<(&str, Ty)>) {
        for s in &b.stmts {
            self.stmt(fx, s);
        }
        if let Some(v) = &b.value {
            fx.frames.push(vec![]);
            let val = self.expr(fx, v);
            match result {
                Some((r, ty)) if !self.is_void(v.ty) && v.ty != Ty::NEVER => {
                    let t = self.take(fx, val, ty);
                    fx.line(&format!("{r} = {t};"));
                }
                _ => {
                    if !val.c.is_empty() && !val.owned {
                        fx.line(&format!("{};", val.c));
                    }
                }
            }
            self.pop_frame(fx);
        }
    }

    fn for_stmt(&mut self, fx: &mut Fx<'a>, header: &'a TFor, body: &'a TBlock) {
        let lname = |fx: &Fx, l: LocalId| local_name(fx.f, l);
        match header {
            TFor::Range {
                var,
                start,
                end,
                step,
            } => {
                let s = self.expr(fx, start);
                let e = self.expr(fx, end);
                let (i, hi) = (
                    fx.tmp_plain("int64_t".into()),
                    fx.tmp_plain("int64_t".into()),
                );
                fx.line(&format!("{i} = {}; {hi} = {};", s.c, e.c));
                // With a strict bound, a unit step can at most reach the bound. The
                // induction variable is separate from the value assigned to the loop local.
                let checked_step = match step {
                    None
                    | Some(TExpr {
                        kind: TExprKind::Int(1),
                        ..
                    }) => {
                        fx.line(&format!("for (; {i} < {hi}; ++{i}) {{"));
                        None
                    }
                    Some(TExpr {
                        kind: TExprKind::Int(-1),
                        ..
                    }) => {
                        fx.line(&format!("for (; {i} > {hi}; --{i}) {{"));
                        None
                    }
                    Some(stp) => {
                        let st = fx.tmp_plain("int64_t".into());
                        let sv = self.expr(fx, stp);
                        fx.line(&format!("{st} = {};", sv.c));
                        fx.line(&format!(
                            "if ({st} == 0) rt_panic({}, \"range step cannot be zero\");",
                            self.line(stp.span)
                        ));
                        fx.line(&format!("for (; {st} > 0 ? {i} < {hi} : {i} > {hi}; ) {{"));
                        Some(st)
                    }
                };
                let v = lname(fx, *var);
                fx.indent += 1;
                fx.line(&format!("{v} = {i};"));
                if let Some(st) = checked_step {
                    fx.line(&format!(
                        "if (__builtin_add_overflow({i}, {st}, &{i})) {i} = {hi};"
                    ));
                }
                self.loop_body(fx, body);
            }
            TFor::List { vars, list } => {
                if let (ForVars::One(var), TExprKind::Builtin(Builtin::Lines, inputs)) =
                    (vars, &list.kind)
                {
                    if let [input] = inputs.as_slice() {
                        self.for_lines(fx, *var, input, body);
                        return;
                    }
                }
                let src = self.owned_tmp(fx, list);
                let k = self.key(list.ty);
                let TyKind::List(elem) = self.kind(list.ty) else {
                    unreachable!()
                };
                let i = fx.tmp_plain("int64_t".into());
                fx.line(&format!("for ({i} = 0; {i} < len_{k}({src}); {i}++) {{"));
                fx.indent += 1;
                self.bind_vars(fx, vars, &format!("{src}->data[{i}]"), elem);
                self.loop_body(fx, body);
            }
            TFor::Enumerate { index, vars, list } => {
                let src = self.owned_tmp(fx, list);
                let k = self.key(list.ty);
                let TyKind::List(elem) = self.kind(list.ty) else {
                    unreachable!()
                };
                let i = fx.tmp_plain("int64_t".into());
                fx.line(&format!("for ({i} = 0; {i} < len_{k}({src}); {i}++) {{"));
                fx.indent += 1;
                fx.line(&format!("{} = {i};", lname(fx, *index)));
                self.bind_vars(fx, vars, &format!("{src}->data[{i}]"), elem);
                self.loop_body(fx, body);
            }
            TFor::Str { var, s } => {
                let src = self.owned_tmp(fx, s);
                let (i, w) = (
                    fx.tmp_plain("int64_t".into()),
                    fx.tmp_plain("int64_t".into()),
                );
                fx.line(&format!(
                    "for ({i} = 0; {i} < str_bytes({src}); {i} += {w}) {{"
                ));
                fx.indent += 1;
                fx.line(&format!("{w} = utf8_width((unsigned char){src}->data[{i}]); if ({i} + {w} > {src}->len) {w} = {src}->len - {i};"));
                let v = lname(fx, *var);
                fx.line(&format!("release_str({v}); {v} = {w} == 1 ? str_char((unsigned char){src}->data[{i}]) : str_new({src}->data + {i}, {w});"));
                self.loop_body(fx, body);
            }
            TFor::Keys { var, map: m } | TFor::Set { var, set: m } => {
                let src = self.owned_tmp(fx, m);
                let i = fx.tmp_plain("int64_t".into());
                let kty = fx.f.locals[*var as usize].1;
                fx.line(&format!("for ({i} = 0; {src} && {i} < {src}->n; {i}++) {{"));
                fx.indent += 1;
                fx.line(&format!("if (!{src}->e[{i}].live) continue;"));
                self.assign_local(fx, *var, &format!("{src}->e[{i}].k"), kty);
                self.loop_body(fx, body);
            }
            TFor::Items { key, value, map } => {
                let src = self.owned_tmp(fx, map);
                let i = fx.tmp_plain("int64_t".into());
                let (kt, vt) = (fx.f.locals[*key as usize].1, fx.f.locals[*value as usize].1);
                fx.line(&format!("for ({i} = 0; {src} && {i} < {src}->n; {i}++) {{"));
                fx.indent += 1;
                fx.line(&format!("if (!{src}->e[{i}].live) continue;"));
                self.assign_local(fx, *key, &format!("{src}->e[{i}].k"), kt);
                self.assign_local(fx, *value, &format!("{src}->e[{i}].v"), vt);
                self.loop_body(fx, body);
            }
        }
    }

    fn for_lines(&mut self, fx: &mut Fx<'a>, var: LocalId, input: &'a TExpr, body: &'a TBlock) {
        // Pin the input value across the loop, even if the loop variable or body
        // replaces its original owner. The variable receives an owned copy of each line.
        let src = self.owned_tmp(fx, input);
        let p = fx.tmp_plain("const char *".into());
        let n = fx.tmp_plain("int64_t".into());
        let pos = fx.tmp_plain("int64_t".into());
        let len = fx.tmp_plain("int64_t".into());
        let line = fx.tmp_plain("const char *".into());
        fx.line(&format!("{p} = str_ptr({src}); {n} = str_bytes({src});"));
        fx.line(&format!(
            "for ({pos} = 0; ({line} = str_next_line_span({p}, {n}, &{pos}, &{len})); ) {{"
        ));
        fx.indent += 1;
        let v = local_name(fx.f, var);
        fx.line(&format!(
            "{{ Str nv = str_new({line}, {len}); release_str({v}); {v} = nv; }}"
        ));
        self.loop_body(fx, body);
    }

    fn loop_body(&mut self, fx: &mut Fx<'a>, body: &'a TBlock) {
        fx.loops.push(fx.frames.len());
        for st in &body.stmts {
            self.stmt(fx, st);
        }
        fx.loops.pop();
        fx.indent -= 1;
        fx.line("}");
    }

    fn bind_vars(&mut self, fx: &mut Fx<'a>, vars: &ForVars, elem: &str, ety: Ty) {
        match vars {
            ForVars::One(l) => self.assign_local(fx, *l, elem, ety),
            ForVars::Tuple(ls) => {
                let TyKind::Tuple(items) = self.kind(ety) else {
                    unreachable!()
                };
                for (i, (l, t)) in ls.iter().zip(items).enumerate() {
                    self.assign_local(fx, *l, &format!("{elem}.f{i}"), t);
                }
            }
        }
    }

    /// local = retain(borrowed value), releasing the old value.
    fn assign_local(&mut self, fx: &mut Fx<'a>, l: LocalId, borrowed: &str, ty: Ty) {
        let n = local_name(fx.f, l);
        if self.managed(ty) {
            let k = self.key(ty);
            fx.line(&format!(
                "{{ {} nv = retain_{k}({borrowed}); release_{k}({n}); {n} = nv; }}",
                self.cty(ty)
            ));
        } else {
            fx.line(&format!("{n} = {borrowed};"));
        }
    }

    // ============================================================ ownership helpers

    /// An owned (+1) C expression for `v`, moving it out of its temporary when possible.
    fn take(&mut self, fx: &mut Fx<'a>, v: Val, ty: Ty) -> String {
        if !self.managed(ty) {
            return v.c;
        }
        if v.owned {
            fx.disarm(&v.c);
            return v.c;
        }
        format!("retain_{}({})", self.key(ty), v.c)
    }

    /// Evaluate into an owned temporary registered in the current frame (for loop sources).
    fn owned_tmp(&mut self, fx: &mut Fx<'a>, e: &'a TExpr) -> String {
        let v = self.expr(fx, e);
        if v.owned || !self.managed(e.ty) {
            if !v.owned {
                let t = fx.tmp_plain(self.cty(e.ty));
                fx.line(&format!("{t} = {};", v.c));
                return t;
            }
            return v.c;
        }
        let t = fx.tmp(self.cty(e.ty), e.ty, true);
        fx.line(&format!("{t} = retain_{}({});", self.key(e.ty), v.c));
        t
    }

    /// Evaluate a value into a temporary so it can be referenced more than once.
    fn stable(&mut self, fx: &mut Fx<'a>, v: Val, ty: Ty) -> Val {
        if v.owned || is_simple(&v.c) {
            return v;
        }
        let t = fx.tmp_plain(self.cty(ty));
        fx.line(&format!("{t} = {};", v.c));
        Val::b(t)
    }

    /// Store a freshly created (+1) value into a registered temporary.
    fn new_owned(&mut self, fx: &mut Fx<'a>, ty: Ty, code: &str) -> Val {
        if !self.managed(ty) {
            let t = fx.tmp_plain(self.cty(ty));
            fx.line(&format!("{t} = {code};"));
            return Val::b(t);
        }
        let t = fx.tmp(self.cty(ty), ty, true);
        fx.line(&format!("{t} = {code};"));
        Val { c: t, owned: true }
    }

    // ============================================================ expressions

    fn expr(&mut self, fx: &mut Fx<'a>, e: &'a TExpr) -> Val {
        let line = self.line(e.span);
        match &e.kind {
            TExprKind::Int(n) => {
                if self.kind(e.ty) == TyKind::Float {
                    Val::b(c_float(*n as f64))
                } else if *n == i64::MIN {
                    Val::b("INT64_MIN")
                } else {
                    Val::b(format!("INT64_C({n})"))
                }
            }
            TExprKind::Float(f) => Val::b(c_float(*f)),
            TExprKind::Bool(b) => Val::b(if *b { "true" } else { "false" }),
            TExprKind::Str(s) => {
                let l = self.lit(s);
                Val::b(l)
            }
            TExprKind::Unit => Val::b(""),
            TExprKind::Local(l) => Val::b(local_name(fx.f, *l)),
            TExprKind::Global(g) => Val::b(format!("g{g}")),
            TExprKind::Capture(i) => Val::b(format!("env->c{i}")),
            TExprKind::Interp(parts) => {
                let sb = fx.tmp(self.cty(Ty::STR), Ty::STR, true);
                fx.line(&format!("{sb} = NULL;"));
                for p in parts {
                    match p {
                        TInterp::Lit(s) => {
                            fx.line(&format!("sb_add(&{sb}, \"{}\", {});", c_escape(s), s.len()))
                        }
                        TInterp::Val(v, spec) => {
                            let x = self.expr(fx, v);
                            match spec {
                                None => {
                                    fx.line(&format!("str_{}(&{sb}, {});", self.key(v.ty), x.c))
                                }
                                Some(spec) => {
                                    let sp = self.spec(spec);
                                    match self.kind(v.ty) {
                                        TyKind::Int => fx
                                            .line(&format!("fmt_int_spec(&{sb}, {}, &{sp});", x.c)),
                                        TyKind::Float => fx.line(&format!(
                                            "fmt_float_spec(&{sb}, {}, &{sp});",
                                            x.c
                                        )),
                                        TyKind::Str => fx.line(&format!(
                                            "fmt_text_spec(&{sb}, {}, &{sp});",
                                            x.c
                                        )),
                                        _ => {
                                            let t = fx.tmp(self.cty(Ty::STR), Ty::STR, true);
                                            fx.line(&format!(
                                                "{t} = NULL; str_{}(&{t}, {});",
                                                self.key(v.ty),
                                                x.c
                                            ));
                                            fx.line(&format!("fmt_text_spec(&{sb}, {t}, &{sp});"));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Val { c: sb, owned: true }
            }
            TExprKind::List(items) => {
                if items.is_empty() {
                    return Val::b(format!("(({})NULL)", self.cty(e.ty)));
                }
                let vals = self.operands(fx, items);
                let k = self.key(e.ty);
                let l = self.new_owned(fx, e.ty, &format!("alloc_{k}({})", items.len()));
                let mut s = String::new();
                for (v, it) in vals.into_iter().zip(items) {
                    let t = self.take(fx, v, it.ty);
                    write!(s, "{}->data[{}->len++] = {t}; ", l.c, l.c).unwrap();
                }
                fx.line(&s);
                l
            }
            TExprKind::Map(entries) => {
                let mty = e.ty;
                let m = self.new_owned(fx, mty, &format!("(({})NULL)", self.cty(mty)));
                for (k, v) in entries {
                    let kv = self.expr(fx, k);
                    let kv = self.stable(fx, kv, k.ty);
                    let vv = self.expr(fx, v);
                    let vt = self.take(fx, vv, v.ty);
                    fx.line(&format!("set_{}(&{}, {}, {vt});", self.key(mty), m.c, kv.c));
                }
                m
            }
            TExprKind::Tuple(items) | TExprKind::Record(items) => {
                let vals = self.operands(fx, items);
                let mut parts = Vec::new();
                for (v, it) in vals.into_iter().zip(items) {
                    parts.push(self.take(fx, v, it.ty));
                }
                let code = format!("(({}){{{}}})", self.cty(e.ty), parts.join(", "));
                self.new_owned(fx, e.ty, &code)
            }
            TExprKind::Variant(idx, fields) => {
                let k = self.key(e.ty);
                if fields.is_empty() {
                    return Val::b(format!("(({}){{{idx}, NULL}})", self.cty(e.ty)));
                }
                let vals = self.operands(fx, fields);
                let mut parts = Vec::new();
                for (v, it) in vals.into_iter().zip(fields) {
                    parts.push(self.take(fx, v, it.ty));
                }
                self.new_owned(fx, e.ty, &format!("mk_{k}_{idx}({})", parts.join(", ")))
            }
            TExprKind::Field(base, i) => {
                let b = self.expr(fx, base);
                Val::b(format!("({}).f{i}", b.c))
            }
            TExprKind::TupleGet(base, i) => {
                let b = self.expr(fx, base);
                Val::b(format!("({}).f{i}", b.c))
            }
            TExprKind::Unary(UnOp::Not, x) => {
                let v = self.expr(fx, x);
                Val::b(format!("(!{})", v.c))
            }
            TExprKind::Unary(UnOp::Neg, x) => {
                let v = self.expr(fx, x);
                if self.kind(e.ty) == TyKind::Float {
                    Val::b(format!("(-{})", v.c))
                } else {
                    Val::b(format!("rt_neg({}, {line})", v.c))
                }
            }
            TExprKind::Binary(op, a, b) => self.binary(fx, *op, a, b, e.ty, line),
            TExprKind::And(a, b) | TExprKind::Or(a, b) => {
                let is_and = matches!(e.kind, TExprKind::And(..));
                let r = fx.tmp_plain("bool".into());
                let av = self.expr(fx, a);
                fx.line(&format!("{r} = {};", av.c));
                fx.line(&format!("if ({}{r}) {{", if is_and { "" } else { "!" }));
                fx.indent += 1;
                fx.frames.push(vec![]);
                let bv = self.expr(fx, b);
                fx.line(&format!("{r} = {};", bv.c));
                self.pop_frame(fx);
                fx.indent -= 1;
                fx.line("}");
                Val::b(r)
            }
            TExprKind::Cond(c, a, b) => {
                let managed = self.managed(e.ty);
                // Managed conditionals emit their branch immediately; a deferred scalar
                // expression might instead consume the equality after another operation.
                let fused = if managed {
                    self.eq_rev_condition(fx, c)
                } else {
                    None
                };
                let cv = fused.unwrap_or_else(|| self.expr(fx, c));
                if !self.is_void(e.ty) && !managed && is_pure(a) && is_pure(b) {
                    let av = self.expr(fx, a);
                    let bv = self.expr(fx, b);
                    return Val::b(format!("({} ? {} : {})", cv.c, av.c, bv.c));
                }
                let r = (!self.is_void(e.ty)).then(|| fx.tmp(self.cty(e.ty), e.ty, managed));
                fx.line(&format!("if ({}) {{", cv.c));
                fx.indent += 1;
                for (x, last) in [(a, false), (b, true)] {
                    fx.frames.push(vec![]);
                    let v = self.expr(fx, x);
                    if let Some(r) = r.as_ref().filter(|_| !self.is_void(x.ty)) {
                        let t = self.take(fx, v, e.ty);
                        fx.line(&format!("{r} = {t};"));
                    } else {
                        fx.discard(v);
                    }
                    self.pop_frame(fx);
                    fx.indent -= 1;
                    fx.line(if last { "}" } else { "} else {" });
                    if !last {
                        fx.indent += 1;
                    }
                }
                Val {
                    c: r.unwrap_or_default(),
                    owned: managed,
                }
            }
            TExprKind::ToFloat(x) => {
                let v = self.expr(fx, x);
                Val::b(format!("((double){})", v.c))
            }
            TExprKind::Truthy(x) => {
                let v = self.expr(fx, x);
                Val::b(match self.kind(x.ty) {
                    TyKind::Int => format!("({} != 0)", v.c),
                    TyKind::Float => format!("({} != 0.0)", v.c),
                    TyKind::Str => format!("(str_bytes({}) != 0)", v.c),
                    _ => format!("(len_{}({}) != 0)", self.key(x.ty), v.c),
                })
            }
            TExprKind::Call(fid, args) => {
                let f = &self.fns[*fid as usize];
                let vals = self.operands(fx, args);
                let call = format!(
                    "{}({})",
                    f.name,
                    vals.iter()
                        .map(|v| v.c.clone())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                self.call_result(fx, e.ty, call)
            }
            TExprKind::MakeClosure(caps) => {
                if caps.is_empty() {
                    return Val::b(format!("(({}){{0}})", self.cty(e.ty)));
                }
                let vals = self.operands(fx, caps);
                let mut parts = Vec::new();
                for (v, it) in vals.into_iter().zip(caps) {
                    parts.push(self.take(fx, v, it.ty));
                }
                let code = format!("(({}){{{}}})", self.cty(e.ty), parts.join(", "));
                self.new_owned(fx, e.ty, &code)
            }
            TExprKind::CallClosure(fid, clo, args) => {
                let cv = self.expr(fx, clo);
                let cv = self.addressable(fx, cv, clo.ty);
                let vals = self.operands(fx, args);
                let call = self.call_code(
                    *fid,
                    &cv,
                    &vals.iter().map(|v| v.c.clone()).collect::<Vec<_>>(),
                );
                self.call_result(fx, e.ty, call)
            }
            TExprKind::Builtin(b, args) => self.builtin(fx, *b, args, e.ty, line, None),
            TExprKind::BuiltinMut(b, place, args) => {
                self.builtin_mut(fx, *b, place, args, e.ty, line)
            }
            TExprKind::Index(base, idx) => {
                let b = self.expr(fx, base);
                let i = self.expr(fx, idx);
                match self.kind(base.ty) {
                    TyKind::List(_) => Val::b(format!(
                        "get_{}({}, {}, {line})",
                        self.key(base.ty),
                        b.c,
                        i.c
                    )),
                    TyKind::Map(..) => Val::b(format!(
                        "get_{}({}, {}, {line})",
                        self.key(base.ty),
                        b.c,
                        i.c
                    )),
                    _ => self.new_owned(fx, Ty::STR, &format!("str_at({}, {}, {line})", b.c, i.c)),
                }
            }
            TExprKind::Slice(base, lo, hi) => {
                if let (TExprKind::Builtin(b @ Builtin::SortBy(f), args), None, Some(hi)) =
                    (&base.kind, lo, hi)
                {
                    if let TExprKind::Int(limit @ 1..=16) = &hi.kind {
                        if self.has_total_sort_order(self.fns[*f as usize].ret) {
                            return self.builtin(
                                fx,
                                *b,
                                args,
                                e.ty,
                                self.line(base.span),
                                Some(*limit),
                            );
                        }
                    }
                }
                let b = self.expr(fx, base);
                let bound = |g: &mut Self, fx: &mut Fx<'a>, x: &'a Option<Box<TExpr>>| match x {
                    Some(x) => (true, g.expr(fx, x).c),
                    None => (false, "0".to_string()),
                };
                let (hl, l) = bound(self, fx, lo);
                let (hh, h) = bound(self, fx, hi);
                let f = if self.kind(base.ty) == TyKind::Str {
                    "str_slice".to_string()
                } else {
                    format!("slice_{}", self.key(base.ty))
                };
                self.new_owned(fx, e.ty, &format!("{f}({}, {hl}, {l}, {hh}, {h})", b.c))
            }
            TExprKind::If(arms, els) => {
                if self.is_void(e.ty) {
                    self.if_stmt(fx, arms, Some(els), None);
                    return Val::b("");
                }
                let managed = self.managed(e.ty);
                let r = fx.tmp(self.cty(e.ty), e.ty, managed);
                self.if_stmt(fx, arms, Some(els), Some((&r, e.ty)));
                Val {
                    c: r,
                    owned: managed,
                }
            }
            TExprKind::Match(scrut, arms) => {
                if self.is_void(e.ty) {
                    self.match_into(fx, scrut, arms, None);
                    return Val::b("");
                }
                let managed = self.managed(e.ty);
                let r = fx.tmp(self.cty(e.ty), e.ty, managed);
                self.match_into(fx, scrut, arms, Some((&r, e.ty)));
                Val {
                    c: r,
                    owned: managed,
                }
            }
        }
    }

    /// Evaluate operands left to right. A borrowed operand is copied to an owned temporary when a
    /// later operand mutates a container, so it cannot be freed before use.
    fn operands(&mut self, fx: &mut Fx<'a>, items: &'a [TExpr]) -> Vec<Val> {
        items
            .iter()
            .enumerate()
            .map(|(i, it)| self.operand_before(fx, it, &items[i + 1..]))
            .collect()
    }

    fn operand_before(&mut self, fx: &mut Fx<'a>, it: &'a TExpr, rest: &[TExpr]) -> Val {
        if !self.is_void(it.ty) && rest.iter().any(contains_mutation) {
            // Hold the value, not a reference to a slot a later expression can change.
            return Val {
                c: self.owned_tmp(fx, it),
                owned: self.managed(it.ty),
            };
        }
        let v = self.expr(fx, it);
        if !self.is_void(it.ty) && rest.iter().any(|e| !is_pure(e)) {
            // A deferred C expression can trap even when it has no other side effects.
            // Evaluate it before the next operand's calls or checks.
            self.stable(fx, v, it.ty)
        } else {
            v
        }
    }

    fn call_result(&mut self, fx: &mut Fx<'a>, ty: Ty, call: String) -> Val {
        if self.is_void(ty) {
            fx.line(&format!("{call};"));
            return Val::b("");
        }
        if self.managed(ty) {
            return self.new_owned(fx, ty, &call);
        }
        let t = fx.tmp_plain(self.cty(ty));
        fx.line(&format!("{t} = {call};"));
        Val::b(t)
    }

    fn addressable(&mut self, fx: &mut Fx<'a>, v: Val, ty: Ty) -> Val {
        if v.owned || is_simple(&v.c) || v.c.starts_with("env->") {
            return v;
        }
        let t = fx.tmp_plain(self.cty(ty));
        fx.line(&format!("{t} = {};", v.c));
        Val::b(t)
    }

    /// Call lambda/function instance `fid` with closure value `clo` (an lvalue) and arguments.
    fn call_code(&self, fid: FnId, clo: &Val, args: &[String]) -> String {
        let f = &self.fns[fid as usize];
        let mut a = Vec::new();
        if f.env.is_some() {
            a.push(format!("&{}", clo.c));
        }
        a.extend(args.iter().cloned());
        format!("{}({})", f.name, a.join(", "))
    }

    /// Recognize an immediately consumed `xs == xs.rev` with reflexive element equality.
    fn eq_rev_condition(&mut self, fx: &Fx<'a>, cond: &TExpr) -> Option<Val> {
        let TExprKind::Binary(BinOp::Eq, a, b) = &cond.kind else {
            return None;
        };
        let (TExprKind::Local(lhs), TExprKind::Builtin(Builtin::Rev, args)) = (&a.kind, &b.kind)
        else {
            return None;
        };
        let [TExpr {
            kind: TExprKind::Local(rhs),
            ..
        }] = args.as_slice()
        else {
            return None;
        };
        let TyKind::List(elem) = self.kind(a.ty) else {
            return None;
        };
        if lhs != rhs || !matches!(self.kind(elem), TyKind::Str | TyKind::Int | TyKind::Bool) {
            return None;
        }
        self.ensure_eq_rev(a.ty);
        let local = local_name(fx.f, *lhs);
        Some(Val::b(format!("eq_rev_{}({local})", self.key(a.ty))))
    }

    fn binary(
        &mut self,
        fx: &mut Fx<'a>,
        op: BinOp,
        a: &'a TExpr,
        b: &'a TExpr,
        ty: Ty,
        line: usize,
    ) -> Val {
        use BinOp::*;
        let x = self.operand_before(fx, a, std::slice::from_ref(b)).c;
        let y = self.expr(fx, b);
        let y = y.c;
        let at = self.kind(a.ty);
        let ak = self.key(a.ty);
        match op {
            In | NotIn => {
                let test = match self.kind(b.ty) {
                    TyKind::Str => format!("str_contains({y}, {x})"),
                    TyKind::List(_) => format!("contains_{}({y}, {x})", self.key(b.ty)),
                    _ => format!("has_{}({y}, {x})", self.key(b.ty)),
                };
                Val::b(if op == In { test } else { format!("(!{test})") })
            }
            Eq | Ne => {
                let eq = match at {
                    TyKind::Int | TyKind::Float | TyKind::Bool => format!("({x} == {y})"),
                    _ => format!("eq_{ak}({x}, {y})"),
                };
                Val::b(if op == Eq { eq } else { format!("(!{eq})") })
            }
            Lt | Gt | Le | Ge => {
                let sym = op.symbol();
                Val::b(match at {
                    TyKind::Int | TyKind::Float | TyKind::Bool => format!("({x} {sym} {y})"),
                    _ => format!("(cmp_{ak}({x}, {y}) {sym} 0)"),
                })
            }
            BitAnd => Val::b(format!("({x} & {y})")),
            BitOr => Val::b(format!("({x} | {y})")),
            BitXor => Val::b(format!("({x} ^ {y})")),
            Shl => Val::b(format!("rt_shl({x}, {y}, {line})")),
            Shr => Val::b(format!("rt_shr({x}, {y}, {line})")),
            And | Or => unreachable!(),
            Add | Sub | Mul | Div | FloorDiv | Mod | Pow => match (at, self.kind(ty)) {
                // Both orders of sequence repetition evaluate in source order; only the runtime
                // helper's arguments are normalized.
                (TyKind::Int, TyKind::Str) => {
                    self.new_owned(fx, ty, &format!("str_repeat({y}, {x}, {line})"))
                }
                (TyKind::Int, TyKind::List(_)) => self.new_owned(
                    fx,
                    ty,
                    &format!("repeat_{}({y}, {x}, {line})", self.key(ty)),
                ),
                (TyKind::Int, _) => Val::b(match op {
                    Add => format!("rt_add({x}, {y}, {line})"),
                    Sub => format!("rt_sub({x}, {y}, {line})"),
                    Mul => format!("rt_mul({x}, {y}, {line})"),
                    FloorDiv => format!("rt_floordiv({x}, {y}, {line})"),
                    Mod => format!("rt_mod({x}, {y}, {line})"),
                    Pow => format!("rt_pow({x}, {y}, {line})"),
                    _ => unreachable!("int / is converted to float by the checker"),
                }),
                (TyKind::Float, _) => Val::b(match op {
                    Add => format!("({x} + {y})"),
                    Sub => format!("({x} - {y})"),
                    Mul => format!("({x} * {y})"),
                    Div => format!("rt_fdiv({x}, {y}, {line})"),
                    FloorDiv => format!("rt_ffloordiv({x}, {y}, {line})"),
                    Mod => format!("rt_fmod({x}, {y}, {line})"),
                    _ => format!("pow({x}, {y})"),
                }),
                (TyKind::Str, _) => match op {
                    Add => self.new_owned(fx, ty, &format!("str_concat({x}, {y})")),
                    _ => self.new_owned(fx, ty, &format!("str_repeat({x}, {y}, {line})")),
                },
                (TyKind::List(_), _) => match op {
                    Add => self.new_owned(fx, ty, &format!("concat_{ak}({x}, {y})")),
                    _ => self.new_owned(fx, ty, &format!("repeat_{ak}({x}, {y}, {line})")),
                },
                _ => unreachable!("checked arithmetic types"),
            },
        }
    }

    // ============================================================ match

    fn match_into(
        &mut self,
        fx: &mut Fx<'a>,
        scrut: &'a TExpr,
        arms: &'a [TArm],
        result: Option<(&str, Ty)>,
    ) {
        let v = self.expr(fx, scrut);
        let s = if v.owned || is_simple(&v.c) {
            v.c
        } else {
            let t = fx.tmp_plain(self.cty(scrut.ty));
            fx.line(&format!("{t} = {};", v.c));
            t
        };
        let mut closes = 0;
        for arm in arms {
            let test = self.pat_test(&arm.pat, &s, scrut.ty);
            fx.line(&format!("if ({test}) {{"));
            fx.indent += 1;
            self.pat_bind(fx, &arm.pat, &s, scrut.ty);
            self.branch(fx, &arm.body, result);
            fx.indent -= 1;
            fx.line("} else {");
            fx.indent += 1;
            closes += 1;
        }
        fx.line("__builtin_unreachable();");
        for _ in 0..closes {
            fx.indent -= 1;
            fx.line("}");
        }
    }

    fn pat_test(&mut self, p: &TPat, path: &str, ty: Ty) -> String {
        match p {
            TPat::Wild | TPat::Bind(_) => "1".into(),
            TPat::Int(n) => format!("({path} == INT64_C({n}))"),
            TPat::Bool(b) => format!("({path} == {b})"),
            TPat::Str(s) => {
                let l = self.lit(s);
                format!("str_eq({path}, {l})")
            }
            TPat::Tuple(items) => {
                let TyKind::Tuple(tys) = self.kind(ty) else {
                    unreachable!()
                };
                let parts: Vec<String> = items
                    .iter()
                    .zip(tys)
                    .enumerate()
                    .map(|(i, (p, t))| self.pat_test(p, &format!("{path}.f{i}"), t))
                    .collect();
                format!("({})", parts.join(" && "))
            }
            TPat::List(items) => {
                let e = self.elem(ty);
                let mut parts = vec![format!("len_{}({path}) == {}", self.key(ty), items.len())];
                for (i, sp) in items.iter().enumerate() {
                    let t = self.pat_test(sp, &format!("{path}->data[{i}]"), e);
                    if t != "1" {
                        parts.push(t);
                    }
                }
                format!("({})", parts.join(" && "))
            }
            TPat::Variant(idx, subs) => {
                let TyKind::Enum(eid) = self.kind(ty) else {
                    unreachable!()
                };
                let fields: Vec<Ty> = self.t.enums[eid as usize].variants[*idx as usize]
                    .fields
                    .iter()
                    .map(|f| f.1)
                    .collect();
                let mut parts = vec![format!("{path}.tag == {idx}")];
                for (i, (sp, ft)) in subs.iter().zip(fields).enumerate() {
                    let t = self.pat_test(sp, &format!("{path}.box->u.v{idx}.f{i}"), ft);
                    if t != "1" {
                        parts.push(t);
                    }
                }
                format!("({})", parts.join(" && "))
            }
            TPat::Or(alts) => {
                let parts: Vec<String> = alts.iter().map(|a| self.pat_test(a, path, ty)).collect();
                format!("({})", parts.join(" || "))
            }
        }
    }

    fn pat_bind(&mut self, fx: &mut Fx<'a>, p: &TPat, path: &str, ty: Ty) {
        match p {
            TPat::Bind(l) => self.assign_local(fx, *l, path, ty),
            TPat::List(items) => {
                let e = self.elem(ty);
                for (i, sp) in items.iter().enumerate() {
                    self.pat_bind(fx, sp, &format!("{path}->data[{i}]"), e);
                }
            }
            TPat::Tuple(items) => {
                let TyKind::Tuple(tys) = self.kind(ty) else {
                    unreachable!()
                };
                for (i, (p, t)) in items.iter().zip(tys).enumerate() {
                    self.pat_bind(fx, p, &format!("{path}.f{i}"), t);
                }
            }
            TPat::Variant(idx, subs) => {
                let TyKind::Enum(eid) = self.kind(ty) else {
                    unreachable!()
                };
                let fields: Vec<Ty> = self.t.enums[eid as usize].variants[*idx as usize]
                    .fields
                    .iter()
                    .map(|f| f.1)
                    .collect();
                for (i, (sp, ft)) in subs.iter().zip(fields).enumerate() {
                    self.pat_bind(fx, sp, &format!("{path}.box->u.v{idx}.f{i}"), ft);
                }
            }
            _ => {}
        }
    }

    // ============================================================ builtins

    fn elem(&self, list: Ty) -> Ty {
        match self.kind(list) {
            TyKind::List(e) | TyKind::Set(e) => e,
            _ => unreachable!("expected a list"),
        }
    }

    /// The number of items in a sequence, as a C expression.
    fn seq_len(&self, seq: &Seq) -> String {
        match seq {
            Seq::List(c, ty) => format!("len_{}({c})", self.key(*ty)),
            Seq::Range { lo, hi, step } => format!("rt_range_len({lo}, {hi}, {step})"),
        }
    }

    /// Emit `for (...) {` over a sequence; returns (index var, element expression).
    fn open_seq(&mut self, fx: &mut Fx<'a>, seq: &Seq) -> (String, String) {
        let i = fx.tmp_plain("int64_t".into());
        let el = match seq {
            Seq::List(c, ty) => {
                fx.line(&format!(
                    "for ({i} = 0; {i} < len_{}({c}); {i}++) {{",
                    self.key(*ty)
                ));
                format!("{c}->data[{i}]")
            }
            Seq::Range { lo, hi, step } => {
                let v = fx.tmp_plain("int64_t".into());
                let more = match step.parse::<i64>() {
                    Ok(s) if s > 0 => format!("{v} < {hi}"),
                    Ok(_) => format!("{v} > {hi}"),
                    Err(_) => format!("({step} > 0 ? {v} < {hi} : {v} > {hi})"),
                };
                fx.line(&format!(
                    "for ({i} = 0, {v} = {lo}; {more}; {i}++, rt_range_next(&{v}, {step}, {hi})) {{"
                ));
                v
            }
        };
        fx.indent += 1;
        fx.frames.push(vec![]);
        (i, el)
    }

    /// The sequence a list-consuming builtin iterates. `range(...)` is not built when the builtin
    /// only walks it once in order (`range(n).map{...}` allocates nothing but the result).
    fn seq_arg(&mut self, fx: &mut Fx<'a>, b: Builtin, arg: &'a TExpr, line: usize) -> Option<Seq> {
        use Builtin as B;
        let walks_once = matches!(
            b,
            B::Sum
                | B::SumBy(_)
                | B::MinBy(_)
                | B::MaxBy(_)
                | B::MapF(_)
                | B::Filter(_)
                | B::Fold(_)
                | B::Any(_)
                | B::All(_)
                | B::CountBy(_)
                | B::FindBy(_)
                | B::GroupBy(_)
                | B::Freq
                | B::Uniq
                | B::Enumerate
                | B::Join
                | B::SetFrom
        );
        let TExprKind::Builtin(B::Range, rargs) = &arg.kind else {
            return None;
        };
        if !walks_once {
            return None;
        }
        let vals: Vec<String> = rargs
            .iter()
            .map(|r| {
                let v = self.expr(fx, r);
                self.stable(fx, v, Ty::INT).c
            })
            .collect();
        let (lo, hi, step) = match vals.as_slice() {
            [hi] => ("0".to_string(), hi.clone(), "1".to_string()),
            [lo, hi] => (lo.clone(), hi.clone(), "1".to_string()),
            [lo, hi, step] => (lo.clone(), hi.clone(), step.clone()),
            _ => unreachable!("checked: range takes 1 to 3 arguments"),
        };
        if !matches!(step.parse::<i64>(), Ok(s) if s != 0) {
            fx.line(&format!(
                "if ({step} == 0) rt_panic({line}, \"range step cannot be zero\");"
            ));
        }
        Some(Seq::Range { lo, hi, step })
    }

    fn close_loop(&mut self, fx: &mut Fx<'a>) {
        self.pop_frame(fx);
        fx.indent -= 1;
        fx.line("}");
    }

    fn lambda_call(&mut self, fx: &mut Fx<'a>, fid: FnId, clo: &Val, args: &[String]) -> Val {
        let ret = self.fns[fid as usize].ret;
        let code = self.call_code(fid, clo, args);
        self.call_result(fx, ret, code)
    }

    fn cond_of(&self, v: &Val, ty: Ty) -> String {
        match self.kind(ty) {
            TyKind::Bool => v.c.clone(),
            TyKind::Int => format!("({} != 0)", v.c),
            TyKind::Float => format!("({} != 0.0)", v.c),
            TyKind::Str => format!("(str_bytes({}) != 0)", v.c),
            _ => format!("(len_{}({}) != 0)", self.key(ty), v.c),
        }
    }

    /// Match a capture-free literal lambda that applies only the given builtin to its string input.
    fn literal_str_builtin(&self, f: FnId, closure: &TExpr, builtin: Builtin) -> Option<usize> {
        let TExprKind::MakeClosure(captures) = &closure.kind else {
            return None;
        };
        if !captures.is_empty() {
            return None;
        }
        let fun = &self.fns[f as usize];
        let ([param], [], Some(body)) = (
            fun.params.as_slice(),
            fun.body.stmts.as_slice(),
            fun.body.value.as_deref(),
        ) else {
            return None;
        };
        let TExprKind::Builtin(b, args) = &body.kind else {
            return None;
        };
        let [arg] = args.as_slice() else {
            return None;
        };
        if *b == builtin
            && matches!(&arg.kind, TExprKind::Local(local) if local == param)
            && matches!(self.kind(arg.ty), TyKind::Str)
        {
            Some(self.line(body.span))
        } else {
            None
        }
    }

    fn split_int_map<'e>(&self, f: FnId, args: &'e [TExpr]) -> Option<(&'e TExpr, usize)> {
        let [split, closure] = args else {
            return None;
        };
        let TExprKind::Builtin(Builtin::Split, split_args) = &split.kind else {
            return None;
        };
        let [input] = split_args.as_slice() else {
            return None;
        };
        Some((input, self.literal_str_builtin(f, closure, Builtin::ToInt)?))
    }

    fn lower_alnum_filter<'e>(&self, f: FnId, args: &'e [TExpr]) -> Option<&'e TExpr> {
        let [chars, closure] = args else {
            return None;
        };
        let TExprKind::Builtin(Builtin::Chars, chars_args) = &chars.kind else {
            return None;
        };
        let [lower] = chars_args.as_slice() else {
            return None;
        };
        let TExprKind::Builtin(Builtin::Lower, lower_args) = &lower.kind else {
            return None;
        };
        let [input] = lower_args.as_slice() else {
            return None;
        };
        self.literal_str_builtin(f, closure, Builtin::IsAlnum)?;
        Some(input)
    }

    fn builtin(
        &mut self,
        fx: &mut Fx<'a>,
        b: Builtin,
        args: &'a [TExpr],
        ty: Ty,
        line: usize,
        sort_prefix: Option<i64>,
    ) -> Val {
        use Builtin as B;
        if let B::MapF(f) = b {
            if let Some((input, parse_line)) = self.split_int_map(f, args) {
                let source = self.expr(fx, input);
                self.ensure_split_ints(ty);
                return self.new_owned(
                    fx,
                    ty,
                    &format!(
                        "parse_split_ints_{}({}, {parse_line})",
                        self.key(ty),
                        source.c
                    ),
                );
            }
        }
        if let B::Filter(f) = b {
            if let Some(input) = self.lower_alnum_filter(f, args) {
                let source = self.expr(fx, input);
                self.ensure_lower_alnum_chars(ty);
                return self.new_owned(
                    fx,
                    ty,
                    &format!("lower_alnum_chars_{}({})", self.key(ty), source.c),
                );
            }
        }
        if let (B::Freq, [arg]) = (b, args) {
            if let TExprKind::Builtin(B::Words, words_args) = &arg.kind {
                let input = self.expr(fx, &words_args[0]);
                self.ensure_word_freq(ty);
                return self.new_owned(
                    fx,
                    ty,
                    &format!("freq_words_{}({})", self.key(ty), input.c),
                );
            }
        }
        let fused = match args.first() {
            Some(first) => self.seq_arg(fx, b, first, line),
            None => None,
        };
        let rest = if fused.is_some() { &args[1..] } else { args };
        let mut vals: Vec<Val> = self
            .operands(fx, rest)
            .into_iter()
            .zip(rest)
            .map(|(v, arg)| {
                if v.c.is_empty() {
                    v
                } else {
                    self.stable(fx, v, arg.ty)
                }
            })
            .collect();
        if fused.is_some() {
            vals.insert(0, Val::b("/* range, not built */"));
        }
        let a: Vec<String> = vals.iter().map(|v| v.c.clone()).collect();
        let seq = match fused {
            Some(r) => r,
            None => Seq::List(
                a.first().cloned().unwrap_or_default(),
                args.first().map_or(Ty::UNIT, |x| x.ty),
            ),
        };
        let at = |i: usize| args[i].ty;
        let k0 = if args.is_empty() {
            String::new()
        } else {
            self.key(at(0))
        };
        let rk = self.key(ty);
        macro_rules! owned {
            ($code:expr) => {{
                let code = $code;
                self.new_owned(fx, ty, &code)
            }};
        }
        match b {
            B::Print => {
                for (i, (v, arg)) in vals.iter().zip(args).enumerate() {
                    if i > 0 {
                        fx.line("rt_putc(' ');");
                    }
                    match self.kind(arg.ty) {
                        TyKind::Int => fx.line(&format!("print_int({});", v.c)),
                        TyKind::Float => fx.line(&format!("print_float({});", v.c)),
                        TyKind::Bool => fx.line(&format!("print_bool({});", v.c)),
                        TyKind::Str => fx.line(&format!("print_str({});", v.c)),
                        _ => {
                            let t = fx.tmp(self.cty(Ty::STR), Ty::STR, true);
                            fx.line(&format!(
                                "{t} = NULL; str_{}(&{t}, {}); print_str({t});",
                                self.key(arg.ty),
                                v.c
                            ));
                        }
                    }
                }
                fx.line("rt_putc('\\n');");
                Val::b("")
            }
            B::Len => Val::b(match self.kind(at(0)) {
                TyKind::Str => format!("str_len({})", a[0]),
                _ => format!("len_{k0}({})", a[0]),
            }),
            B::Stdin => Val::b("rt_stdin()"),
            B::Args => {
                let l = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                fx.line(&format!("for (int ai = 1; ai < rt_argc; ai++) push_{rk}(&{}, str_new(rt_argv[ai], (int64_t)strlen(rt_argv[ai])));", l.c));
                l
            }
            B::Pi => Val::b("3.141592653589793"),
            B::Sum => {
                let acc = fx.tmp_plain(self.cty(ty));
                let is_int = self.kind(ty) == TyKind::Int;
                fx.line(&format!("{acc} = 0;"));
                let (_, el) = self.open_seq(fx, &seq);
                fx.line(&if is_int {
                    format!("{acc} = rt_add({acc}, {el}, {line});")
                } else {
                    format!("{acc} += {el};")
                });
                self.close_loop(fx);
                Val::b(acc)
            }
            B::SumBy(f) => {
                let acc = fx.tmp_plain(self.cty(ty));
                let is_int = self.kind(ty) == TyKind::Int;
                fx.line(&format!("{acc} = 0;"));
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (_, el) = self.open_seq(fx, &seq);
                let r = self.lambda_call(fx, f, &clo, &[el]);
                fx.line(&if is_int {
                    format!("{acc} = rt_add({acc}, {}, {line});", r.c)
                } else {
                    format!("{acc} += {};", r.c)
                });
                self.close_loop(fx);
                Val::b(acc)
            }
            B::Min2 | B::Max2 => {
                let (x, y) = (
                    self.stable(fx, vals[0].clone(), at(0)),
                    self.stable(fx, vals[1].clone(), at(1)),
                );
                // the first argument wins ties, as in Python
                let op = if b == B::Min2 { "<" } else { ">" };
                let better = match self.kind(ty) {
                    TyKind::Int | TyKind::Float | TyKind::Bool => format!("({} {op} {})", y.c, x.c),
                    _ => format!("(cmp_{}({}, {}) {op} 0)", self.key(ty), y.c, x.c),
                };
                Val::b(format!("({better} ? {} : {})", y.c, x.c))
            }
            B::MinOf | B::MaxOf => Val::b(format!(
                "best_{k0}({}, {}, {line})",
                a[0],
                i32::from(b == B::MaxOf)
            )),
            B::MinBy(f) | B::MaxBy(f) => {
                let want_max = matches!(b, B::MaxBy(_));
                let kty = self.fns[f as usize].ret;
                let (kc, kk) = (self.cty(kty), self.key(kty));
                let best = fx.tmp_plain("int64_t".into());
                let bk = fx.tmp(kc.clone(), kty, true);
                fx.line(&format!("{best} = -1;"));
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (i, el) = self.open_seq(fx, &seq);
                let r = self.lambda_call(fx, f, &clo, &[el]);
                let rv = self.take(fx, r, kty);
                let cmp = match self.kind(kty) {
                    TyKind::Int | TyKind::Float | TyKind::Bool => {
                        format!("(nk {} {bk})", if want_max { ">" } else { "<" })
                    }
                    _ => format!(
                        "(cmp_{kk}(nk, {bk}) {} 0)",
                        if want_max { ">" } else { "<" }
                    ),
                };
                fx.line(&format!("{{ {kc} nk = {rv}; if ({best} < 0 || {cmp}) {{ release_{kk}({bk}); {bk} = nk; {best} = {i}; }} else release_{kk}(nk); }}"));
                self.close_loop(fx);
                fx.line(&format!(
                    "if ({best} < 0) rt_panic({line}, \"{} of an empty list\");",
                    if want_max { "max" } else { "min" }
                ));
                match &seq {
                    Seq::Range { lo, step, .. } => Val::b(format!("({lo} + {best} * {step})")),
                    Seq::List(c, _) => Val::b(format!("{c}->data[{best}]")),
                }
            }
            B::Sort => owned!(format!("sort_{k0}({})", a[0])),
            B::SortBy(f) => {
                let kty = self.fns[f as usize].ret;
                let (kc, kk) = (self.cty(kty), self.key(kty));
                let n = fx.tmp_plain("int64_t".into());
                fx.line(&format!("{n} = {};", self.seq_len(&seq)));
                let keys = fx.tmp_plain(format!("{kc} *"));
                let perm = fx.tmp_plain("int64_t *".into());
                let perm_cap = sort_prefix
                    .map(|limit| limit.to_string())
                    .unwrap_or_else(|| format!("{n} * 2 + 1"));
                fx.line(&format!("{keys} = ({kc} *)rt_alloc(sizeof({kc}) * (size_t)({n} + 1)); {perm} = (int64_t *)rt_alloc(sizeof(int64_t) * (size_t)({perm_cap}));"));
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (i, el) = self.open_seq(fx, &seq);
                let r = self.lambda_call(fx, f, &clo, &[el]);
                let rv = self.take(fx, r, kty);
                fx.line(&format!("{keys}[{i}] = {rv};"));
                if sort_prefix.is_none() {
                    fx.line(&format!("{perm}[{i}] = {i};"));
                }
                self.close_loop(fx);
                // Even the prefix path evaluates every key, once and in input order, before
                // selecting any rows. Keys keep their references through selection.
                let kept = if let Some(limit) = sort_prefix {
                    self.ensure_topperm(kty);
                    let kept = fx.tmp_plain("int64_t".into());
                    fx.line(&format!("{kept} = {n} < {limit} ? {n} : {limit};"));
                    fx.line(&format!("topperm_{kk}({keys}, {perm}, {n}, {kept});"));
                    kept
                } else {
                    self.ensure_sortperm(kty);
                    fx.line(&format!(
                        "sortperm_{kk}({keys}, {perm}, {perm} + {n}, {n});"
                    ));
                    n.clone()
                };
                let res = self.new_owned(fx, ty, &format!("{kept} ? alloc_{rk}({kept}) : NULL"));
                let copy_row = format!(
                    "{}->data[si] = retain_{}({}->data[{perm}[si]]);",
                    res.c,
                    self.key(self.elem(at(0))),
                    a[0]
                );
                if sort_prefix.is_some() {
                    fx.line(&format!(
                        "for (int64_t si = 0; si < {kept}; si++) {{ {copy_row} }}"
                    ));
                    fx.line(&format!(
                        "for (int64_t si = 0; si < {n}; si++) release_{kk}({keys}[si]);"
                    ));
                } else {
                    fx.line(&format!(
                        "for (int64_t si = 0; si < {n}; si++) {{ {copy_row} release_{kk}({keys}[si]); }}"
                    ));
                }
                fx.line(&format!(
                    "if ({kept}) {}->len = {kept}; rt_free({keys}); rt_free({perm});",
                    res.c
                ));
                res
            }
            B::Rev => match self.kind(at(0)) {
                TyKind::Str => owned!(format!("str_rev({})", a[0])),
                _ => owned!(format!("rev_{k0}({})", a[0])),
            },
            B::MapF(f) => {
                let n = fx.tmp_plain("int64_t".into());
                fx.line(&format!("{n} = {};", self.seq_len(&seq)));
                let res = self.new_owned(fx, ty, &format!("{n} ? alloc_{rk}({n}) : NULL"));
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (_, el) = self.open_seq(fx, &seq);
                let r = self.lambda_call(fx, f, &clo, &[el]);
                let rv = self.take(fx, r, self.elem(ty));
                fx.line(&format!("{}->data[{}->len++] = {rv};", res.c, res.c));
                self.close_loop(fx);
                res
            }
            B::Filter(f) => {
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (_, el) = self.open_seq(fx, &seq);
                let rt = self.fns[f as usize].ret;
                let r = self.lambda_call(fx, f, &clo, std::slice::from_ref(&el));
                let c = self.cond_of(&r, rt);
                fx.line(&format!(
                    "if ({c}) push_{rk}(&{}, retain_{}({el}));",
                    res.c,
                    self.key(self.elem(ty))
                ));
                self.close_loop(fx);
                res
            }
            B::Fold(f) => {
                let acc = fx.tmp(self.cty(ty), ty, self.managed(ty));
                let init = self.take(fx, vals[1].clone(), ty);
                fx.line(&format!("{acc} = {init};"));
                let clo = self.addressable(fx, vals[2].clone(), at(2));
                let (_, el) = self.open_seq(fx, &seq);
                let r = self.lambda_call(fx, f, &clo, &[acc.clone(), el]);
                let rv = self.take(fx, r, ty);
                if self.managed(ty) {
                    fx.line(&format!(
                        "{{ {} nv = {rv}; release_{}({acc}); {acc} = nv; }}",
                        self.cty(ty),
                        self.key(ty)
                    ));
                } else {
                    fx.line(&format!("{acc} = {rv};"));
                }
                self.close_loop(fx);
                Val {
                    c: acc,
                    owned: self.managed(ty),
                }
            }
            B::Any(f) | B::All(f) | B::CountBy(f) | B::FindBy(f) => {
                let r0 = fx.tmp_plain(self.cty(ty));
                let init = match b {
                    B::Any(_) => "false",
                    B::All(_) => "true",
                    B::CountBy(_) => "0",
                    _ => "-1",
                };
                fx.line(&format!("{r0} = {init};"));
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (i, el) = self.open_seq(fx, &seq);
                let rt = self.fns[f as usize].ret;
                let r = self.lambda_call(fx, f, &clo, &[el]);
                let c = self.cond_of(&r, rt);
                let cv = fx.tmp_plain("bool".into());
                fx.line(&format!("{cv} = {c};"));
                // release this iteration's temporaries before a possible `break`
                self.pop_frame(fx);
                fx.frames.push(vec![]);
                match b {
                    B::Any(_) => fx.line(&format!("if ({cv}) {{ {r0} = true; break; }}")),
                    B::All(_) => fx.line(&format!("if (!{cv}) {{ {r0} = false; break; }}")),
                    B::CountBy(_) => fx.line(&format!("if ({cv}) {r0}++;")),
                    _ => fx.line(&format!("if ({cv}) {{ {r0} = {i}; break; }}")),
                }
                self.close_loop(fx);
                Val::b(r0)
            }
            B::GroupBy(f) => {
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                let TyKind::Map(kty, lty) = self.kind(ty) else {
                    unreachable!()
                };
                let clo = self.addressable(fx, vals[1].clone(), at(1));
                let (_, el) = self.open_seq(fx, &seq);
                let r = self.lambda_call(fx, f, &clo, std::slice::from_ref(&el));
                let kv = self.stable(fx, r, kty);
                fx.line(&format!(
                    "push_{}(slot_{rk}(&{}, {}), retain_{}({el}));",
                    self.key(lty),
                    res.c,
                    kv.c,
                    self.key(self.elem(at(0)))
                ));
                self.close_loop(fx);
                res
            }
            B::Count => Val::b(format!("count_{k0}({}, {})", a[0], a[1])),
            B::Find => Val::b(format!("find_{k0}({}, {})", a[0], a[1])),
            B::StrCount => Val::b(format!("str_count({}, {})", a[0], a[1])),
            B::StrFind => Val::b(format!("str_find({}, {})", a[0], a[1])),
            B::Freq => {
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                if self.kind(at(0)) == TyKind::Str {
                    let cs = fx.tmp_plain("RtStrs".into());
                    fx.line(&format!("{cs} = str_chars({});", a[0]));
                    fx.line(&format!("for (int64_t ci = 0; ci < {cs}.n; ci++) {{ (*slot_{rk}(&{}, {cs}.p[ci]))++; release_str({cs}.p[ci]); }} rt_free({cs}.p);", res.c));
                } else {
                    let (_, el) = self.open_seq(fx, &seq);
                    fx.line(&format!("(*slot_{rk}(&{}, {el}))++;", res.c));
                    self.close_loop(fx);
                }
                res
            }
            B::Uniq => {
                let e = self.elem(at(0));
                let set_ty = self.t.set(e);
                self.ensure(set_ty);
                let sk = self.key(set_ty);
                let seen = fx.tmp(self.cty(set_ty), set_ty, true);
                fx.line(&format!("{seen} = NULL;"));
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                let (_, el) = self.open_seq(fx, &seq);
                fx.line(&format!(
                    "if (!has_{sk}({seen}, {el})) {{ *slot_{sk}(&{seen}, {el}) = 1; push_{rk}(&{}, retain_{}({el})); }}",
                    res.c,
                    self.key(e)
                ));
                self.close_loop(fx);
                res
            }
            B::Flat => {
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                let (_, el) = self.open_seq(fx, &seq);
                fx.line(&format!("extend_{rk}(&{}, {el});", res.c));
                self.close_loop(fx);
                res
            }
            B::Enumerate => {
                let n = fx.tmp_plain("int64_t".into());
                fx.line(&format!("{n} = {};", self.seq_len(&seq)));
                let res = self.new_owned(fx, ty, &format!("{n} ? alloc_{rk}({n}) : NULL"));
                let tup = self.elem(ty);
                let (i, el) = self.open_seq(fx, &seq);
                fx.line(&format!(
                    "{}->data[{}->len++] = (({}){{{i}, retain_{}({el})}});",
                    res.c,
                    res.c,
                    self.cty(tup),
                    self.key(self.elem(at(0)))
                ));
                self.close_loop(fx);
                res
            }
            B::Zip => {
                let n = fx.tmp_plain("int64_t".into());
                let k1 = self.key(at(1));
                fx.line(&format!(
                    "{n} = len_{k0}({}) < len_{k1}({}) ? len_{k0}({}) : len_{k1}({});",
                    a[0], a[1], a[0], a[1]
                ));
                let res = self.new_owned(fx, ty, &format!("{n} ? alloc_{rk}({n}) : NULL"));
                let tup = self.elem(ty);
                fx.line(&format!(
                    "for (int64_t zi = 0; zi < {n}; zi++) {}->data[{}->len++] = (({}){{retain_{}({}->data[zi]), retain_{}({}->data[zi])}});",
                    res.c,
                    res.c,
                    self.cty(tup),
                    self.key(self.elem(at(0))),
                    a[0],
                    self.key(self.elem(at(1))),
                    a[1]
                ));
                res
            }
            B::Join => {
                let elem = self.elem(at(0));
                if elem == Ty::STR {
                    let list = &a[0];
                    let sep = a.get(1).map_or("NULL", String::as_str);
                    return owned!(format!(
                        "str_join({list} ? {list}->data : NULL, len_{k0}({list}), {sep}, {line})"
                    ));
                }
                let sb = self.new_owned(fx, Ty::STR, "NULL");
                let ek = self.key(elem);
                let (i, el) = self.open_seq(fx, &seq);
                if args.len() == 2 {
                    fx.line(&format!("if ({i}) sb_addstr(&{}, {});", sb.c, a[1]));
                }
                fx.line(&format!("str_{ek}(&{}, {el});", sb.c));
                self.close_loop(fx);
                sb
            }
            B::Range => {
                let (lo, hi, st) = match a.len() {
                    1 => ("0".to_string(), a[0].clone(), "1".to_string()),
                    2 => (a[0].clone(), a[1].clone(), "1".to_string()),
                    _ => (a[0].clone(), a[1].clone(), a[2].clone()),
                };
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                fx.line(&format!(
                    "{{ int64_t rs = {st}; if (rs == 0) rt_panic({line}, \"range step cannot be zero\"); for (int64_t ri = {lo}; rs > 0 ? ri < {hi} : ri > {hi}; rt_range_next(&ri, rs, {hi})) push_{rk}(&{}, ri); }}",
                    res.c
                ));
                res
            }
            B::SetNew => Val::b(format!("(({})NULL)", self.cty(ty))),
            B::SetFrom => {
                let res = self.new_owned(fx, ty, &format!("(({})NULL)", self.cty(ty)));
                let (_, el) = self.open_seq(fx, &seq);
                fx.line(&format!("*slot_{rk}(&{}, {el}) = 1;", res.c));
                self.close_loop(fx);
                res
            }
            B::Abs => Val::b(match self.kind(ty) {
                TyKind::Int => format!("rt_abs({}, {line})", a[0]),
                _ => format!("fabs({})", a[0]),
            }),
            B::Sqrt => Val::b(format!("sqrt({})", a[0])),
            B::Sin => Val::b(format!("sin({})", a[0])),
            B::Cos => Val::b(format!("cos({})", a[0])),
            B::Tan => Val::b(format!("tan({})", a[0])),
            B::Exp => Val::b(format!("exp({})", a[0])),
            B::Log => Val::b(format!("log({})", a[0])),
            B::Atan2 => Val::b(format!("atan2({}, {})", a[0], a[1])),
            B::Floor => Val::b(format!("rt_f2i(floor({}), {line})", a[0])),
            B::Ceil => Val::b(format!("rt_f2i(ceil({}), {line})", a[0])),
            B::Round => Val::b(format!("rt_f2i(nearbyint({}), {line})", a[0])),
            B::ToInt => Val::b(match self.kind(at(0)) {
                TyKind::Str => format!("rt_parse_int({}, {line})", a[0]),
                TyKind::Float => format!("rt_f2i(trunc({}), {line})", a[0]),
                _ => format!("((int64_t){})", a[0]),
            }),
            B::ParseIntBase => Val::b(format!("rt_parse_int_base({}, {}, {line})", a[0], a[1])),
            B::ToFloatB => Val::b(match self.kind(at(0)) {
                TyKind::Str => format!("rt_parse_float({}, {line})", a[0]),
                _ => format!("((double){})", a[0]),
            }),
            B::ToStr => match self.kind(at(0)) {
                TyKind::Str => owned!(format!("retain_str({})", a[0])),
                TyKind::Int => owned!(format!("to_str_int({})", a[0])),
                TyKind::Float => owned!(format!("to_str_float({})", a[0])),
                TyKind::Bool => owned!(format!("to_str_bool({})", a[0])),
                _ => {
                    let s = self.new_owned(fx, Ty::STR, "NULL");
                    fx.line(&format!("str_{k0}(&{}, {});", s.c, a[0]));
                    s
                }
            },
            B::Ord => Val::b(format!("rt_ord({}, {line})", a[0])),
            B::Chr => owned!(format!("rt_chr({}, {line})", a[0])),
            B::ReadFile => owned!(format!("rt_read_file({}, {line})", a[0])),
            B::WriteFile => {
                fx.line(&format!("rt_write_file({}, {}, {line});", a[0], a[1]));
                Val::b("")
            }
            B::Exit => {
                fx.line(&format!("rt_exit({});", a[0]));
                Val::b("")
            }
            B::Panic => {
                fx.line(&format!("rt_user_panic({}, {line});", a[0]));
                Val::b("")
            }
            B::Split => owned!(format!("from_strs_{rk}(str_split_ws({}))", a[0])),
            B::SplitSep => owned!(format!(
                "from_strs_{rk}(str_split_sep({}, {}, {line}))",
                a[0], a[1]
            )),
            B::Lines => owned!(format!("from_strs_{rk}(str_lines({}))", a[0])),
            B::Words => owned!(format!("from_strs_{rk}(str_words({}))", a[0])),
            B::Chars => owned!(format!("from_strs_{rk}(str_chars({}))", a[0])),
            B::Trim => owned!(format!("str_trim({})", a[0])),
            B::Upper => owned!(format!("str_case({}, true)", a[0])),
            B::Lower => owned!(format!("str_case({}, false)", a[0])),
            B::Replace => owned!(format!("str_replace({}, {}, {})", a[0], a[1], a[2])),
            B::Starts => Val::b(format!("str_starts({}, {})", a[0], a[1])),
            B::Ends => Val::b(format!("str_ends({}, {})", a[0], a[1])),
            B::IsDigit => Val::b(format!("str_all({}, rt_is_digit)", a[0])),
            B::IsAlpha => Val::b(format!("str_all({}, rt_is_alpha)", a[0])),
            B::IsAlnum => Val::b(format!("str_all({}, rt_is_alnum)", a[0])),
            B::IsSpace => Val::b(format!("str_all({}, rt_is_space)", a[0])),
            B::IsUpper => Val::b(format!("str_cased({}, true)", a[0])),
            B::IsLower => Val::b(format!("str_cased({}, false)", a[0])),
            B::MapGet => Val::b(format!("getor_{k0}({}, {}, {})", a[0], a[1], a[2])),
            B::Keys | B::Values | B::Items => {
                let res = self.new_owned(
                    fx,
                    ty,
                    &format!("len_{k0}({}) ? alloc_{rk}(len_{k0}({})) : NULL", a[0], a[0]),
                );
                let TyKind::Map(kt, vt) = self.kind(at(0)) else {
                    unreachable!()
                };
                let item = match b {
                    B::Keys => format!("retain_{}(e->k)", self.key(kt)),
                    B::Values => format!("retain_{}(e->v)", self.key(vt)),
                    _ => format!(
                        "(({}){{retain_{}(e->k), retain_{}(e->v)}})",
                        self.cty(self.elem(ty)),
                        self.key(kt),
                        self.key(vt)
                    ),
                };
                fx.line(&format!(
                    "for (int64_t mi = 0; {} && mi < {}->n; mi++) {{ {}_e *e = &{}->e[mi]; if (e->live) {}->data[{}->len++] = {item}; }}",
                    a[0],
                    a[0],
                    self.cty(at(0)),
                    a[0],
                    res.c,
                    res.c
                ));
                res
            }
            B::Transpose => {
                self.ensure_transpose(at(0));
                owned!(format!("transpose_{k0}({})", a[0]))
            }
            B::Push
            | B::Pop
            | B::PopAt
            | B::Insert
            | B::MapPop
            | B::SetAdd
            | B::SetRemove
            | B::HeapPush
            | B::HeapPop => {
                unreachable!("mutating builtins are BuiltinMut")
            }
        }
    }

    fn builtin_mut(
        &mut self,
        fx: &mut Fx<'a>,
        b: Builtin,
        place: &'a TPlace,
        args: &'a [TExpr],
        ty: Ty,
        line: usize,
    ) -> Val {
        use Builtin as B;
        let p = self.place_ptr(fx, place);
        if indexed_place(place) && args.iter().any(|arg| !is_pure(arg)) {
            // Resolve the receiver before its arguments (including its bounds checks), but do
            // not keep a pointer to a container slot across a call that could move that slot.
            // Rewalking the path after the arguments uses the same already-evaluated keys.
            fx.line(&format!("(void)({p});"));
        }
        let vals = self.operands(fx, args);
        let mut a = Vec::new();
        for (v, arg) in vals.into_iter().zip(args) {
            let v = match b {
                B::Push | B::Insert | B::HeapPush if a.len() + 1 == args.len() => {
                    let t = self.take(fx, v, arg.ty);
                    Val::b(t)
                }
                _ => self.stable(fx, v, arg.ty),
            };
            a.push(v.c);
        }
        let k = self.key(place.ty);
        match b {
            B::Push => {
                fx.line(&format!("push_{k}({p}, {});", a[0]));
                Val::b("")
            }
            B::Insert => {
                fx.line(&format!("insert_{k}({p}, {}, {});", a[0], a[1]));
                Val::b("")
            }
            B::Pop => self.call_result(fx, ty, format!("pop_{k}({p}, {line})")),
            B::PopAt => self.call_result(fx, ty, format!("popat_{k}({p}, {}, {line})", a[0])),
            B::MapPop => self.call_result(fx, ty, format!("pop_{k}({p}, {}, {line})", a[0])),
            B::HeapPush => {
                fx.line(&format!("heappush_{k}({p}, {});", a[0]));
                Val::b("")
            }
            B::HeapPop => self.call_result(fx, ty, format!("heappop_{k}({p}, {line})")),
            B::SetAdd => {
                fx.line(&format!("*slot_{k}({p}, {}) = 1;", a[0]));
                Val::b("")
            }
            B::SetRemove => {
                fx.line(&format!("remove_{k}({p}, {});", a[0]));
                Val::b("")
            }
            _ => unreachable!(),
        }
    }
}

impl Fx<'_> {
    /// Even an unused scalar can be a deferred, checked expression (e.g. division or indexing).
    /// Expressions already emitted as statements return an empty string or a temporary.
    fn discard(&mut self, v: Val) {
        if !v.c.is_empty() {
            self.line(&format!("(void)({});", v.c));
        }
    }

    fn line(&mut self, s: &str) {
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
        self.out.push_str(s);
        self.out.push('\n');
    }

    /// A fresh temporary, released at the end of the current frame when `owned`.
    fn tmp(&mut self, cty: String, ty: Ty, owned: bool) -> String {
        let n = format!("t{}", self.ntmp);
        self.ntmp += 1;
        self.decls
            .push(format!("{cty} {n}; memset(&{n}, 0, sizeof {n});"));
        if owned {
            self.frames
                .last_mut()
                .expect("inside a statement")
                .push((n.clone(), ty));
        }
        n
    }

    fn tmp_plain(&mut self, cty: String) -> String {
        self.tmp(cty, Ty::UNIT, false)
    }

    /// Stop tracking an owned temporary whose reference was moved elsewhere.
    fn disarm(&mut self, name: &str) {
        for frame in self.frames.iter_mut().rev() {
            if let Some(i) = frame.iter().position(|(n, _)| n == name) {
                frame.remove(i);
                return;
            }
        }
    }
}

// ================================================================ helpers

fn local_name(f: &TFn, l: LocalId) -> String {
    let n: String = f.locals[l as usize]
        .0
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!("v{l}_{n}")
}

fn is_simple(c: &str) -> bool {
    !c.is_empty()
        && c.chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '[' || ch == ']')
}

fn c_float(f: f64) -> String {
    if f.is_nan() {
        return "NAN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 {
            "INFINITY".into()
        } else {
            "(-INFINITY)".into()
        };
    }
    let s = format!("{f:?}");
    if f < 0.0 {
        format!("({s})")
    } else {
        s
    }
}

fn c_char(c: char) -> String {
    match c {
        '\'' => "\\'".into(),
        '\\' => "\\\\".into(),
        c if c.is_ascii_graphic() || c == ' ' => c.to_string(),
        c => format!("\\{:03o}", (c as u32) & 0xff),
    }
}

/// Escape bytes for a C string literal (octal escapes never swallow following digits).
fn c_escape(s: &str) -> String {
    let mut out = String::new();
    for &b in s.as_bytes() {
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'?' => out.push_str("\\?"),
            b'\n' => out.push_str("\\n"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            _ => write!(out, "\\{:03o}", b).unwrap(),
        }
    }
    out
}

fn indexed_place(p: &TPlace) -> bool {
    match &p.kind {
        TPlaceKind::Index(..) => true,
        TPlaceKind::Field(base, _) => indexed_place(base),
        TPlaceKind::Local(_) | TPlaceKind::Global(_) => false,
    }
}

fn is_pure(e: &TExpr) -> bool {
    match &e.kind {
        TExprKind::Int(_)
        | TExprKind::Float(_)
        | TExprKind::Bool(_)
        | TExprKind::Local(_)
        | TExprKind::Global(_)
        | TExprKind::Capture(_) => true,
        TExprKind::ToFloat(x) | TExprKind::Field(x, _) | TExprKind::TupleGet(x, _) => is_pure(x),
        _ => false,
    }
}

fn contains_mutation(e: &TExpr) -> bool {
    let mut found = false;
    walk_expr(e, &mut |x| {
        if matches!(
            x.kind,
            TExprKind::BuiltinMut(..) | TExprKind::If(..) | TExprKind::Match(..)
        ) {
            found = true;
        }
    });
    found
}

fn walk_expr(e: &TExpr, f: &mut dyn FnMut(&TExpr)) {
    f(e);
    match &e.kind {
        TExprKind::Interp(parts) => parts.iter().for_each(|p| {
            if let TInterp::Val(v, _) = p {
                walk_expr(v, f)
            }
        }),
        TExprKind::List(items)
        | TExprKind::Tuple(items)
        | TExprKind::Record(items)
        | TExprKind::Variant(_, items)
        | TExprKind::Call(_, items)
        | TExprKind::MakeClosure(items)
        | TExprKind::Builtin(_, items)
        | TExprKind::BuiltinMut(_, _, items) => items.iter().for_each(|i| walk_expr(i, f)),
        TExprKind::Map(entries) => entries.iter().for_each(|(k, v)| {
            walk_expr(k, f);
            walk_expr(v, f)
        }),
        TExprKind::Field(x, _)
        | TExprKind::TupleGet(x, _)
        | TExprKind::Unary(_, x)
        | TExprKind::ToFloat(x)
        | TExprKind::Truthy(x) => walk_expr(x, f),
        TExprKind::Binary(_, a, b)
        | TExprKind::And(a, b)
        | TExprKind::Or(a, b)
        | TExprKind::Index(a, b) => {
            walk_expr(a, f);
            walk_expr(b, f)
        }
        TExprKind::Cond(c, a, b) => {
            walk_expr(c, f);
            walk_expr(a, f);
            walk_expr(b, f)
        }
        TExprKind::CallClosure(_, c, args) => {
            walk_expr(c, f);
            args.iter().for_each(|i| walk_expr(i, f))
        }
        TExprKind::Slice(b, lo, hi) => {
            walk_expr(b, f);
            lo.iter().for_each(|x| walk_expr(x, f));
            hi.iter().for_each(|x| walk_expr(x, f))
        }
        // If/Match hold statement blocks; callers that need them walk the blocks themselves.
        _ => {}
    }
}

/// Locals that are assigned or mutated anywhere in the function.
fn assigned_locals(f: &TFn) -> HashSet<LocalId> {
    let mut out = HashSet::new();
    fn root(p: &TPlace) -> Option<LocalId> {
        match &p.kind {
            TPlaceKind::Local(l) => Some(*l),
            TPlaceKind::Global(_) => None,
            TPlaceKind::Field(b, _) | TPlaceKind::Index(b, _) => root(b),
        }
    }
    fn expr(e: &TExpr, out: &mut HashSet<LocalId>) {
        walk_expr(e, &mut |x| {
            if let TExprKind::BuiltinMut(_, p, _) = &x.kind {
                if let Some(l) = root(p) {
                    out.insert(l);
                }
            }
        });
        match &e.kind {
            TExprKind::If(arms, els) => {
                for (c, b) in arms {
                    expr(c, out);
                    block(b, out);
                }
                block(els, out);
            }
            TExprKind::Match(s, arms) => {
                expr(s, out);
                for a in arms {
                    pat(&a.pat, out);
                    block(&a.body, out);
                }
            }
            _ => {}
        }
    }
    fn pat(p: &TPat, out: &mut HashSet<LocalId>) {
        match p {
            TPat::Bind(l) => {
                out.insert(*l);
            }
            TPat::Tuple(items) | TPat::List(items) | TPat::Variant(_, items) | TPat::Or(items) => {
                items.iter().for_each(|i| pat(i, out))
            }
            _ => {}
        }
    }
    fn block(b: &TBlock, out: &mut HashSet<LocalId>) {
        for s in &b.stmts {
            match s {
                TStmt::Expr(e) => expr(e, out),
                TStmt::Assign(p, e) | TStmt::Compound(p, _, e) => {
                    if let Some(l) = root(p) {
                        out.insert(l);
                    }
                    expr(e, out);
                }
                TStmt::If(arms, els) => {
                    for (c, b) in arms {
                        expr(c, out);
                        block(b, out);
                    }
                    if let Some(b) = els {
                        block(b, out);
                    }
                }
                TStmt::While(c, b) => {
                    expr(c, out);
                    block(b, out);
                }
                TStmt::For(h, b) => {
                    match h {
                        TFor::Range { var, .. }
                        | TFor::Str { var, .. }
                        | TFor::Keys { var, .. }
                        | TFor::Set { var, .. } => {
                            out.insert(*var);
                        }
                        TFor::List { vars, .. } => vars_of(vars, out),
                        TFor::Enumerate { index, vars, .. } => {
                            out.insert(*index);
                            vars_of(vars, out);
                        }
                        TFor::Items { key, value, .. } => {
                            out.insert(*key);
                            out.insert(*value);
                        }
                    }
                    block(b, out);
                }
                TStmt::Match(e, arms) => {
                    expr(e, out);
                    for a in arms {
                        pat(&a.pat, out);
                        block(&a.body, out);
                    }
                }
                TStmt::Return(Some(e)) => expr(e, out),
                _ => {}
            }
        }
        if let Some(v) = &b.value {
            expr(v, out);
        }
    }
    fn vars_of(v: &ForVars, out: &mut HashSet<LocalId>) {
        match v {
            ForVars::One(l) => {
                out.insert(*l);
            }
            ForVars::Tuple(ls) => out.extend(ls.iter().copied()),
        }
    }
    block(&f.body, &mut out);
    out
}

/// Every type that appears in a function.
fn collect_fn_types(f: &TFn, out: &mut Vec<Ty>) {
    out.push(f.ret);
    if let Some(e) = f.env {
        out.push(e);
    }
    out.extend(f.locals.iter().map(|l| l.1));
    fn place(p: &TPlace, out: &mut Vec<Ty>) {
        out.push(p.ty);
        match &p.kind {
            TPlaceKind::Field(b, _) => place(b, out),
            TPlaceKind::Index(b, i) => {
                place(b, out);
                expr(i, out);
            }
            _ => {}
        }
    }
    fn expr(e: &TExpr, out: &mut Vec<Ty>) {
        walk_expr(e, &mut |x| {
            out.push(x.ty);
            if let TExprKind::BuiltinMut(_, p, _) = &x.kind {
                place(p, out);
            }
        });
        match &e.kind {
            TExprKind::If(arms, els) => {
                for (c, b) in arms {
                    expr(c, out);
                    block(b, out);
                }
                block(els, out);
            }
            TExprKind::Match(s, arms) => {
                expr(s, out);
                arms.iter().for_each(|a| block(&a.body, out));
            }
            _ => {}
        }
    }
    fn block(b: &TBlock, out: &mut Vec<Ty>) {
        for s in &b.stmts {
            match s {
                TStmt::Expr(e) | TStmt::Return(Some(e)) => expr(e, out),
                TStmt::Assign(p, e) | TStmt::Compound(p, _, e) => {
                    place(p, out);
                    expr(e, out);
                }
                TStmt::If(arms, els) => {
                    for (c, b) in arms {
                        expr(c, out);
                        block(b, out);
                    }
                    if let Some(b) = els {
                        block(b, out);
                    }
                }
                TStmt::While(c, b) => {
                    expr(c, out);
                    block(b, out);
                }
                TStmt::For(h, b) => {
                    match h {
                        TFor::Range {
                            start, end, step, ..
                        } => {
                            expr(start, out);
                            expr(end, out);
                            if let Some(s) = step {
                                expr(s, out);
                            }
                        }
                        TFor::List { list: e, .. }
                        | TFor::Enumerate { list: e, .. }
                        | TFor::Str { s: e, .. }
                        | TFor::Keys { map: e, .. }
                        | TFor::Items { map: e, .. }
                        | TFor::Set { set: e, .. } => expr(e, out),
                    }
                    block(b, out);
                }
                TStmt::Match(e, arms) => {
                    expr(e, out);
                    arms.iter().for_each(|a| block(&a.body, out));
                }
                _ => {}
            }
        }
        if let Some(v) = &b.value {
            expr(v, out);
        }
    }
    block(&f.body, out);
}

#[allow(dead_code)]
fn origin_is_func(t: &TypeTable, ty: Ty) -> bool {
    matches!(t.kind(ty), TyKind::Closure(c) if matches!(t.closures[*c as usize].origin, ClosureOrigin::Func(_)))
}
