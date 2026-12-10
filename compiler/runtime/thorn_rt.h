/* Thorn runtime: the fixed part of every compiled Thorn program.
 *
 * Generated code includes this header once, then defines its own types (lists, maps, records ...)
 * on top of it. Everything here is defined behaviour: integer overflow, bad indexes, division by
 * zero and failed conversions stop the program with a message (exit code 101) instead of invoking
 * undefined behaviour.
 *
 * Memory: strings, lists, maps, sets and enum payloads are reference counted. A count of -1 marks
 * an immortal value (string literals, single-character strings) that is never freed. NULL is the
 * empty string / list / map, so zero-initialised memory is always a valid value.
 */
#ifndef THORN_RT_H
#define THORN_RT_H

#include <errno.h>
#include <float.h>
#include <math.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#endif

#define RT_UNLIKELY(x) __builtin_expect(!!(x), 0)
#define RT_NORETURN __attribute__((noreturn))
#define RT_COLD __attribute__((cold, noinline))

/* ------------------------------------------------------------------ output buffer and panics */

static char rt_out[1 << 16];
static size_t rt_out_len;
static const char *rt_file = "program";
/* A program of several files (v1 modules): line numbers count through the files in order, and
   `rt_where` turns one back into a file and a line. */
static int rt_nfiles = 0;
static const char *const *rt_fnames;
static const int *rt_ffirst;
static void rt_set_files(int n, const char *const *names, const int *first) {
    rt_nfiles = n;
    rt_fnames = names;
    rt_ffirst = first;
}
static void rt_where(int line) {
    const char *file = rt_file;
    for (int i = rt_nfiles - 1; i >= 0; i--) {
        if (line >= rt_ffirst[i]) {
            file = rt_fnames[i];
            line -= rt_ffirst[i] - 1;
            break;
        }
    }
    fprintf(stderr, "%s:%d", file, line);
}

static void rt_flush(void) {
    if (rt_out_len) {
        fwrite(rt_out, 1, rt_out_len, stdout);
        rt_out_len = 0;
    }
    fflush(stdout);
}

static void rt_write(const char *p, size_t n) {
    if (n >= sizeof rt_out) {
        rt_flush();
        fwrite(p, 1, n, stdout);
        return;
    }
    if (rt_out_len + n > sizeof rt_out) rt_flush();
    memcpy(rt_out + rt_out_len, p, n);
    rt_out_len += n;
}

static inline void rt_putc(char c) {
    if (rt_out_len == sizeof rt_out) rt_flush();
    rt_out[rt_out_len++] = c;
}

RT_NORETURN RT_COLD static void rt_panic(int line, const char *fmt, ...) {
    rt_flush();
    rt_where(line);
    fputs(": runtime error: ", stderr);
    va_list ap;
    va_start(ap, fmt);
    vfprintf(stderr, fmt, ap);
    va_end(ap);
    fputc('\n', stderr);
    exit(101);
}

RT_NORETURN RT_COLD static void rt_oom(void) {
    rt_flush();
    fputs("runtime error: out of memory\n", stderr);
    exit(101);
}

RT_NORETURN static void rt_exit(int64_t code) {
    rt_flush();
    exit((int)code);
}

/* Count elements and the header in bytes before allocating. The overflow builtins also
   reject narrowing on platforms where size_t is smaller than a Thorn int. */
static inline size_t rt_array_bytes(size_t header, uint64_t count, size_t stride) {
    size_t bytes;
    if (RT_UNLIKELY(__builtin_mul_overflow(count, stride, &bytes) ||
                    __builtin_add_overflow(header, bytes, &bytes))) rt_oom();
    return bytes;
}

static inline int64_t rt_len_add(int64_t n, int64_t extra) {
    int64_t result;
    if (RT_UNLIKELY(__builtin_add_overflow(n, extra, &result))) rt_oom();
    return result;
}

/* Memory. Debug builds (-DTHORN_DEBUG_ALLOC) count allocations and keep freed blocks, filled with
   a poison pattern, instead of returning them; a leak, a double free or the use of a freed object
   is then reported (exit code 102) rather than going unnoticed. */
#ifdef THORN_DEBUG_ALLOC
#define RT_DEAD INT64_C(0x5EADBEEF5EADBEEF)
typedef struct { size_t size; int64_t state; } RtHdr; /* 16 bytes, keeps the block aligned */
static int64_t rt_live, rt_forever;
RT_NORETURN RT_COLD static void rt_debug_fail(const char *what) {
    rt_flush();
    fprintf(stderr, "thorn debug: %s\n", what);
    exit(102);
}
#define RT_CHECK_LIVE(rc) do { if (RT_UNLIKELY((rc) == RT_DEAD)) rt_debug_fail("use of a freed object"); } while (0)
static void *rt_debug_alloc(size_t n, bool zero) {
    size_t total = rt_array_bytes(sizeof(RtHdr) + 8, n, 1);
    RtHdr *h = (RtHdr *)(zero ? calloc(1, total) : malloc(total));
    if (!h) rt_oom();
    h->size = n;
    h->state = 0;
    rt_live++;
    return h + 1;
}
static inline void *rt_alloc(size_t n) { return rt_debug_alloc(n, false); }
static inline void *rt_calloc(size_t count, size_t size) { return rt_debug_alloc(rt_array_bytes(0, count, size), true); }
static void rt_free(void *p) {
    if (!p) return;
    RtHdr *h = (RtHdr *)p - 1;
    if (h->state == RT_DEAD) rt_debug_fail("double free");
    memset(p, 0xDD, h->size + 8);
    *(int64_t *)p = RT_DEAD;
    h->state = RT_DEAD;
    rt_live--;
}
static void *rt_realloc(void *p, size_t n) {
    if (!p) return rt_debug_alloc(n, false);
    RtHdr *h = (RtHdr *)p - 1;
    if (h->state == RT_DEAD) rt_debug_fail("use of a freed block");
    /* Always move, and keep the old block poisoned as rt_free does: a pointer still held into a
       block that grew reads the poison, whether or not a real realloc would have moved it. */
    void *q = rt_debug_alloc(n, false);
    memcpy(q, p, h->size < n ? h->size : n);
    rt_free(p);
    return q;
}
#else
#define RT_CHECK_LIVE(rc) ((void)0)
static inline void *rt_alloc(size_t n) {
    void *p = malloc(n);
    if (RT_UNLIKELY(!p)) rt_oom();
    return p;
}
static inline void *rt_calloc(size_t count, size_t size) {
    void *p = calloc(count, size);
    if (RT_UNLIKELY(!p)) rt_oom();
    return p;
}
static inline void *rt_realloc(void *p, size_t n) {
    p = realloc(p, n);
    if (RT_UNLIKELY(!p)) rt_oom();
    return p;
}
static inline void rt_free(void *p) { free(p); }
#endif

static inline int64_t rt_grow(int64_t cap, int64_t need) {
    int64_t c = 4;
    /* If speculative growth doesn't fit, request only the size actually needed. */
    if (cap >= 4 && __builtin_add_overflow(cap, cap / 2, &c)) return need;
    return c < need ? need : c;
}

/* ------------------------------------------------------------------ checked integer arithmetic */

