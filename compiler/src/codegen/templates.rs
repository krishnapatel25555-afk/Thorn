//! C templates for container types. Placeholders: `$L`/`$M` container C type, `$K` helper key of
//! the container, `$E` element C type, `$EK` element helper key; maps add `$KT`/`$KK` (key) and
//! `$VT`/`$VK` (value).

pub const LIST_STRUCT: &str = "struct $L_ { int64_t rc, len, cap; $E data[]; };\n";

pub const LIST_PROTOS: &str = "\
static $L alloc_$K(int64_t cap);
static inline $L retain_$K($L l);
static void release_$K($L l);
static inline int64_t len_$K($L l);
static inline $E get_$K($L l, int64_t i, int line);
static $L unique_$K($L *p, int64_t need);
static inline $E *at_$K($L *p, int64_t i, int line);
static inline void push_$K($L *p, $E v);
static inline $E pop_$K($L *p, int line);
static $E pop_slow_$K($L *p, int line);
static $E popat_$K($L *p, int64_t i, int line);
static void insert_$K($L *p, int64_t i, $E v);
static $L concat_$K($L a, $L b);
static void extend_$K($L *p, $L b);
static $L repeat_$K($L a, int64_t k, int line);
static $L slice_$K($L a, bool hl, int64_t lo, bool hh, int64_t hi);
static $L rev_$K($L a);
static $L rev_own_$K($L a);
static void repr_$K(Str *sb, $L a);
static inline void str_$K(Str *sb, $L a);
";

pub const LIST_BODY: &str = "\
static $L alloc_$K(int64_t cap) {
    if (cap < 1) cap = 1;
    $L l = ($L)rt_alloc(rt_array_bytes(sizeof(struct $L_), cap, sizeof($E)));
    l->rc = 1; l->len = 0; l->cap = cap;
    return l;
}
static inline $L retain_$K($L l) { if (l) { RT_CHECK_LIVE(l->rc); l->rc++; } return l; }
static void release_$K($L l) {
    if (!l) return;
    RT_CHECK_LIVE(l->rc);
    if (--l->rc == 0) {
        for (int64_t i = 0; i < l->len; i++) release_$EK(l->data[i]);
        rt_free(l);
    }
}
static inline int64_t len_$K($L l) { return l ? l->len : 0; }
static inline $E get_$K($L l, int64_t i, int line) {
    i = rt_index(i, len_$K(l), line);
    return l->data[i];
}
static $L unique_$K($L *p, int64_t need) {
    $L l = *p;
    int64_t n = len_$K(l);
    if (l && l->rc == 1) {
        if (l->cap < need) {
            int64_t c = rt_grow(l->cap, need);
            l = ($L)rt_realloc(l, rt_array_bytes(sizeof(struct $L_), c, sizeof($E)));
            l->cap = c;
            *p = l;
        }
        return l;
    }
    $L r = alloc_$K(need > n ? rt_grow(n, need) : n);
    for (int64_t i = 0; i < n; i++) r->data[i] = retain_$EK(l->data[i]);
    r->len = n;
    if (l) l->rc--;
    *p = r;
    return r;
}
static inline $E *at_$K($L *p, int64_t i, int line) {
    i = rt_index(i, len_$K(*p), line);
    $L l = *p; /* not NULL: the index check passed */
    if (RT_UNLIKELY(l->rc != 1)) l = unique_$K(p, 0);
    return &l->data[i];
}
static inline void push_$K($L *p, $E v) {
    $L l = *p;
    if (!(l && l->rc == 1 && l->len < l->cap)) l = unique_$K(p, rt_len_add(len_$K(l), 1));
    l->data[l->len++] = v;
}
/* A list that nothing else holds and that is not empty pops without a call (a stack machine
   pops on most instructions). */
