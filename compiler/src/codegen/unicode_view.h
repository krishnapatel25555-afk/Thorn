
/* Private generated helpers for a closed read-only string loop. No runtime ABI changes. */
typedef struct {
    Str row;
    int64_t bytes, chars;
    struct { int64_t cp, pos; } sites[8];
} RtUnicodeView;

static inline bool rt_unicode_cont(unsigned char b) { return (b & 0xc0) == 0x80; }

/* Reject non-scalar or incomplete UTF-8 without any change to the original checked loop. */
static inline unsigned rt_unicode_width(const unsigned char *p, int64_t rem) {
    unsigned b = p[0];
    if (b < 0x80) return 1;
    if (b >= 0xc2 && b <= 0xdf && rem >= 2 && rt_unicode_cont(p[1])) return 2;
    if (b >= 0xe0 && b <= 0xef && rem >= 3 && rt_unicode_cont(p[1]) && rt_unicode_cont(p[2]) &&
        (b != 0xe0 || p[1] >= 0xa0) && (b != 0xed || p[1] < 0xa0)) return 3;
    if (b >= 0xf0 && b <= 0xf4 && rem >= 4 && rt_unicode_cont(p[1]) && rt_unicode_cont(p[2]) &&
        rt_unicode_cont(p[3]) && (b != 0xf0 || p[1] >= 0x90) && (b != 0xf4 || p[1] < 0x90)) return 4;
    return 0;
}

static __attribute__((noinline)) bool rt_unicode_validate(RtUnicodeView *v, Str s) {
    if (str_is_ascii(s)) return false;
    const unsigned char *p = (const unsigned char *)str_ptr(s);
    int64_t n = str_bytes(s), chars = 0, pos = 0;
    while (pos < n) {
        unsigned w = rt_unicode_width(p + pos, n - pos);
        if (!w) return false;
        pos += w;
        chars++;
    }
    *v = (RtUnicodeView){retain_str(s), n, chars, {{0, 0}}};
    return true;
}

static inline bool rt_unicode_view(RtUnicodeView *v, Str s) {
    return s && s->ascii != 1 && s->len >= 256 && (uint64_t)s->len <= PTRDIFF_MAX &&
        s->len <= INT64_MAX - 8 && rt_unicode_validate(v, s);
}

/* Starts at the same UTF-8 boundary reached by str_offset, skipping only a known prefix. */
static inline int64_t rt_unicode_offset(RtUnicodeView *v, unsigned site, int64_t idx) {
    int64_t cp = v->sites[site].cp, pos = v->sites[site].pos;
    if (cp > idx) { cp = 0; pos = 0; }
    const unsigned char *p = (const unsigned char *)str_ptr(v->row);
    while (cp < idx && pos < v->bytes) {
        pos++;
        while (pos < v->bytes && rt_unicode_cont(p[pos])) pos++;
        cp++;
    }
    v->sites[site].cp = cp;
    v->sites[site].pos = pos;
    return pos;
}

static inline Str rt_unicode_at(RtUnicodeView *v, unsigned site, int64_t raw, int line) {
    int64_t idx = rt_index(raw, v->chars, line), pos = rt_unicode_offset(v, site, idx);
    const char *p = str_ptr(v->row);
    /* Validation plus the in-range code-point index gives a full scalar here. Its
       width is bounded by four and fits the remaining row bytes. */
    return str_new(p + pos, utf8_width((unsigned char)p[pos]));
}

static inline RtCh rt_unicode_ch(RtUnicodeView *v, unsigned site, int64_t raw, int line) {
    Str c = rt_unicode_at(v, site, raw, line);
    if (c && c->len == 1 && (unsigned char)c->data[0] < 0x80) {
        int32_t b = (unsigned char)c->data[0];
        release_str(c);
        return (RtCh){b, NULL};
    }
    return (RtCh){-1, c};
}

static inline Str rt_unicode_slice(RtUnicodeView *v, unsigned ls, unsigned hs,
                                   bool hl, int64_t lo, bool hh, int64_t hi) {
    int64_t a, b;
    slice_bounds(v->chars, hl, lo, hh, hi, &a, &b);
    int64_t x = hl ? rt_unicode_offset(v, ls, a) : 0;
    int64_t y = hh ? rt_unicode_offset(v, hs, b) : v->bytes;
    if (x == 0 && y == v->bytes) return retain_str(v->row);
    return str_new(str_ptr(v->row) + x, y - x);
}