static inline int64_t rt_add(int64_t a, int64_t b, int line) {
    int64_t r;
    if (RT_UNLIKELY(__builtin_add_overflow(a, b, &r))) rt_panic(line, "integer overflow in +");
    return r;
}
static inline int64_t rt_sub(int64_t a, int64_t b, int line) {
    int64_t r;
    if (RT_UNLIKELY(__builtin_sub_overflow(a, b, &r))) rt_panic(line, "integer overflow in -");
    return r;
}
static inline int64_t rt_mul(int64_t a, int64_t b, int line) {
    int64_t r;
    if (RT_UNLIKELY(__builtin_mul_overflow(a, b, &r))) rt_panic(line, "integer overflow in *");
    return r;
}
static inline int64_t rt_neg(int64_t a, int line) {
    if (RT_UNLIKELY(a == INT64_MIN)) rt_panic(line, "integer overflow in negation");
    return -a;
}
static inline int64_t rt_abs(int64_t a, int line) { return a < 0 ? rt_neg(a, line) : a; }
static inline int64_t rt_floordiv(int64_t a, int64_t b, int line) {
    if (RT_UNLIKELY(b == 0)) rt_panic(line, "division by zero");
    if (RT_UNLIKELY(a == INT64_MIN && b == -1)) rt_panic(line, "integer overflow in //");
    int64_t q = a / b;
    if ((a % b != 0) && ((a < 0) != (b < 0))) q--;
    return q;
}
static inline int64_t rt_mod(int64_t a, int64_t b, int line) {
    if (RT_UNLIKELY(b == 0)) rt_panic(line, "modulo by zero");
    if (RT_UNLIKELY(b == -1)) return 0;
    int64_t r = a % b;
    if (r != 0 && ((r < 0) != (b < 0))) r += b;
    return r;
}
static int64_t rt_pow(int64_t base, int64_t exp, int line) {
    if (RT_UNLIKELY(exp < 0)) rt_panic(line, "negative exponent for an int (use a float base)");
    int64_t r = 1;
    bool over = false;
    while (exp) {
        if (exp & 1) over |= __builtin_mul_overflow(r, base, &r);
        exp >>= 1;
        /* squaring only happens while higher bits remain, so it overflows only if the result does */
        if (exp) over |= __builtin_mul_overflow(base, base, &base);
        if (RT_UNLIKELY(over)) rt_panic(line, "integer overflow in **");
    }
    return r;
}
/* Check an unsigned count before converting to the signed count accepted by the
   shift helpers. For wrapping shifts, all counts at least the width give zero. */
static inline int64_t rt_shift_count_u64(uint64_t count, int bits, bool wrapping, int line) {
    if (RT_UNLIKELY(count >= (uint64_t)bits)) {
        if (wrapping) return bits;
        rt_panic(line, "shift count %llu out of range 0..%d", (unsigned long long)count, bits - 1);
    }
    return (int64_t)count;
}
static inline int64_t rt_shl(int64_t a, int64_t n, int line) {
    if (RT_UNLIKELY(n < 0 || n > 63)) rt_panic(line, "shift count %lld out of range 0..63", (long long)n);
    int64_t r = (int64_t)((uint64_t)a << n);
    if (RT_UNLIKELY((r >> n) != a)) rt_panic(line, "integer overflow in <<");
    return r;
}
/* `<<%`: multiplies by 2^n modulo 2^64, so the bits shifted out are dropped and a count of 64 or
   more gives 0; a negative count is still an error. */
static inline int64_t rt_shl_wrap(int64_t a, int64_t n, int line) {
    if (RT_UNLIKELY(n < 0)) rt_panic(line, "shift count %lld is negative", (long long)n);
    return n > 63 ? 0 : (int64_t)((uint64_t)a << n);
}
static inline int64_t rt_shr(int64_t a, int64_t n, int line) {
    if (RT_UNLIKELY(n < 0 || n > 63)) rt_panic(line, "shift count %lld out of range 0..63", (long long)n);
    return a >> n;
}
static inline double rt_fdiv(double a, double b, int line) {
    if (RT_UNLIKELY(b == 0.0)) rt_panic(line, "division by zero");
    return a / b;
}
typedef struct { double quotient, remainder; } RtFloatDivmod;
/* Derive both results from the same truncating remainder. Directly flooring a/b can pick the
   neighboring integer when rounded division lands on an exact integer (e.g. 1.0 / 0.1). */
static inline RtFloatDivmod rt_float_divmod(double a, double b) {
    double r = fmod(a, b);
    double q = (a - r) / b;
    if (r == 0.0) {
        r = copysign(0.0, b);
    } else if ((r < 0.0) != (b < 0.0)) {
        r += b;
        q -= 1.0;
    }
    if (q == 0.0) {
        q = copysign(0.0, a / b);
    } else {
        /* The quotient is integral in exact arithmetic; round away the residual division error. */
        double n = floor(q);
        q = (q - n > 0.5) ? n + 1.0 : n;
    }
    return (RtFloatDivmod){q, r};
}
static inline double rt_ffloordiv(double a, double b, int line) {
    if (RT_UNLIKELY(b == 0.0)) rt_panic(line, "division by zero");
    return rt_float_divmod(a, b).quotient;
}
static inline double rt_fmod(double a, double b, int line) {
    if (RT_UNLIKELY(b == 0.0)) rt_panic(line, "modulo by zero");
    return rt_float_divmod(a, b).remainder;
}
/* Half-open bounds are exactly representable as doubles. This also excludes NaN. */
static inline bool rt_fits_i64(double x) { return x >= -0x1p63 && x < 0x1p63; }
static inline int64_t rt_f2i(double x, int line) {
    if (RT_UNLIKELY(!rt_fits_i64(x)))
        rt_panic(line, "cannot convert %g to int", x);
    return (int64_t)x;
}
static inline int64_t rt_index(int64_t i, int64_t n, int line) {
    int64_t j = i < 0 ? i + n : i;
    if (RT_UNLIKELY((uint64_t)j >= (uint64_t)n)) rt_panic(line, "index %lld out of range (length %lld)", (long long)i, (long long)n);
    return j;
}

/* Ranges that are iterated without being built (`range(a,b,s).map{...}`). */
static inline int64_t rt_range_len(int64_t lo, int64_t hi, int64_t step) {
    if (step > 0 ? lo >= hi : lo <= hi) return 0;
    uint64_t span = step > 0 ? (uint64_t)hi - (uint64_t)lo : (uint64_t)lo - (uint64_t)hi;
    uint64_t s = step > 0 ? (uint64_t)step : 0 - (uint64_t)step;
    return (int64_t)((span - 1) / s + 1);
}
/* Advance to the next value; past the end (even by overflowing) it becomes `hi`. */
static inline void rt_range_next(int64_t *v, int64_t step, int64_t hi) {
    if (__builtin_add_overflow(*v, step, v)) *v = hi;
}

/* ------------------------------------------------------------------ hashing */

static inline uint64_t rt_mix(uint64_t x) {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9ULL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebULL;
    x ^= x >> 31;
    return x;
}
static inline uint64_t rt_combine(uint64_t h, uint64_t x) { return rt_mix(h ^ (x + 0x9e3779b97f4a7c15ULL + (h << 6) + (h >> 2))); }
static inline uint64_t hash_int(int64_t x) { return rt_mix((uint64_t)x); }
static inline uint64_t hash_bool(bool x) { return rt_mix((uint64_t)x + 1); }
static inline uint64_t hash_float(double x) {
    if (rt_fits_i64(x)) {
        int64_t whole = (int64_t)x;
        if ((double)whole == x) return hash_int(whole); /* includes both signed zeros */
    }
    uint64_t bits;
    memcpy(&bits, &x, sizeof bits);
    return rt_mix(bits);
}
static uint64_t rt_hash_bytes(const char *p, int64_t n) {
    uint64_t h = 0x243f6a8885a308d3ULL ^ (uint64_t)n;
    while (n >= 8) {
        uint64_t w;
        memcpy(&w, p, 8);
        h = (h ^ w) * 0x9e3779b97f4a7c15ULL;
        h ^= h >> 29;
        p += 8;
        n -= 8;
    }
    uint64_t w = 0;
    memcpy(&w, p, (size_t)n);
    h = (h ^ w) * 0x9e3779b97f4a7c15ULL;
    return rt_mix(h);
}

/* ------------------------------------------------------------------ strings */

typedef struct RtStr {
    int64_t rc;    /* -1: immortal */
    int64_t len;   /* bytes */
    int64_t cap;
    uint64_t hash; /* 0: not computed */
    int32_t ascii; /* -1 unknown, 0 no, 1 yes */
    char data[];
} RtStr;
typedef RtStr *Str;

static inline int64_t str_bytes(Str s) { return s ? s->len : 0; }
static inline const char *str_ptr(Str s) { return s ? s->data : ""; }
static inline Str retain_str(Str s) {
    if (s) {
        RT_CHECK_LIVE(s->rc);
        if (s->rc > 0) s->rc++;
    }
    return s;
}
static inline void release_str(Str s) {
    if (s) {
        RT_CHECK_LIVE(s->rc);
        if (s->rc > 0 && --s->rc == 0) rt_free(s);
    }
}

static Str str_alloc(int64_t cap) {
    Str s = (Str)rt_alloc(rt_array_bytes(sizeof(RtStr) + 1, cap, 1));
    s->rc = 1;
    s->len = 0;
    s->cap = cap;
    s->hash = 0;
    s->ascii = -1;
    s->data[0] = 0;
    return s;
}