static inline $E pop_$K($L *p, int line) {
    $L l = *p;
    if (RT_LIKELY(l && l->rc == 1 && l->len > 0)) return l->data[--l->len];
    return pop_slow_$K(p, line);
}
static $E pop_slow_$K($L *p, int line) {
    if (!len_$K(*p)) rt_panic(line, \"pop from an empty list\");
    $L l = unique_$K(p, 0);
    return l->data[--l->len];
}
static $E popat_$K($L *p, int64_t i, int line) {
    i = rt_index(i, len_$K(*p), line);
    $L l = unique_$K(p, 0);
    $E v = l->data[i];
    memmove(l->data + i, l->data + i + 1, sizeof($E) * (size_t)(l->len - i - 1));
    l->len--;
    return v;
}
static void insert_$K($L *p, int64_t i, $E v) {
    int64_t n = len_$K(*p);
    if (i < 0) i += n;
    if (i < 0) i = 0;
    if (i > n) i = n;
    $L l = unique_$K(p, rt_len_add(n, 1));
    memmove(l->data + i + 1, l->data + i, sizeof($E) * (size_t)(n - i));
    l->data[i] = v;
    l->len++;
}
static $L concat_$K($L a, $L b) {
    int64_t n = len_$K(a), m = len_$K(b);
    if (!m) return retain_$K(a);
    if (!n) return retain_$K(b);
    int64_t size = rt_len_add(n, m);
    $L r = alloc_$K(size);
    for (int64_t i = 0; i < n; i++) r->data[i] = retain_$EK(a->data[i]);
    for (int64_t i = 0; i < m; i++) r->data[n + i] = retain_$EK(b->data[i]);
    r->len = size;
    return r;
}
static void extend_$K($L *p, $L b) {
    int64_t m = len_$K(b);
    if (!m) return;
    $L keep = retain_$K(b);
    $L l = unique_$K(p, rt_len_add(len_$K(*p), m));
    for (int64_t i = 0; i < m; i++) l->data[l->len++] = retain_$EK(keep->data[i]);
    release_$K(keep);
}
static $L repeat_$K($L a, int64_t k, int line) {
    int64_t n = len_$K(a), t;
    if (k <= 0 || !n) return NULL;
    if (__builtin_mul_overflow(n, k, &t)) rt_panic(line, \"list repetition is too large\");
    $L r = alloc_$K(t);
    if (n == 1) {
        /* `[x]*k`: the value is read once, so for plain values the fill is a memset or a vector
           loop (a store into r could otherwise change a, as far as the C compiler knows) */
        $E v = a->data[0];
        for (int64_t j = 0; j < t; j++) r->data[j] = retain_$EK(v);
    } else {
        for (int64_t j = 0; j < k; j++)
            for (int64_t i = 0; i < n; i++) r->data[j * n + i] = retain_$EK(a->data[i]);
    }
    r->len = t;
    return r;
}
static $L slice_$K($L a, bool hl, int64_t lo, bool hh, int64_t hi) {
    int64_t x, y, n = len_$K(a);
    slice_bounds(n, hl, lo, hh, hi, &x, &y);
    if (x == 0 && y == n) return retain_$K(a);
    if (x == y) return NULL;
    $L r = alloc_$K(y - x);
    for (int64_t i = x; i < y; i++) r->data[r->len++] = retain_$EK(a->data[i]);
    return r;
}
static $L rev_$K($L a) {
    int64_t n = len_$K(a);
    if (!n) return NULL;
    $L r = alloc_$K(n);
    for (int64_t i = 0; i < n; i++) r->data[i] = retain_$EK(a->data[n - 1 - i]);
    r->len = n;
    return r;
}
/* rev of a list the caller hands over: one that nothing else holds is reversed in place. */
static $L rev_own_$K($L a) {
    if (!a || a->rc != 1) {
        $L r = rev_$K(a);
        release_$K(a);
        return r;
    }
    for (int64_t i = 0, j = a->len - 1; i < j; i++, j--) {
        $E t = a->data[i];
        a->data[i] = a->data[j];
        a->data[j] = t;
    }
    return a;
}
static void repr_$K(Str *sb, $L a) {
    sb_addc(sb, '[');
    for (int64_t i = 0; i < len_$K(a); i++) {
        if (i) sb_add(sb, \", \", 2);
        repr_$EK(sb, a->data[i]);
    }
    sb_addc(sb, ']');
}
static inline void str_$K(Str *sb, $L a) { repr_$K(sb, a); }
";

pub const LIST_EQ_PROTOS: &str = "\
static bool eq_$K($L a, $L b);
static bool contains_$K($L a, $E x);
static int64_t find_$K($L a, $E x);
static int64_t count_$K($L a, $E x);
";

pub const LIST_EQ_BODY: &str = "\
static bool eq_$K($L a, $L b) {
    int64_t n = len_$K(a);
    if (n != len_$K(b)) return false;
    if (a == b) return true;
    for (int64_t i = 0; i < n; i++)
        if (!eq_$EK(a->data[i], b->data[i])) return false;
    return true;
}
static int64_t find_$K($L a, $E x) {
    for (int64_t i = 0; i < len_$K(a); i++)
        if (eq_$EK(a->data[i], x)) return i;
    return -1;
}
static bool contains_$K($L a, $E x) { return find_$K(a, x) >= 0; }
static int64_t count_$K($L a, $E x) {
    int64_t c = 0;
    for (int64_t i = 0; i < len_$K(a); i++) c += eq_$EK(a->data[i], x);
    return c;
}
";

/// Compare a list with its own reverse without building a second list.
pub const LIST_EQ_REV: &str = "\
static bool eq_rev_$K($L a) {
    int64_t n = len_$K(a);
    for (int64_t i = 0; i < n / 2; i++)
        if (!eq_$EK(a->data[i], a->data[n - 1 - i])) return false;
    return true;
}
";

pub const LIST_HASH: &str = "\
static uint64_t hash_$K($L a) {
    uint64_t h = 0x6a09e667f3bcc908ULL;
    for (int64_t i = 0; i < len_$K(a); i++) h = rt_combine(h, hash_$EK(a->data[i]));
    return h;
}
";