static Str str_new(const char *p, int64_t n) {
    if (n == 0) return NULL;
    Str s = str_alloc(n);
    memcpy(s->data, p, (size_t)n);
    s->data[n] = 0;
    s->len = n;
    return s;
}

static Str str_immortal(const char *p, int64_t n) {
    Str s = str_new(p, n);
    if (s) s->rc = -1;
#ifdef THORN_DEBUG_ALLOC
    if (s) rt_forever++;
#endif
    return s;
}

static Str rt_char_strs[256];

static inline Str str_char(unsigned char c) { return rt_char_strs[c]; }

/* Make *sb unique with room for `extra` more bytes, for in-place appends. */
static void str_reserve(Str *sb, int64_t extra) {
    Str s = *sb;
    int64_t len = str_bytes(s), need = rt_len_add(len, extra);
    if (s && s->rc == 1 && s->cap >= need) return;
    if (s && s->rc == 1) {
        int64_t cap = rt_grow(s->cap, need);
        s = (Str)rt_realloc(s, rt_array_bytes(sizeof(RtStr) + 1, cap, 1));
        s->cap = cap;
    } else {
        /* A copy is sized from the length: growing from the shared string's capacity would
           multiply the capacity on every copy, until allocation fails. */
        Str t = str_alloc(rt_grow(len, need));
        memcpy(t->data, str_ptr(s), (size_t)len);
        t->len = len;
        t->ascii = s ? s->ascii : 1;
        release_str(s);
        s = t;
    }
    *sb = s;
}

static void sb_add(Str *sb, const char *p, int64_t n) {
    if (n == 0) return;
    str_reserve(sb, n);
    Str s = *sb;
    memcpy(s->data + s->len, p, (size_t)n);
    s->len += n;
    s->data[s->len] = 0;
    s->hash = 0;
    s->ascii = -1;
}
static inline void sb_addc(Str *sb, char c) { sb_add(sb, &c, 1); }
static inline void sb_adds(Str *sb, const char *z) { sb_add(sb, z, (int64_t)strlen(z)); }
static inline void sb_addstr(Str *sb, Str s) { sb_add(sb, str_ptr(s), str_bytes(s)); }

/* Failures that bad data can cause (a malformed number, a missing file, an index or key that is
   not there) stop the program with a runtime error, or, under `?` and `??`, become an error value.
   Functions that can fail this way take `Str *err`: NULL means stop the program; otherwise the
   message is stored there and the function returns `ret`. Under `??` nothing reads the message,
   so the caller's slot holds RT_QUIET and a failure replaces it with RT_QUIET_FAILED instead of
   formatting a message. Neither marker is a string: they are only compared. */
static uint64_t rt_quiet_words[2];
#define RT_QUIET ((Str)(void *)&rt_quiet_words[0])
#define RT_QUIET_FAILED ((Str)(void *)&rt_quiet_words[1])
static Str rt_errf(const char *fmt, ...) {
    char b[512];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(b, sizeof b, fmt, ap);
    va_end(ap);
    if (n < 0) n = 0;
    if (n >= (int)sizeof b) n = (int)sizeof b - 1;
    return str_new(b, n);
}
#define RT_FAIL(err, line, ret, ...) \
    do { \
        if (err) { \
            *(err) = *(err) == RT_QUIET || *(err) == RT_QUIET_FAILED ? RT_QUIET_FAILED \
                                                                   : rt_errf(__VA_ARGS__); \
            return ret; \
        } \
        rt_panic(line, __VA_ARGS__); \
    } while (0)

/* `?` in the program body: the error ends the program with exit status 1. */
RT_NORETURN RT_COLD static void rt_fail_main(Str msg, int line) {
    rt_flush();
    rt_where(line);
    fprintf(stderr, ": error: %.*s\n", (int)str_bytes(msg), str_ptr(msg));
    exit(1);
}

static inline int64_t rt_index_e(int64_t i, int64_t n, int line, Str *err) {
    int64_t j = i < 0 ? i + n : i;
    if (RT_UNLIKELY((uint64_t)j >= (uint64_t)n))
        RT_FAIL(err, line, -1, "index %lld out of range (length %lld)", (long long)i, (long long)n);
    return j;
}

static inline int64_t rt_f2i_e(double x, int line, Str *err) {
    if (RT_UNLIKELY(!rt_fits_i64(x)))
        RT_FAIL(err, line, 0, "cannot convert %g to int", x);
    return (int64_t)x;
}

static inline Str str_concat(Str a, Str b) {
    Str r = NULL;
    str_reserve(&r, rt_len_add(str_bytes(a), str_bytes(b)));
    sb_addstr(&r, a);
    sb_addstr(&r, b);
    return r;
}

/* s += t, in place when s is unique. In `s+=s` the bytes to add belong to the string that grows,
   and growing may move or free them: a second reference keeps them until they are copied. */
static inline void str_append(Str *s, Str t) {
    if (RT_UNLIKELY(t == *s)) {
        retain_str(t);
        sb_addstr(s, t);
        release_str(t);
        return;
    }
    sb_addstr(s, t);
}

static bool str_is_ascii(Str s) {
    if (!s) return true;
    if (s->ascii < 0) {
        int32_t a = 1;
        for (int64_t i = 0; i < s->len; i++)
            if ((unsigned char)s->data[i] >= 0x80) {
                a = 0;
                break;
            }
        s->ascii = a;
    }
    return s->ascii == 1;
}

/* Length in code points. */
static int64_t str_len(Str s) {
    if (str_is_ascii(s)) return str_bytes(s);
    int64_t n = 0;
    for (int64_t i = 0; i < s->len; i++) n += ((unsigned char)s->data[i] & 0xC0) != 0x80;
    return n;
}

/* Byte offset of code point `cp` (cp may equal the length). */
static int64_t str_offset(Str s, int64_t cp) {
    if (str_is_ascii(s)) return cp;
    int64_t i = 0;
    while (cp > 0 && i < s->len) {
        i++;
        while (i < s->len && ((unsigned char)s->data[i] & 0xC0) == 0x80) i++;
        cp--;
    }
    return i;
}

static inline int64_t utf8_width(unsigned char c) { return c < 0x80 ? 1 : c < 0xE0 ? 2 : c < 0xF0 ? 3 : 4; }

/* Raw I/O may supply an incomplete final code point. No character operation may
   copy more bytes than are actually left in its string. */
static inline int64_t utf8_bounded_width(unsigned char lead, int64_t remaining) {
    int64_t width = utf8_width(lead);
    return width < remaining ? width : remaining;
}

/* s[i] as a one-character string (owned or immortal). */
static Str str_at_e(Str s, int64_t i, int line, Str *err) {
    int64_t n = str_is_ascii(s) ? str_bytes(s) : str_len(s);
    int64_t j = rt_index_e(i, n, line, err);
    if (j < 0) return NULL;
    if (str_is_ascii(s)) return str_char((unsigned char)str_ptr(s)[j]);
    int64_t off = str_offset(s, j);
    return str_new(s->data + off, utf8_bounded_width((unsigned char)s->data[off], s->len - off));
}
static inline Str str_at(Str s, int64_t i, int line) { return str_at_e(s, i, line, NULL); }

static inline void slice_bounds(int64_t n, bool has_lo, int64_t lo, bool has_hi, int64_t hi, int64_t *a, int64_t *b) {
    lo = has_lo ? (lo < 0 ? lo + n : lo) : 0;
    hi = has_hi ? (hi < 0 ? hi + n : hi) : n;
    lo = lo < 0 ? 0 : lo > n ? n : lo;
    hi = hi < 0 ? 0 : hi > n ? n : hi;
    *a = lo;
    *b = hi < lo ? lo : hi;
}

static Str str_slice(Str s, bool has_lo, int64_t lo, bool has_hi, int64_t hi) {
    int64_t a, b;
    slice_bounds(str_len(s), has_lo, lo, has_hi, hi, &a, &b);
    int64_t x = str_offset(s, a), y = str_offset(s, b);
    if (x == 0 && y == str_bytes(s)) return retain_str(s);
    return str_new(str_ptr(s) + x, y - x);
}

static inline bool str_eq(Str a, Str b) {
    if (a == b) return true;
    int64_t n = str_bytes(a);
    return n == str_bytes(b) && memcmp(str_ptr(a), str_ptr(b), (size_t)n) == 0;
}