pub const LIST_ORD_PROTOS: &str = "\
static int cmp_$K($L a, $L b);
static $L sort_$K($L a);
static $L sort_own_$K($L a);
static $E best_$K($L a, int want_max, int line);
static void heappush_$K($L *p, $E v);
static $E heappop_$K($L *p, int line);
";

pub const LIST_ORD_BODY: &str = "\
static int cmp_$K($L a, $L b) {
    int64_t n = len_$K(a), m = len_$K(b);
    for (int64_t i = 0; i < n && i < m; i++) {
        int c = cmp_$EK(a->data[i], b->data[i]);
        if (c) return c;
    }
    return (n > m) - (n < m);
}
static void msort_$K($E *a, $E *tmp, int64_t n) {
    if (n <= 16) {
        for (int64_t i = 1; i < n; i++) {
            $E x = a[i];
            int64_t j = i;
            while (j > 0 && cmp_$EK(a[j - 1], x) > 0) { a[j] = a[j - 1]; j--; }
            a[j] = x;
        }
        return;
    }
    int64_t h = n / 2;
    msort_$K(a, tmp, h);
    msort_$K(a + h, tmp, n - h);
    if (cmp_$EK(a[h - 1], a[h]) <= 0) return;
    memcpy(tmp, a, sizeof($E) * (size_t)h);
    int64_t i = 0, j = h, k = 0;
    while (i < h && j < n) a[k++] = cmp_$EK(a[j], tmp[i]) < 0 ? a[j++] : tmp[i++];
    while (i < h) a[k++] = tmp[i++];
}
static $L sort_$K($L a) {
    int64_t n = len_$K(a);
    if (n < 2) return retain_$K(a);
    $L r = alloc_$K(n);
    for (int64_t i = 0; i < n; i++) r->data[i] = retain_$EK(a->data[i]);
    r->len = n;
    $E *tmp = ($E *)rt_alloc(sizeof($E) * (size_t)(n / 2 + 1));
    msort_$K(r->data, tmp, n);
    rt_free(tmp);
    return r;
}
/* `xs.sort` of a temporary: sorted in place when nothing else holds it. Takes the reference. */
static $L sort_own_$K($L a) {
    int64_t n = len_$K(a);
    if (n < 2) return a;
    if (a->rc != 1) {
        $L r = sort_$K(a);
        release_$K(a);
        return r;
    }
    $E *tmp = ($E *)rt_alloc(sizeof($E) * (size_t)(n / 2 + 1));
    msort_$K(a->data, tmp, n);
    rt_free(tmp);
    return a;
}
static $E best_$K($L a, int want_max, int line) {
    int64_t n = len_$K(a);
    if (!n) rt_panic(line, want_max ? \"max of an empty list\" : \"min of an empty list\");
    int64_t b = 0;
    for (int64_t i = 1; i < n; i++) {
        int c = cmp_$EK(a->data[i], a->data[b]);
        if (want_max ? c > 0 : c < 0) b = i;
    }
    return a->data[b];
}
static void heappush_$K($L *p, $E v) {
    push_$K(p, v);
    $E *a = (*p)->data;
    int64_t i = (*p)->len - 1;
    while (i > 0) {
        int64_t up = (i - 1) / 2;
        if (cmp_$EK(v, a[up]) >= 0) break;
        a[i] = a[up];
        i = up;
    }
    a[i] = v;
}
static $E heappop_$K($L *p, int line) {
    if (!len_$K(*p)) rt_panic(line, \"pop from an empty heap\");
    $L l = unique_$K(p, 0);
    $E *a = l->data, top = a[0], last = a[--l->len];
    int64_t n = l->len, i = 0;
    if (!n) return top;
    for (;;) {
        int64_t c = 2 * i + 1;
        if (c >= n) break;
        if (c + 1 < n && cmp_$EK(a[c + 1], a[c]) < 0) c++;
        if (cmp_$EK(a[c], last) >= 0) break;
        a[i] = a[c];
        i = c;
    }
    a[i] = last;
    return top;
}
";

/// `s.split`, `s.split(sep)`, `s.lines`, `s.words` and `s.chars` as a list, built from the same
/// `str_next_*` walks as the runtime's builders, pushing into the list itself.
pub const LIST_PIECES_PROTOS: &str = "\
static $L pieces_fit_$K($L r);
static $L pieces_ws_$K(Str s);
static $L pieces_sep_$K(Str s, Str sep, int line);
static $L pieces_byte_$K(Str s, char c);
static $L pieces_line_$K(Str s);
static $L pieces_word_$K(Str s);
static $L pieces_char_$K(Str s);
";

pub const LIST_PIECES: &str = "\
/* A list of 128 KiB or more moves to an exact-size block, as malloc would place it apart: its
   growth block would otherwise stay at the top of the heap, which then shrinks and grows again
   under every allocation after it. */
static $L pieces_fit_$K($L r) {
    if (r && r->cap > r->len && r->cap >= 16384) {
        $L t = alloc_$K(r->len);
        memcpy(t->data, r->data, sizeof(Str) * (size_t)r->len);
        t->len = r->len;
        rt_free(r);
        return t;
    }
    return r;
}
static $L pieces_ws_$K(Str s) {
    $L r = NULL;
    int64_t i = 0;
    Str x;
    while (str_next_ws(s, &i, &x)) push_$K(&r, x);
    return pieces_fit_$K(r);
}
static $L pieces_sep_$K(Str s, Str sep, int line) {
    if (str_bytes(sep) == 0) rt_panic(line, \"split separator is empty\");
    $L r = NULL;
    int64_t i = 0;
    Str x;
    while (str_next_sep(s, sep, &i, &x)) push_$K(&r, x);
    return pieces_fit_$K(r);
}
static $L pieces_byte_$K(Str s, char c) {
    $L r = NULL;
    int64_t i = 0;
    Str x;
    while (str_next_byte(s, c, &i, &x)) push_$K(&r, x);
    return pieces_fit_$K(r);
}
static $L pieces_line_$K(Str s) {
    $L r = NULL;
    int64_t i = 0;
    Str x;
    while (str_next_line(s, &i, &x)) push_$K(&r, x);
    return pieces_fit_$K(r);
}
static $L pieces_word_$K(Str s) {
    $L r = NULL;
    int64_t i = 0;
    Str x;
    while (str_next_word(s, &i, &x)) push_$K(&r, x);
    return pieces_fit_$K(r);
}
static $L pieces_char_$K(Str s) {
    /* An ASCII string has exactly one character per byte. */
    $L r = s && s->len && s->ascii == 1 ? alloc_$K(s->len) : NULL;
    int64_t i = 0;
    Str x;
    while (str_next_char(s, &i, &x)) push_$K(&r, x);
    return pieces_fit_$K(r);
}
";

pub const LIST_FROM_STRS: &str = "\
static $L from_strs_$K(RtStrs v) {
    if (!v.n) { rt_free(v.p); return NULL; }
    $L r = alloc_$K(v.n);
    memcpy(r->data, v.p, sizeof(Str) * (size_t)v.n);
    r->len = v.n;
    rt_free(v.p);
    return r;
}
";

/// Stable merge sort of indices by a key array (for `sort{key}`), per key type.
pub const SORT_PERM: &str = "\
static void sortperm_$EK(const $E *keys, int64_t *perm, int64_t *tmp, int64_t n) {
    if (n <= 16) {
        for (int64_t i = 1; i < n; i++) {
            int64_t x = perm[i], j = i;
            while (j > 0 && cmp_$EK(keys[perm[j - 1]], keys[x]) > 0) { perm[j] = perm[j - 1]; j--; }
            perm[j] = x;
        }
        return;
    }
    int64_t h = n / 2;
    sortperm_$EK(keys, perm, tmp, h);
    sortperm_$EK(keys, perm + h, tmp, n - h);
    if (cmp_$EK(keys[perm[h - 1]], keys[perm[h]]) <= 0) return;
    memcpy(tmp, perm, sizeof(int64_t) * (size_t)h);
    int64_t i = 0, j = h, k = 0;
    while (i < h && j < n) perm[k++] = cmp_$EK(keys[perm[j]], keys[tmp[i]]) < 0 ? perm[j++] : tmp[i++];
    while (i < h) perm[k++] = tmp[i++];
}
/* `sort{key}[:k]`: the first min(k, n) indices of the stable order of keys[0..n) into perm, in
   order. A short buffer of the best so far replaces sorting everything: an index enters only if its
   key is smaller than the worst kept one, so equal keys keep their order. A large k sorts all. */
static int64_t sorttop_$EK(const $E *keys, int64_t *perm, int64_t *tmp, int64_t n, int64_t k) {
    if (k >= n || k > 64 || k * 8 > n) {
        sortperm_$EK(keys, perm, tmp, n);
        return k < n ? k : n;
    }
    if (k <= 0) return 0;
    int64_t m = 0;
    for (int64_t i = 0; i < n; i++) {
        if (m == k && cmp_$EK(keys[i], keys[perm[k - 1]]) >= 0) continue;
        int64_t j = m < k ? m++ : k - 1;
        while (j > 0 && cmp_$EK(keys[i], keys[perm[j - 1]]) < 0) {
            perm[j] = perm[j - 1];
            j--;
        }
        perm[j] = i;
    }
    return m;
}
";

pub const MAP_STRUCT: &str = "\
typedef struct { uint64_t h; $KT k; $VT v; bool live; } $M_e;
struct $M_ { int64_t rc, len, n, cap; uint64_t mask; $M_e *e; int32_t *idx;$CTF };
";

pub const MAP_PROTOS: &str = "\
static $M alloc_$K(int64_t cap);
static inline $M retain_$K($M m);
static void release_$K($M m);
static inline int64_t len_$K($M m);
static int64_t find_$K($M m, $KT k, uint64_t h);
static $M unique_$K($M *p);
static $VT *slot_$K($M *p, $KT k);
static void set_$K($M *p, $KT k, $VT v);
static $VT get_$K($M m, $KT k, int line);
static $VT getor_$K($M m, $KT k, $VT d);
static inline bool has_$K($M m, $KT k);
static $VT pop_$K($M *p, $KT k, int line);
static void remove_$K($M *p, $KT k);
static void repr_$K(Str *sb, $M m);
static inline void str_$K(Str *sb, $M m);
";

pub const MAP_BODY: &str = "\
static $M alloc_$K(int64_t cap) {
    if (cap < 4) cap = 4;
    $M m = ($M)rt_alloc(sizeof(struct $M_));
    m->rc = 1; m->len = 0; m->n = 0; m->cap = cap;
    uint64_t isz = 8;
    while (isz < (uint64_t)cap * 2) isz <<= 1;
    m->mask = isz - 1;
    m->e = ($M_e *)rt_alloc(sizeof($M_e) * (size_t)cap);
    m->idx = (int32_t *)rt_calloc((size_t)isz, sizeof(int32_t));$CTINIT
    return m;
}
static inline $M retain_$K($M m) { if (m) { RT_CHECK_LIVE(m->rc); m->rc++; } return m; }
static void release_$K($M m) {
    if (!m) return;
    RT_CHECK_LIVE(m->rc);
    if (--m->rc == 0) {
        for (int64_t i = 0; i < m->n; i++)
            if (m->e[i].live) { release_$KK(m->e[i].k); release_$VK(m->e[i].v); }
        rt_free(m->e); rt_free(m->idx);$CTFREE rt_free(m);
    }
}
static inline int64_t len_$K($M m) { return m ? m->len : 0; }
$CTFN
static int64_t find_$K($M m, $KT k, uint64_t h) {
    if (!m) return -1;
    for (uint64_t i = h & m->mask;; i = (i + 1) & m->mask) {
        int32_t s = m->idx[i];
        if (s == 0) return -1;
        if (s > 0 && m->e[s - 1].h == h && eq_$KK(m->e[s - 1].k, k)) return s - 1;
    }
}
static void place_$K($M m, int64_t j) {
    uint64_t i = m->e[j].h & m->mask;
    while (m->idx[i] > 0) i = (i + 1) & m->mask;
    m->idx[i] = (int32_t)(j + 1);
}
/* Compact live entries and rebuild the index with room for `cap` entries. */
static void rebuild_$K($M m, int64_t cap) {
    int64_t k = 0;
    for (int64_t i = 0; i < m->n; i++)
        if (m->e[i].live) m->e[k++] = m->e[i];
    m->n = k;
    if (cap != m->cap) { m->e = ($M_e *)rt_realloc(m->e, sizeof($M_e) * (size_t)cap); m->cap = cap; }
    uint64_t isz = 8;
    while (isz < (uint64_t)cap * 2) isz <<= 1;
    rt_free(m->idx);
    m->idx = (int32_t *)rt_calloc((size_t)isz, sizeof(int32_t));
    m->mask = isz - 1;
    for (int64_t i = 0; i < m->n; i++) place_$K(m, i);$CTREB
}
static $M unique_$K($M *p) {
    $M m = *p;
    if (m && m->rc == 1) return m;
    int64_t len = len_$K(m);
    $M r = alloc_$K(len);
    for (int64_t i = 0; m && i < m->n; i++)
        if (m->e[i].live) {
            $M_e *x = &r->e[r->n];
            x->h = m->e[i].h; x->k = retain_$KK(m->e[i].k); x->v = retain_$VK(m->e[i].v); x->live = true;
            place_$K(r, r->n++);
        }
    r->len = len;
    if (m) m->rc--;
    *p = r;
    return r;
}
static $VT *slot_$K($M *p, $KT k) {
    uint64_t h = hash_$KK(k);
    $M m = unique_$K(p);
    int64_t f = find_$K(m, k, h);
    if (f >= 0) return &m->e[f].v;
    if (m->n == m->cap) rebuild_$K(m, m->len * 2 >= m->cap ? rt_grow(m->cap, m->cap + 1) : m->cap);
    int64_t j = m->n++;
    m->e[j].h = h; m->e[j].k = retain_$KK(k); m->e[j].live = true;
    memset(&m->e[j].v, 0, sizeof m->e[j].v);
    m->len++;
    place_$K(m, j);$CTSET
    return &m->e[j].v;
}
static void set_$K($M *p, $KT k, $VT v) {
    $VT *s = slot_$K(p, k);
    $VT old = *s;
    *s = v;
    release_$VK(old);
}
RT_COLD static void missing_$K($KT k, int line) {
    Str s = NULL;
    repr_$KK(&s, k);
    rt_panic(line, \"key not found: %.*s\", (int)str_bytes(s), str_ptr(s));
}
static $VT get_$K($M m, $KT k, int line) {
    int64_t f = find_$K(m, k, hash_$KK(k));
    if (f < 0) missing_$K(k, line);
    return m->e[f].v;
}
static $VT getor_$K($M m, $KT k, $VT d) {
    int64_t f = find_$K(m, k, hash_$KK(k));
    return f >= 0 ? m->e[f].v : d;
}
static inline bool has_$K($M m, $KT k) { return find_$K(m, k, hash_$KK(k)) >= 0; }
static $VT pop_$K($M *p, $KT k, int line) {
    uint64_t h = hash_$KK(k);
    if (find_$K(*p, k, h) < 0) missing_$K(k, line);
    $M m = unique_$K(p);
    int64_t f = find_$K(m, k, h);
    uint64_t i = h & m->mask;
    while (m->idx[i] != f + 1) i = (i + 1) & m->mask;
    m->idx[i] = -1;
    m->e[f].live = false;
    m->len--;$CTDEL
    release_$KK(m->e[f].k);
    $VT v = m->e[f].v;
    if (m->n > 16 && m->len * 4 < m->n) rebuild_$K(m, m->cap);
    return v;
}
static void remove_$K($M *p, $KT k) {
    if (has_$K(*p, k)) release_$VK(pop_$K(p, k, 0));
}
";

pub const MAP_REPR: &str = "\
static void repr_$K(Str *sb, $M m) {
    sb_addc(sb, '{');
    int64_t c = 0;
    for (int64_t i = 0; m && i < m->n; i++)
        if (m->e[i].live) {
            if (c++) sb_add(sb, \", \", 2);
            repr_$KK(sb, m->e[i].k);
            sb_add(sb, \": \", 2);
            repr_$VK(sb, m->e[i].v);
        }
    sb_addc(sb, '}');
}
static inline void str_$K(Str *sb, $M m) { repr_$K(sb, m); }
";

pub const SET_REPR: &str = "\
static void repr_$K(Str *sb, $M m) {
    if (!len_$K(m)) { sb_adds(sb, \"set()\"); return; }
    sb_addc(sb, '{');
    int64_t c = 0;
    for (int64_t i = 0; i < m->n; i++)
        if (m->e[i].live) {
            if (c++) sb_add(sb, \", \", 2);
            repr_$KK(sb, m->e[i].k);
        }
    sb_addc(sb, '}');
}
static inline void str_$K(Str *sb, $M m) { repr_$K(sb, m); }
";

pub const MAP_EQ: &str = "\
static bool eq_$K($M a, $M b) {
    if (len_$K(a) != len_$K(b)) return false;
    for (int64_t i = 0; a && i < a->n; i++)
        if (a->e[i].live) {
            int64_t f = find_$K(b, a->e[i].k, a->e[i].h);
            if (f < 0 || !eq_$VK(a->e[i].v, b->e[f].v)) return false;
        }
    return true;
}
";

/// The parts of a map or set with text keys that keep a table from one-byte ASCII keys to their
/// entries (see `rt_key_byte`), in the order of `map_ctab_pairs`; empty for other keys.
pub const MAP_CTAB: [(&str, &str); 6] = [
    ("$CTF", " uint32_t *ctab; int64_t ctn;"),
    ("$CTINIT", " m->ctab = NULL; m->ctn = 0;"),
    ("$CTFREE", " if (m->ctab) rt_free(m->ctab);"),
    (
        "$CTFN",
        "/* A small map whose keys are all one-byte ASCII strings answers lookups by a character from
   a table of entry + 1 per byte, built at its 32nd such lookup: no hashing or probing. A longer
   key added later drops the table for good. Other lookups never look at it. */
RT_COLD static bool ctab_$K($M m) {
    for (int64_t i = 0; i < m->n; i++)
        if (m->e[i].live && rt_key_byte(m->e[i].k) < 0) return false;
    if (!m->ctab) m->ctab = (uint32_t *)rt_alloc(128 * sizeof(uint32_t));
    memset(m->ctab, 0, 128 * sizeof(uint32_t));
    for (int64_t i = 0; i < m->n; i++)
        if (m->e[i].live) m->ctab[rt_key_byte(m->e[i].k)] = (uint32_t)(i + 1);
    return true;
}",
    ),
    (
        "$CTSET",
        "
    if (m->ctab) {
        if (rt_key_byte(k) >= 0) m->ctab[rt_key_byte(k)] = (uint32_t)(j + 1);
        else { rt_free(m->ctab); m->ctab = NULL; }
    }",
    ),
    (
        "$CTDEL",
        "
    if (m->ctab) m->ctab[rt_key_byte(m->e[f].k)] = 0;",
    ),
];

/// Lookups by a key the compiler sees is one character (`for c in s`, `s[i]`), for maps and sets
/// with text keys: they use the table of `$CTFN` when the map has one.
pub const MAP_CHAR: &str = "\
static int64_t find1_$K($M m, Str k) {
    if (!m) return -1;
    if (m->ctab) {
        int b = rt_key_byte(k);
        return b < 0 ? -1 : (int64_t)m->ctab[b] - 1;
    }
    if (m->len <= 128 && m->ctn < 32 && ++m->ctn == 32 && ctab_$K(m)) return find1_$K(m, k);
    return find_$K(m, k, hash_str(k));
}
static inline bool has1_$K($M m, Str k) { return find1_$K(m, k) >= 0; }
static inline $VT get1_$K($M m, Str k, int line) {
    int64_t f = find1_$K(m, k);
    if (f < 0) missing_$K(k, line);
    return m->e[f].v;
}
static inline $VT getor1_$K($M m, Str k, $VT d) {
    int64_t f = find1_$K(m, k);
    return f >= 0 ? m->e[f].v : d;
}
";

pub fn fill(template: &str, pairs: &[(&str, &str)]) -> String {
    // Replace longer placeholders first so `$KT` is not clobbered by `$K`.
    let mut sorted: Vec<&(&str, &str)> = pairs.iter().collect();
    sorted.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));
    let mut out = template.to_string();
    for (k, v) in sorted {
        out = out.replace(k, v);
    }
    out
}

/// Heap storage which is used only by a proven private local, not by ordinary lists.
pub const PACKED_HEAP_STRUCT: &str = r#"
typedef struct { uint64_t *a; int64_t len, cap; $L wide; } Hp_$K;
"#;
pub const PACKED_HEAP_PROTOS: &str = r#"
static inline int64_t hp_len_$K(const Hp_$K *h);
static void hp_free_$K(Hp_$K *h);
static void hp_push_$K(Hp_$K *h, $E v);
static $E hp_pop_$K(Hp_$K *h, int line);
"#;
pub const PACKED_HEAP_BODY: &str = r#"
static inline $E hp_decode_$K(uint64_t x) {
    return ($E){(int64_t)(x >> 32) - INT64_C(2147483648),
                (int64_t)(x & UINT32_MAX) - INT64_C(2147483648)};
}
static inline int64_t hp_len_$K(const Hp_$K *h) {
    return h->wide ? len_$K(h->wide) : h->len;
}
static void hp_free_$K(Hp_$K *h) {
    if (h->wide) release_$K(h->wide);
    if (h->a) rt_free(h->a);
    *h = (Hp_$K){0};
}
static RT_COLD void hp_widen_$K(Hp_$K *h, $E v) {
    int64_t cap = h->cap ? h->cap : 1;
    int64_t need = rt_len_add(h->len, 1);
    if (cap < need) cap = rt_grow(cap, need);
    $L w = alloc_$K(cap);
    for (int64_t i = 0; i < h->len; ++i) w->data[i] = hp_decode_$K(h->a[i]);
    w->len = h->len;
    if (h->a) rt_free(h->a);
    *h = (Hp_$K){.wide = w};
    heappush_$K(&h->wide, v);
}
static void hp_push_$K(Hp_$K *h, $E v) {
    if (RT_UNLIKELY(h->wide)) { heappush_$K(&h->wide, v); return; }
    uint64_t a = (uint64_t)v.f0 + UINT64_C(2147483648);
    uint64_t b = (uint64_t)v.f1 + UINT64_C(2147483648);
    if (RT_UNLIKELY((a | b) > UINT32_MAX)) { hp_widen_$K(h, v); return; }
    uint64_t item = (a << 32) | b;
    if (RT_UNLIKELY(h->len == h->cap)) {
        int64_t need = rt_len_add(h->len, 1);
        int64_t cap = h->cap ? rt_grow(h->cap, need) : 1;
        size_t bytes = rt_array_bytes(0, cap, sizeof(uint64_t));
        h->a = h->a ? (uint64_t *)rt_realloc(h->a, bytes) : (uint64_t *)rt_alloc(bytes);
        h->cap = cap;
    }
    int64_t i = h->len++;
    while (i > 0) {
        int64_t parent = (i - 1) / 2;
        uint64_t old = h->a[parent];
        if (item >= old) break;
        h->a[i] = old;
        i = parent;
    }
    h->a[i] = item;
}
static $E hp_pop_$K(Hp_$K *h, int line) {
    if (RT_UNLIKELY(h->wide)) return heappop_$K(&h->wide, line);
    if (RT_UNLIKELY(!h->len)) rt_panic(line, "pop from an empty heap");
    int64_t n = --h->len, i = 0;
    uint64_t *a = h->a, top = a[0], last = a[n];
    if (!n) return hp_decode_$K(top);
    while (i < n / 2) {
        int64_t c = 2 * i + 1;
        if (c + 1 < n && a[c + 1] < a[c]) ++c;
        uint64_t child = a[c];
        if (child >= last) break;
        a[i] = child;
        i = c;
    }
    a[i] = last;
    return hp_decode_$K(top);
}
"#;