static inline int cmp_str(Str a, Str b) {
    int64_t n = str_bytes(a), m = str_bytes(b);
    int c = memcmp(str_ptr(a), str_ptr(b), (size_t)(n < m ? n : m));
    if (c) return c < 0 ? -1 : 1;
    return n < m ? -1 : n > m;
}
static inline bool eq_str(Str a, Str b) { return str_eq(a, b); }

static inline uint64_t hash_str(Str s) {
    if (!s) return 0x51ed270b27a5d0c7ULL;
    if (!s->hash) s->hash = rt_hash_bytes(s->data, s->len) | 1;
    return s->hash;
}

static int64_t str_find_bytes(Str hay, Str needle, int64_t from) {
    int64_t n = str_bytes(hay), m = str_bytes(needle);
    if (m == 0) return from <= n ? from : -1;
    const char *h = str_ptr(hay), *nd = str_ptr(needle);
    for (int64_t i = from; i + m <= n; i++) {
        const char *p = memchr(h + i, nd[0], (size_t)(n - m - i + 1));
        if (!p) return -1;
        i = p - h;
        if (memcmp(p, nd, (size_t)m) == 0) return i;
    }
    return -1;
}

static inline bool str_contains(Str hay, Str needle) { return str_find_bytes(hay, needle, 0) >= 0; }

/* index in code points, or -1 */
static int64_t str_find(Str hay, Str needle) {
    int64_t b = str_find_bytes(hay, needle, 0);
    if (b <= 0 || str_is_ascii(hay)) return b;
    int64_t n = 0;
    for (int64_t i = 0; i < b; i++) n += ((unsigned char)hay->data[i] & 0xC0) != 0x80;
    return n;
}

static int64_t str_count(Str hay, Str needle) {
    int64_t m = str_bytes(needle);
    if (m == 0) return str_len(hay) + 1;
    int64_t c = 0, i = 0;
    while ((i = str_find_bytes(hay, needle, i)) >= 0) {
        c++;
        i += m;
    }
    return c;
}

static Str str_replace(Str s, Str a, Str b) {
    int64_t m = str_bytes(a);
    if (m == 0 || !str_contains(s, a)) return retain_str(s);
    Str r = NULL;
    int64_t i = 0, j;
    while ((j = str_find_bytes(s, a, i)) >= 0) {
        sb_add(&r, s->data + i, j - i);
        sb_addstr(&r, b);
        i = j + m;
    }
    sb_add(&r, s->data + i, s->len - i);
    return r;
}

static Str str_repeat(Str s, int64_t k, int line) {
    if (k <= 0 || !s) return NULL;
    int64_t total;
    if (__builtin_mul_overflow(str_bytes(s), k, &total)) rt_panic(line, "string repetition is too large");
    Str r = NULL;
    str_reserve(&r, total);
    for (int64_t i = 0; i < k; i++) sb_addstr(&r, s);
    return r;
}

static inline bool rt_isspace(unsigned char c) { return c == ' ' || (c >= '\t' && c <= '\r'); }

static Str str_trim(Str s) {
    int64_t a = 0, b = str_bytes(s);
    const char *p = str_ptr(s);
    while (a < b && rt_isspace((unsigned char)p[a])) a++;
    while (b > a && rt_isspace((unsigned char)p[b - 1])) b--;
    if (a == 0 && b == str_bytes(s)) return retain_str(s);
    return str_new(p + a, b - a);
}

static Str str_case(Str s, bool upper) {
    int64_t n = str_bytes(s);
    if (!n) return NULL;
    Str r = str_new(s->data, n);
    for (int64_t i = 0; i < n; i++) {
        char c = r->data[i];
        if (upper && c >= 'a' && c <= 'z') r->data[i] = (char)(c - 32);
        if (!upper && c >= 'A' && c <= 'Z') r->data[i] = (char)(c + 32);
    }
    r->ascii = s->ascii;
    return r;
}

static bool str_starts(Str s, Str p) {
    int64_t n = str_bytes(p);
    return n <= str_bytes(s) && memcmp(str_ptr(s), str_ptr(p), (size_t)n) == 0;
}
static bool str_ends(Str s, Str p) {
    int64_t n = str_bytes(p), m = str_bytes(s);
    return n <= m && memcmp(str_ptr(s) + m - n, str_ptr(p), (size_t)n) == 0;
}

static Str str_rev(Str s) {
    int64_t n = str_bytes(s);
    if (n <= 1) return retain_str(s);
    Str r = str_alloc(n);
    r->len = n;
    r->data[n] = 0;
    int64_t i = 0;
    while (i < n) {
        int64_t w = utf8_bounded_width((unsigned char)s->data[i], n - i);
        memcpy(r->data + n - i - w, s->data + i, (size_t)w);
        i += w;
    }
    return r;
}

typedef bool (*rt_charpred)(unsigned char);
static bool rt_is_digit(unsigned char c) { return c >= '0' && c <= '9'; }
static bool rt_is_alpha(unsigned char c) { return (c | 32) >= 'a' && (c | 32) <= 'z'; }
static bool rt_is_alnum(unsigned char c) { return rt_is_digit(c) || rt_is_alpha(c); }
static bool rt_is_space(unsigned char c) { return rt_isspace(c); }
static bool rt_is_upper(unsigned char c) { return c >= 'A' && c <= 'Z'; }
static bool rt_is_lower(unsigned char c) { return c >= 'a' && c <= 'z'; }
static bool str_all(Str s, rt_charpred f) {
    int64_t n = str_bytes(s);
    if (!n) return false;
    for (int64_t i = 0; i < n; i++)
        if (!f((unsigned char)s->data[i])) return false;
    return true;
}
/* Python semantics: isupper/islower need at least one cased character and no opposite case. */
static bool str_cased(Str s, bool upper) {
    bool any = false;
    for (int64_t i = 0; i < str_bytes(s); i++) {
        unsigned char c = (unsigned char)s->data[i];
        if (upper ? rt_is_lower(c) : rt_is_upper(c)) return false;
        any |= upper ? rt_is_upper(c) : rt_is_lower(c);
    }
    return any;
}

/* A growable array of owned strings, used to return lists of strings to generated code. */
typedef struct {
    Str *p;
    int64_t n, cap;
} RtStrs;
static void strs_push(RtStrs *v, Str s) {
    if (v->n == v->cap) {
        v->cap = rt_grow(v->cap, rt_len_add(v->n, 1));
        v->p = (Str *)rt_realloc(v->p, rt_array_bytes(0, v->cap, sizeof(Str)));
    }
    v->p[v->n++] = s;
}

static RtStrs str_split_ws(Str s) {
    RtStrs v = {0};
    int64_t n = str_bytes(s), i = 0;
    const char *p = str_ptr(s);
    while (i < n) {
        while (i < n && rt_isspace((unsigned char)p[i])) i++;
        int64_t j = i;
        while (j < n && !rt_isspace((unsigned char)p[j])) j++;
        if (j > i) strs_push(&v, j - i == 1 ? str_char((unsigned char)p[i]) : str_new(p + i, j - i));
        i = j;
    }
    return v;
}

static RtStrs str_split_sep(Str s, Str sep, int line) {
    RtStrs v = {0};
    int64_t m = str_bytes(sep);
    if (m == 0) rt_panic(line, "split separator is empty");
    int64_t i = 0, j;
    while ((j = str_find_bytes(s, sep, i)) >= 0) {
        strs_push(&v, str_new(s->data + i, j - i));
        i = j + m;
    }
    strs_push(&v, str_new(str_ptr(s) + i, str_bytes(s) - i));
    return v;
}

static RtStrs str_lines(Str s) {
    RtStrs v = {0};
    int64_t n = str_bytes(s), i = 0;
    const char *p = str_ptr(s);
    while (i < n) {
        const char *nl = memchr(p + i, '\n', (size_t)(n - i));
        int64_t j = nl ? nl - p : n;
        int64_t e = (j > i && p[j - 1] == '\r') ? j - 1 : j;
        strs_push(&v, str_new(p + i, e - i));
        i = j + 1;
    }
    return v;
}

static RtStrs str_words(Str s) {
    RtStrs v = {0};
    int64_t n = str_bytes(s), i = 0;
    const char *p = str_ptr(s);
    while (i < n) {
        while (i < n && !rt_is_alpha((unsigned char)p[i])) i++;
        int64_t j = i;
        while (j < n && rt_is_alpha((unsigned char)p[j])) j++;
        if (j > i) strs_push(&v, str_new(p + i, j - i));
        i = j;
    }
    return v;
}