pub const MAP_STR_SPAN_SLOT: &str = r#"
static inline $VT *slot_span_$K($M *p, Str src, int64_t off, int64_t n) {
    const char *s = str_ptr(src) + off;
    $M m = *p;
    if (m && m->rc == 1) {
        uint64_t h = n ? (rt_hash_bytes(s, n) | UINT64_C(1)) : UINT64_C(0x51ed270b27a5d0c7);
        for (uint64_t i = h & m->mask;; i = (i + 1) & m->mask) {
            int32_t j = m->idx[i];
            if (j == 0) break;
            if (j > 0 && m->e[j - 1].h == h) {
                Str k = m->e[j - 1].k;
                if (str_bytes(k) == n && rt_bytes_eq(str_ptr(k), s, n)) return &m->e[j - 1].v;
            }
        }
    }
    Str owned = rt_piece(src, s, n);
    $VT *out = slot_$K(p, owned);
    release_str(owned);
    return out;
}
"#;

/// Magnitude of every value in a rectangular prefix, or UINT64_MAX for missing cells.
/// 2^63 (the magnitude of INT64_MIN) fits uint64_t and is distinct from the sentinel.
pub const CONTRACTION_BOUND: &str = "
static uint64_t $F($L matrix, int64_t rows, int64_t cols) {
    if (!matrix || matrix->len < rows) return UINT64_MAX;
    uint64_t max = 0;
    for (int64_t i = 0; i < rows; i++) {
        if (!matrix->data[i] || matrix->data[i]->len < cols) return UINT64_MAX;
        const int64_t *row = matrix->data[i]->data;
        for (int64_t j = 0; j < cols; j++) {
            int64_t v = row[j];
            uint64_t mag = v < 0 ? -(uint64_t)v : (uint64_t)v;
            if (mag > max) max = mag;
        }
    }
    return max;
}
";

/// Guarded early return for a borrowed string whose default sort-and-join is the entire body.
pub const ASCII_SORT_JOIN_RETURN: &str = r#"#if !defined(THORN_NO_ASCII_SORT_JOIN)
    /* .chars produces one unsigned byte per position on known ASCII.
       For at most 16 characters the original sort also uses insertion sort.
       The argument is borrowed; sort only the fresh result. */
    if ($S && $S->ascii == 1 && $S->len > 0 && $S->len <= 16) {
        int64_t count = $S->len;
        Str result = str_alloc(count);
        unsigned char *dst = (unsigned char *)result->data;
        memcpy(dst, $S->data, (size_t)count);
        for (int64_t i = 1; i < count; ++i) {
            unsigned char x = dst[i];
            int64_t j = i;
            while (j > 0 && dst[j - 1] > x) {
                dst[j] = dst[j - 1]; --j;
            }
            dst[j] = x;
        }
        result->len = count;
        result->data[count] = 0;
        return result;
    }
#endif
"#;