static RtStrs str_chars(Str s) {
    RtStrs v = {0};
    int64_t n = str_bytes(s), i = 0;
    while (i < n) {
        unsigned char c = (unsigned char)s->data[i];
        int64_t w = utf8_bounded_width(c, n - i);
        strs_push(&v, w == 1 ? str_char(c) : str_new(s->data + i, w));
        i += w;
    }
    return v;
}

static int64_t rt_ord(Str s, int line) {
    if (str_len(s) != 1) rt_panic(line, "ord() needs a string of length 1, got length %lld", (long long)str_len(s));
    const unsigned char *p = (const unsigned char *)s->data;
    int64_t w = utf8_width(p[0]);
    if (w == 1) return p[0];
    int64_t cp = p[0] & (0x7F >> w);
    for (int64_t i = 1; i < w && i < s->len; i++) cp = (cp << 6) | (p[i] & 0x3F);
    return cp;
}

static Str rt_chr(int64_t cp, int line) {
    if (cp < 0 || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF)) rt_panic(line, "chr(%lld) is not a valid code point", (long long)cp);
    if (cp < 0x80) return str_char((unsigned char)cp);
    char b[4];
    int n;
    if (cp < 0x800) {
        b[0] = (char)(0xC0 | (cp >> 6));
        b[1] = (char)(0x80 | (cp & 0x3F));
        n = 2;
    } else if (cp < 0x10000) {
        b[0] = (char)(0xE0 | (cp >> 12));
        b[1] = (char)(0x80 | ((cp >> 6) & 0x3F));
        b[2] = (char)(0x80 | (cp & 0x3F));
        n = 3;
    } else {
        b[0] = (char)(0xF0 | (cp >> 18));
        b[1] = (char)(0x80 | ((cp >> 12) & 0x3F));
        b[2] = (char)(0x80 | ((cp >> 6) & 0x3F));
        b[3] = (char)(0x80 | (cp & 0x3F));
        n = 4;
    }
    return str_new(b, n);
}

/* ------------------------------------------------------------------ function values (v1) */

/* What a function value captured, on the heap: reference counted, and released by the drop
   function of the function that made it. A function value that captured nothing has none. */
typedef struct RtFnEnv {
    int64_t rc;
    void (*drop)(struct RtFnEnv *);
} RtFnEnv;
static inline void rt_fn_retain(RtFnEnv *e) {
    if (e) {
        RT_CHECK_LIVE(e->rc);
        e->rc++;
    }
}
static inline void rt_fn_release(RtFnEnv *e) {
    if (e) {
        RT_CHECK_LIVE(e->rc);
        if (--e->rc == 0) {
            e->drop(e);
            rt_free(e);
        }
    }
}

/* ------------------------------------------------------------------ number <-> text */

static int rt_fmt_u64(char *buf, uint64_t v) {
    char tmp[24];
    int n = 0;
    do {
        tmp[n++] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    for (int i = 0; i < n; i++) buf[i] = tmp[n - 1 - i];
    return n;
}

static int rt_fmt_i64(char *buf, int64_t v) {
    if (v < 0) {
        buf[0] = '-';
        return 1 + rt_fmt_u64(buf + 1, (uint64_t)0 - (uint64_t)v);
    }
    return rt_fmt_u64(buf, (uint64_t)v);
}

static inline bool rt_decimal_matches(const char *s, double x, bool single) {
    return single ? (double)strtof(s, NULL) == x : strtod(s, NULL) == x;
}

/* Increase the positive scientific significand by one unit at this precision.
   's' holds the positive %e spelling of a finite, nonzero IEEE number. */
static void rt_next_decimal(char *s, size_t capacity) {
    char *e = strchr(s, 'e');
    for (char *p = e; p != s; ) {
        --p;
        if (*p == '.') continue;
        if (*p != '9') { ++*p; return; }
        *p = '0';
    }
    int next_exponent = atoi(e + 1) + 1;
    *s = '1';
    snprintf(e, capacity - (size_t)(e - s), "e%+d", next_exponent);
}

/* Python's repr() of a float: the shortest text that round-trips (as an f32 when `single`). */
static int rt_fmt_real(char *out, double x, bool single) {
    if (isnan(x)) return sprintf(out, "nan");
    if (isinf(x)) return sprintf(out, x < 0 ? "-inf" : "inf");
    if (x == 0.0) return sprintf(out, signbit(x) ? "-0.0" : "0.0");
    bool neg = signbit(x);
    x = fabs(x);
    int binary_exponent;
    bool power_of_two = frexp(x, &binary_exponent) == 0.5;
    char buf[40];
    for (int prec = 1; prec <= (single ? 9 : 17); prec++) {
        snprintf(buf, sizeof buf, "%.*e", prec - 1, x);
        if (rt_decimal_matches(buf, x, single)) break;
        /* At an exact power of two the next larger float can be twice as far
           away as the smaller one. The nearest decimal may miss on the narrow
           side while the next decimal of the SAME precision round-trips. */
        if (power_of_two) {
            rt_next_decimal(buf, sizeof buf);
            if (rt_decimal_matches(buf, x, single)) break;
        }
    }
    /* buf = d.ddde[+-]XX ; collect digits and exponent */
    char digits[24];
    int nd = 0;
    const char *p = buf;
    for (; *p && *p != 'e'; p++)
        if (*p != '.') digits[nd++] = *p;
    int exp = atoi(p + 1);
    while (nd > 1 && digits[nd - 1] == '0') nd--;
    int n = 0;
    if (neg) out[n++] = '-';
    if (exp >= -4 && exp < 16) {
        if (exp < 0) {
            out[n++] = '0';
            out[n++] = '.';
            for (int i = 0; i < -exp - 1; i++) out[n++] = '0';
            for (int i = 0; i < nd; i++) out[n++] = digits[i];
        } else {
            for (int i = 0; i <= exp; i++) out[n++] = i < nd ? digits[i] : '0';
            out[n++] = '.';
            if (nd > exp + 1)
                for (int i = exp + 1; i < nd; i++) out[n++] = digits[i];
            else
                out[n++] = '0';
        }
    } else {
        out[n++] = digits[0];
        if (nd > 1) {
            out[n++] = '.';
            for (int i = 1; i < nd; i++) out[n++] = digits[i];
        }
        n += sprintf(out + n, "e%c%02d", exp < 0 ? '-' : '+', exp < 0 ? -exp : exp);
    }
    out[n] = 0;
    return n;
}
static int rt_fmt_float(char *out, double x) { return rt_fmt_real(out, x, false); }

static inline void print_int(int64_t v) {
    char b[24];
    rt_write(b, (size_t)rt_fmt_i64(b, v));
}
static inline void print_float(double v) {
    char b[48];
    rt_write(b, (size_t)rt_fmt_float(b, v));
}
static inline void print_bool(bool v) { v ? rt_write("true", 4) : rt_write("false", 5); }
static inline void print_str(Str s) { rt_write(str_ptr(s), (size_t)str_bytes(s)); }

static inline void str_int(Str *sb, int64_t v) {
    char b[24];
    sb_add(sb, b, rt_fmt_i64(b, v));
}
static inline void str_float(Str *sb, double v) {
    char b[48];
    sb_add(sb, b, rt_fmt_float(b, v));
}
static inline void str_bool(Str *sb, bool v) { sb_adds(sb, v ? "true" : "false"); }
static inline void str_str(Str *sb, Str s) { sb_addstr(sb, s); }
static inline void repr_int(Str *sb, int64_t v) { str_int(sb, v); }
static inline void repr_float(Str *sb, double v) { str_float(sb, v); }
static inline void repr_bool(Str *sb, bool v) { str_bool(sb, v); }
static void repr_str(Str *sb, Str s) {
    const char *p = str_ptr(s);
    int64_t n = str_bytes(s);
    char q = (memchr(p, '\'', (size_t)n) && !memchr(p, '"', (size_t)n)) ? '"' : '\'';
    sb_addc(sb, q);
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)p[i];
        if (c == (unsigned char)q || c == '\\') {
            sb_addc(sb, '\\');
            sb_addc(sb, (char)c);
        } else if (c == '\n') {
            sb_adds(sb, "\\n");
        } else if (c == '\t') {
            sb_adds(sb, "\\t");
        } else if (c == '\r') {
            sb_adds(sb, "\\r");
        } else if (c < 0x20 || c == 0x7f) {
            char b[8];
            snprintf(b, sizeof b, "\\x%02x", c);
            sb_adds(sb, b);
        } else {
            sb_addc(sb, (char)c);
        }
    }
    sb_addc(sb, q);
}

static Str to_str_int(int64_t v) {
    if (v >= 0 && v < 10) return str_char((unsigned char)('0' + v));
    char b[24];
    return str_new(b, rt_fmt_i64(b, v));
}
static Str to_str_float(double v) {
    char b[48];
    return str_new(b, rt_fmt_float(b, v));
}
static inline Str to_str_bool(bool v) { return v ? str_new("true", 4) : str_new("false", 5); }

/* Parse an integer for `what` (int or u64; u64 takes no minus sign), returning its bits. */
static uint64_t rt_parse_bits(Str s, int64_t base, bool u64, const char *what, int line, Str *err) {
    /* a bad base is a bug in the program, not bad data: always a runtime error */
    if (base < 2 || base > 36) rt_panic(line, "%s() base must be between 2 and 36", what);
    const char *p = str_ptr(s);
    int64_t n = str_bytes(s), i = 0;
    while (i < n && rt_isspace((unsigned char)p[i])) i++;
    while (n > i && rt_isspace((unsigned char)p[n - 1])) n--;
    bool neg = false;
    if (i < n && (p[i] == '+' || (p[i] == '-' && !u64))) neg = p[i++] == '-';
    if (i >= n) goto bad;
    uint64_t v = 0, limit = u64 ? UINT64_MAX : neg ? (uint64_t)INT64_MAX + 1 : (uint64_t)INT64_MAX;
    bool any = false;
    for (; i < n; i++) {
        char c = p[i];
        if (c == '_' && any && i + 1 < n && p[i + 1] != '_') continue;
        int d = (c >= '0' && c <= '9') ? c - '0' : (c | 32) >= 'a' && (c | 32) <= 'z' ? (c | 32) - 'a' + 10 : 99;
        if (d >= base) goto bad;
        if (v > (limit - (uint64_t)d) / (uint64_t)base)
            RT_FAIL(err, line, 0, "%s() value is too large: '%.*s'", what, (int)(str_bytes(s) > 60 ? 60 : str_bytes(s)), str_ptr(s));
        v = v * (uint64_t)base + (uint64_t)d;
        any = true;
    }
    return neg ? 0 - v : v;
bad:
    RT_FAIL(err, line, 0, "invalid number for %s(): '%.*s'", what, (int)(str_bytes(s) > 60 ? 60 : str_bytes(s)), str_ptr(s));
}
static int64_t rt_parse_int_base_e(Str s, int64_t base, int line, Str *err) {
    return (int64_t)rt_parse_bits(s, base, false, "int", line, err);
}
/* the same for a fixed-width type, named in the error (`u8()`): the range is checked after */
static int64_t rt_parse_int_as_e(Str s, int64_t base, const char *what, int line, Str *err) {
    return (int64_t)rt_parse_bits(s, base, false, what, line, err);
}
static inline int64_t rt_parse_int_base(Str s, int64_t base, int line) { return rt_parse_int_base_e(s, base, line, NULL); }
static inline int64_t rt_parse_int(Str s, int line) { return rt_parse_int_base_e(s, 10, line, NULL); }

static double rt_parse_float_as_e(Str s, const char *what, int line, Str *err) {
    char buf[128];
    int64_t n = str_bytes(s);
    const char *p = str_ptr(s);
    while (n && rt_isspace((unsigned char)*p)) {
        p++;
        n--;
    }
    while (n && rt_isspace((unsigned char)p[n - 1])) n--;
    if (n == 0 || n >= (int64_t)sizeof buf) goto bad;
    memcpy(buf, p, (size_t)n);
    buf[n] = 0;
    char *end;
    double v = strtod(buf, &end);
    if (*end) goto bad;
    return v;
bad:
    RT_FAIL(err, line, 0, "invalid number for %s(): '%.*s'", what, (int)(str_bytes(s) > 60 ? 60 : str_bytes(s)), str_ptr(s));
}
static inline double rt_parse_float_e(Str s, int line, Str *err) { return rt_parse_float_as_e(s, "float", line, err); }
static inline double rt_parse_float(Str s, int line) { return rt_parse_float_e(s, line, NULL); }

/* ------------------------------------------------------------------ format specs ({x:.2f}) */

typedef struct {
    char fill, align, sign;
    bool zero;
    int width;
    bool comma;
    int prec; /* -1: none */
    char type;
} RtSpec;

static void rt_pad(Str *sb, const char *body, int64_t n, const RtSpec *sp, char default_align, int64_t sign_len) {
    int64_t width = sp->width;
    char align = sp->align ? sp->align : default_align;
    char fill = sp->fill;
    if (sp->zero && !sp->align) {
        align = '=';
        fill = '0';
    }
    int64_t pad = width > n ? width - n : 0;
    if (align == '=') {
        sb_add(sb, body, sign_len);
        for (int64_t i = 0; i < pad; i++) sb_addc(sb, fill);
        sb_add(sb, body + sign_len, n - sign_len);
        return;
    }
    int64_t left = align == '>' ? pad : align == '^' ? pad / 2 : 0;
    for (int64_t i = 0; i < left; i++) sb_addc(sb, fill);
    sb_add(sb, body, n);
    for (int64_t i = 0; i < pad - left; i++) sb_addc(sb, fill);
}

/* Insert thousands separators into the integer part of a digit string. */
static int64_t rt_group(char *dst, const char *digits, int64_t n) {
    int64_t intlen = 0;
    while (intlen < n && digits[intlen] >= '0' && digits[intlen] <= '9') intlen++;
    int64_t o = 0;
    for (int64_t i = 0; i < intlen; i++) {
        if (i && (intlen - i) % 3 == 0) dst[o++] = ',';
        dst[o++] = digits[i];
    }
    for (int64_t i = intlen; i < n; i++) dst[o++] = digits[i];
    return o;
}

static void fmt_float_spec(Str *sb, double v, const RtSpec *sp) {
    /* Maximum fixed result: DBL_MAX_10_EXP + 1 integer digits, a decimal
       point, the precision limit in format.rs, optional percent, and NUL.
       Grouping inserts fewer than one comma per three digits, plus one sign. */
    enum { MAX_PREC = 100, NUM_CAP = DBL_MAX_10_EXP + 1 + 1 + MAX_PREC + 1 + 1 };
    char num[NUM_CAP], body[NUM_CAP + NUM_CAP / 3 + 1];
    char type = sp->type ? sp->type : 'g';
    int prec = sp->prec < 0 ? 6 : sp->prec;
    bool neg = signbit(v) && !isnan(v);
    double a = fabs(v);
    int n;
    if (type == '%') {
        n = snprintf(num, sizeof num, "%.*f", prec, a * 100.0);
    } else if (!sp->type && sp->prec < 0) {
        n = rt_fmt_float(num, a);
    } else {
        char f[8] = {'%', '.', '*', type == 'F' ? 'f' : type, 0};
        n = snprintf(num, sizeof num, f, prec, a);
    }
    /* snprintf reports the size it wanted, not the number it stored. Never use
       a failure or a truncated count as an index, even if formats change. */
    if (RT_UNLIKELY(n < 0 || (size_t)n >= sizeof num - (type == '%')))
        rt_panic(0, "float formatting exceeded its buffer");
    if (type == '%') num[n++] = '%';
    int64_t bl = 0;
    if (neg)
        body[bl++] = '-';
    else if (sp->sign == '+')
        body[bl++] = '+';
    else if (sp->sign == ' ')
        body[bl++] = ' ';
    int64_t sign_len = bl;
    bl += sp->comma ? rt_group(body + bl, num, n) : (memcpy(body + bl, num, (size_t)n), n);
    rt_pad(sb, body, bl, sp, '>', sign_len);
}

/* An integer given as its magnitude and sign, so u64 values above int's range work too. */
static void fmt_mag_spec(Str *sb, uint64_t a, bool neg, const RtSpec *sp) {
    char t = sp->type;
    if (t == 'f' || t == 'F' || t == 'e' || t == 'E' || t == 'g' || t == 'G' || t == '%') {
        fmt_float_spec(sb, neg ? -(double)a : (double)a, sp);
        return;
    }
    char digits[80], body[120];
    int64_t nd = 0;
    int base = t == 'x' || t == 'X' ? 16 : t == 'o' ? 8 : t == 'b' ? 2 : 10;
    const char *alphabet = t == 'X' ? "0123456789ABCDEF" : "0123456789abcdef";
    char tmp[80];
    do {
        tmp[nd++] = alphabet[a % (uint64_t)base];
        a /= (uint64_t)base;
    } while (a);
    for (int64_t i = 0; i < nd; i++) digits[i] = tmp[nd - 1 - i];
    int64_t bl = 0;
    if (neg)
        body[bl++] = '-';
    else if (sp->sign == '+')
        body[bl++] = '+';
    else if (sp->sign == ' ')
        body[bl++] = ' ';
    int64_t sign_len = bl;
    bl += sp->comma ? rt_group(body + bl, digits, nd) : (memcpy(body + bl, digits, (size_t)nd), nd);
    rt_pad(sb, body, bl, sp, '>', sign_len);
}
static void fmt_int_spec(Str *sb, int64_t v, const RtSpec *sp) {
    fmt_mag_spec(sb, v < 0 ? (uint64_t)0 - (uint64_t)v : (uint64_t)v, v < 0, sp);
}
static void fmt_u64_spec(Str *sb, uint64_t v, const RtSpec *sp) { fmt_mag_spec(sb, v, false, sp); }

static void fmt_text_spec(Str *sb, Str s, const RtSpec *sp) {
    /* width and precision count code points; a precision truncates */
    Str cut = NULL;
    if (sp->prec >= 0 && str_len(s) > sp->prec) s = cut = str_slice(s, false, 0, true, sp->prec);
    int64_t n = str_len(s);
    RtSpec p = *sp;
    p.zero = false;
    int64_t pad = sp->width > n ? sp->width - n : 0;
    char align = sp->align ? sp->align : '<';
    int64_t left = align == '>' ? pad : align == '^' ? pad / 2 : 0;
    for (int64_t i = 0; i < left; i++) sb_addc(sb, p.fill);
    sb_addstr(sb, s);
    for (int64_t i = 0; i < pad - left; i++) sb_addc(sb, p.fill);
    release_str(cut);
}

/* ------------------------------------------------------------------ process I/O */

static int rt_argc;
static char **rt_argv;
static Str rt_stdin_cache;
static bool rt_stdin_read;

static Str rt_stdin(void) {
    if (!rt_stdin_read) {
        rt_stdin_read = true;
        Str s = NULL;
        char buf[1 << 16];
        size_t n;
        while ((n = fread(buf, 1, sizeof buf, stdin)) > 0) sb_add(&s, buf, (int64_t)n);
        if (s) s->rc = -1;
        rt_stdin_cache = s;
    }
    return rt_stdin_cache;
}

static Str rt_read_file_e(Str path, int line, Str *err) {
    char p[4096];
    snprintf(p, sizeof p, "%.*s", (int)str_bytes(path), str_ptr(path));
    FILE *f = fopen(p, "rb");
    if (!f) RT_FAIL(err, line, NULL, "cannot open '%s': %s", p, strerror(errno));
    Str s = NULL;
    char buf[1 << 16];
    size_t n;
    errno = 0;
    while ((n = fread(buf, 1, sizeof buf, f)) > 0) sb_add(&s, buf, (int64_t)n);
    int bad = ferror(f), e = errno;
    fclose(f);
    if (bad) {
        release_str(s);
        RT_FAIL(err, line, NULL, "cannot read '%s': %s", p, e ? strerror(e) : "read failed");
    }
    return s;
}
static inline Str rt_read_file(Str path, int line) { return rt_read_file_e(path, line, NULL); }

static bool rt_write_file_e(Str path, Str data, int line, Str *err) {
    char p[4096];
    snprintf(p, sizeof p, "%.*s", (int)str_bytes(path), str_ptr(path));
    FILE *f = fopen(p, "wb");
    if (!f) RT_FAIL(err, line, false, "cannot write '%s': %s", p, strerror(errno));
    size_t n = (size_t)str_bytes(data);
    errno = 0;
    bool ok = fwrite(str_ptr(data), 1, n, f) == n;
    int e = errno;
    if (fclose(f) != 0) {
        ok = false;
        if (!e) e = errno;
    }
    if (!ok) RT_FAIL(err, line, false, "cannot write '%s': %s", p, e ? strerror(e) : "write failed");
    return true;
}
static inline void rt_write_file(Str path, Str data, int line) { (void)rt_write_file_e(path, data, line, NULL); }

RT_NORETURN static void rt_user_panic(Str msg, int line) {
    rt_panic(line, "%.*s", (int)str_bytes(msg), str_ptr(msg));
}

static void rt_init(int argc, char **argv, const char *file) {
    rt_argc = argc;
    rt_argv = argv;
    rt_file = file;
#ifdef _WIN32
    _setmode(_fileno(stdout), _O_BINARY);
    _setmode(_fileno(stdin), _O_BINARY);
#endif
    for (int c = 0; c < 256; c++) {
        char b = (char)c;
        rt_char_strs[c] = str_immortal(&b, 1);
        rt_char_strs[c]->ascii = c < 0x80;
    }
}

/* The program finished normally. */
static void rt_finish(void) {
    rt_flush();
#ifdef THORN_DEBUG_ALLOC
    if (rt_stdin_cache) rt_forever++;
    if (rt_live != rt_forever) {
        fprintf(stderr, "thorn debug: %lld allocation(s) leaked\n", (long long)(rt_live - rt_forever));
        exit(102);
    }
#endif
}

/* ------------------------------------------------------------------ fixed-width numbers (v1) */

/* Each integer type gets int's checked arithmetic at its own width, the wrapping operators, and
   checked conversions from int (_i), u64 (_u) and float (_f, truncating) that report a value that
   does not fit like any other failure: a runtime error, or an error value under `?` and `??`.
   W is the unsigned type the wrapping operators compute in: never narrower than unsigned int, so
   nothing is promoted to a signed int that could overflow. */
#define RT_INT_TYPE(K, CT, W, BITS, SIGNED, LO, HI, RANGE)                                         \
    static inline CT retain_##K(CT x) { return x; }                                                \
    static inline void release_##K(CT x) { (void)x; }                                              \
    static inline bool eq_##K(CT a, CT b) { return a == b; }                                       \
    static inline int cmp_##K(CT a, CT b) { return (a > b) - (a < b); }                            \
    static inline uint64_t hash_##K(CT x) { return hash_int((int64_t)x); }                        \
    static inline int rt_fmtn_##K(char *b, CT v) {                                                  \
        return (SIGNED || BITS < 64) ? rt_fmt_i64(b, (int64_t)v) : rt_fmt_u64(b, (uint64_t)v);     \
    }                                                                                              \
    static inline void print_##K(CT v) {                                                           \
        char b[24];                                                                                \
        rt_write(b, (size_t)rt_fmtn_##K(b, v));                                                     \
    }                                                                                              \
    static inline void str_##K(Str *sb, CT v) {                                                    \
        char b[24];                                                                                \
        sb_add(sb, b, rt_fmtn_##K(b, v));                                                           \
    }                                                                                              \
    static inline void repr_##K(Str *sb, CT v) { str_##K(sb, v); }                                 \
    static inline Str to_str_##K(CT v) {                                                           \
        char b[24];                                                                                \
        return str_new(b, rt_fmtn_##K(b, v));                                                       \
    }                                                                                              \
    static inline CT rt_add_##K(CT a, CT b, int line) {                                            \
        CT r;                                                                                      \
        if (RT_UNLIKELY(__builtin_add_overflow(a, b, &r))) rt_panic(line, #K " overflow in +");    \
        return r;                                                                                  \
    }                                                                                              \
    static inline CT rt_sub_##K(CT a, CT b, int line) {                                            \
        CT r;                                                                                      \
        if (RT_UNLIKELY(__builtin_sub_overflow(a, b, &r))) rt_panic(line, #K " overflow in -");    \
        return r;                                                                                  \
    }                                                                                              \
    static inline CT rt_mul_##K(CT a, CT b, int line) {                                            \
        CT r;                                                                                      \
        if (RT_UNLIKELY(__builtin_mul_overflow(a, b, &r))) rt_panic(line, #K " overflow in *");    \
        return r;                                                                                  \
    }                                                                                              \
    static inline CT rt_floordiv_##K(CT a, CT b, int line) {                                       \
        if (RT_UNLIKELY(b == 0)) rt_panic(line, "division by zero");                              \
        if (!SIGNED) return (CT)(a / b);                                                           \
        int64_t q = rt_floordiv((int64_t)a, (int64_t)b, line);                                     \
        if (RT_UNLIKELY(q > (int64_t)(HI))) rt_panic(line, #K " overflow in //");                  \
        return (CT)q;                                                                              \
    }                                                                                              \
    static inline CT rt_mod_##K(CT a, CT b, int line) {                                            \
        if (RT_UNLIKELY(b == 0)) rt_panic(line, "modulo by zero");                                \
        return SIGNED ? (CT)rt_mod((int64_t)a, (int64_t)b, line) : (CT)(a % b);                    \
    }                                                                                              \
    static CT rt_pow_##K(CT base, CT exp, int line) {                                              \
        if (RT_UNLIKELY(exp < 0)) rt_panic(line, "negative exponent for an integer (use a float base)"); \
        CT r = 1;                                                                                  \
        bool over = false;                                                                         \
        while (exp) {                                                                              \
            if (exp & 1) over |= __builtin_mul_overflow(r, base, &r);                              \
            exp = (CT)(exp >> 1);                                                                  \
            if (exp) over |= __builtin_mul_overflow(base, base, &base);                            \
            if (RT_UNLIKELY(over)) rt_panic(line, #K " overflow in **");                           \
        }                                                                                          \
        return r;                                                                                  \
    }                                                                                              \
    static inline CT rt_neg_##K(CT a, int line) {                                                  \
        if (RT_UNLIKELY(a == (CT)(LO))) rt_panic(line, #K " overflow in negation");                \
        return (CT)-a;                                                                             \
    }                                                                                              \
    static inline CT rt_abs_##K(CT a, int line) { return a < 0 ? rt_neg_##K(a, line) : a; }        \
    static inline void rt_count_##K(int64_t n, int line) {                                         \
        if (RT_UNLIKELY(n < 0 || n >= BITS))                                                       \
            rt_panic(line, "shift count %lld out of range 0..%d", (long long)n, BITS - 1);         \
    }                                                                                              \
    static inline CT rt_shl_##K(CT a, int64_t n, int line) {                                       \
        rt_count_##K(n, line);                                                                     \
        CT r = (CT)((W)a << n);                                                                    \
        if (RT_UNLIKELY((CT)(r >> n) != a)) rt_panic(line, #K " overflow in <<");                  \
        return r;                                                                                  \
    }                                                                                              \
    static inline CT rt_shlw_##K(CT a, int64_t n, int line) {                                      \
        if (RT_UNLIKELY(n < 0)) rt_panic(line, "shift count %lld is negative", (long long)n);      \
        return n >= BITS ? (CT)0 : (CT)((W)a << n);                                                \
    }                                                                                              \
    static inline CT rt_shr_##K(CT a, int64_t n, int line) {                                       \
        rt_count_##K(n, line);                                                                     \
        return (CT)(a >> n);                                                                       \
    }                                                                                              \
    static inline CT rt_wadd_##K(CT a, CT b) { return (CT)((W)a + (W)b); }                         \
    static inline CT rt_wsub_##K(CT a, CT b) { return (CT)((W)a - (W)b); }                         \
    static inline CT rt_wmul_##K(CT a, CT b) { return (CT)((W)a * (W)b); }                         \
    static inline CT rt_##K##_i(int64_t x, int line, Str *err) {                                   \
        if (RT_UNLIKELY(SIGNED ? x < (int64_t)(LO) || x > (int64_t)(HI)                            \
                               : x < 0 || (uint64_t)x > (uint64_t)(HI)))                           \
            RT_FAIL(err, line, 0, "cannot convert %lld to " #K " (" RANGE ")", (long long)x);      \
        return (CT)x;                                                                              \
    }                                                                                              \
    static inline CT rt_##K##_u(uint64_t x, int line, Str *err) {                                  \
        if (RT_UNLIKELY(x > (uint64_t)(HI)))                                                       \
            RT_FAIL(err, line, 0, "cannot convert %llu to " #K " (" RANGE ")", (unsigned long long)x); \
        return (CT)x;                                                                              \
    }                                                                                              \
    static inline CT rt_##K##_f(double x, int line, Str *err) {                                    \
        double t = trunc(x);                                                                       \
        /* both bounds are exact doubles: (double)HI + 1 is a power of two */                     \
        if (RT_UNLIKELY(!(t >= (double)(LO) && t < (double)(HI) + 1.0)))                           \
            RT_FAIL(err, line, 0, "cannot convert %g to " #K " (" RANGE ")", x);                   \
        return (CT)t;                                                                              \
    }

RT_INT_TYPE(i8, int8_t, uint32_t, 8, 1, INT8_MIN, INT8_MAX, "-128 to 127")
RT_INT_TYPE(i16, int16_t, uint32_t, 16, 1, INT16_MIN, INT16_MAX, "-32768 to 32767")
RT_INT_TYPE(i32, int32_t, uint32_t, 32, 1, INT32_MIN, INT32_MAX, "-2147483648 to 2147483647")
RT_INT_TYPE(u8, uint8_t, uint32_t, 8, 0, 0, UINT8_MAX, "0 to 255")
RT_INT_TYPE(u16, uint16_t, uint32_t, 16, 0, 0, UINT16_MAX, "0 to 65535")
RT_INT_TYPE(u32, uint32_t, uint32_t, 32, 0, 0, UINT32_MAX, "0 to 4294967295")
RT_INT_TYPE(u64, uint64_t, uint64_t, 64, 0, 0, UINT64_MAX, "0 to 18446744073709551615")

/* int from u64 and float, for the same conversions */
static inline int64_t rt_int_u(uint64_t x, int line, Str *err) {
    if (RT_UNLIKELY(x > (uint64_t)INT64_MAX))
        RT_FAIL(err, line, 0, "cannot convert %llu to int", (unsigned long long)x);
    return (int64_t)x;
}
static inline int64_t rt_int_f(double x, int line, Str *err) { return rt_f2i_e(trunc(x), line, err); }
static uint64_t rt_parse_u64_e(Str s, int64_t base, int line, Str *err) {
    return rt_parse_bits(s, base, true, "u64", line, err);
}

static inline float retain_f32(float x) { return x; }
static inline void release_f32(float x) { (void)x; }
static inline bool eq_f32(float a, float b) { return a == b; }
static inline int cmp_f32(float a, float b) { return (a > b) - (a < b); }
static inline uint64_t hash_f32(float x) { return hash_float((double)x); }
static inline void print_f32(float v) {
    char b[48];
    rt_write(b, (size_t)rt_fmt_real(b, (double)v, true));
}
static inline void str_f32(Str *sb, float v) {
    char b[48];
    sb_add(sb, b, rt_fmt_real(b, (double)v, true));
}
static inline void repr_f32(Str *sb, float v) { str_f32(sb, v); }
static Str to_str_f32(float v) {
    char b[48];
    return str_new(b, rt_fmt_real(b, (double)v, true));
}
static inline float rt_fdiv_f32(float a, float b, int line) {
    if (RT_UNLIKELY(b == 0.0f)) rt_panic(line, "division by zero");
    return a / b;
}
/* `//` and `%` as for float, rounded to f32 */
static inline float rt_ffloordiv_f32(float a, float b, int line) { return (float)rt_ffloordiv(a, b, line); }
static inline float rt_fmod_f32(float a, float b, int line) { return (float)rt_fmod(a, b, line); }

/* ------------------------------------------------------------------ primitive helpers */

static inline int64_t retain_int(int64_t x) { return x; }
static inline void release_int(int64_t x) { (void)x; }
static inline double retain_float(double x) { return x; }
static inline void release_float(double x) { (void)x; }
static inline bool retain_bool(bool x) { return x; }
static inline void release_bool(bool x) { (void)x; }
static inline bool eq_int(int64_t a, int64_t b) { return a == b; }
static inline bool eq_float(double a, double b) { return a == b; }
static inline bool eq_bool(bool a, bool b) { return a == b; }
static inline int cmp_int(int64_t a, int64_t b) { return (a > b) - (a < b); }
static inline int cmp_float(double a, double b) { return (a > b) - (a < b); }
static inline int cmp_bool(bool a, bool b) { return (int)a - (int)b; }

#endif
