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
#define RT_LIKELY(x) __builtin_expect(!!(x), 1)
#define RT_NORETURN __attribute__((noreturn))
#define RT_COLD __attribute__((cold, noinline))

/* The runtime is used in one of three ways.
   - Pasted whole into a program's C file (no mode macro): every function and global is static.
   - THORN_RT_DECL: a program built against the precompiled runtime. Inline functions are defined
     here; the out-of-line ones (RT_FN) are only declared, and globals (RT_GLOBAL) are extern.
   - THORN_RT_IMPL: the translation unit that defines the out-of-line functions and the globals
     with external linkage, compiled once per C compiler and flags (driver.rs). */
#if defined(THORN_RT_DECL)
/* leaf: an out-of-line runtime function returns to the program only by returning; it never calls
   back into it. So the C compiler knows that a call to one leaves the program's own static
   variables as they were (a loop that may grow a list can keep a divisor in a register). */
#define RT_FN __attribute__((leaf))
#elif defined(THORN_RT_IMPL)
#define RT_FN
#else
#define RT_FN static
#endif
#if defined(THORN_RT_DECL)
#define RT_GLOBAL(decl, ...) extern decl
#elif defined(THORN_RT_IMPL)
#define RT_GLOBAL(decl, ...) decl __VA_ARGS__
#else
#define RT_GLOBAL(decl, ...) static decl __VA_ARGS__
#endif

/* ------------------------------------------------------------------ output buffer and panics */

/* Only a binary containing worker scopes uses this configuration. No
   allocator free lists, debug counters or buffered output cross threads. */
#ifdef THORN_TASKS
#define RT_LOCAL _Thread_local
#define THORN_PLAIN_MALLOC 1
#else
#define RT_LOCAL
#endif
RT_GLOBAL(RT_LOCAL char rt_out[1 << 16], );
RT_GLOBAL(RT_LOCAL size_t rt_out_len, );
RT_GLOBAL(const char *rt_file, = "program");
/* A program of several files (v1 modules): line numbers count through the files in order, and
   `rt_where` turns one back into a file and a line. */
RT_GLOBAL(int rt_nfiles, = 0);
RT_GLOBAL(const char *const *rt_fnames, );
RT_GLOBAL(const int *rt_ffirst, );
#ifdef THORN_RT_DECL
RT_FN void rt_set_files(int n, const char *const *names, const int *first);
RT_FN void rt_where(int line);
RT_FN void rt_flush(void);
RT_FN void rt_write(const char *p, size_t n);
#else
RT_FN void rt_set_files(int n, const char *const *names, const int *first) {
    rt_nfiles = n;
    rt_fnames = names;
    rt_ffirst = first;
}
RT_FN void rt_where(int line) {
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

RT_FN void rt_flush(void) {
    if (rt_out_len) {
        fwrite(rt_out, 1, rt_out_len, stdout);
        rt_out_len = 0;
    }
    fflush(stdout);
}

RT_FN void rt_write(const char *p, size_t n) {
    if (n >= sizeof rt_out) {
        rt_flush();
        fwrite(p, 1, n, stdout);
        return;
    }
    if (rt_out_len + n > sizeof rt_out) rt_flush();
    memcpy(rt_out + rt_out_len, p, n);
    rt_out_len += n;
}
#endif


static inline void rt_putc(char c) {
    if (rt_out_len == sizeof rt_out) rt_flush();
    rt_out[rt_out_len++] = c;
}

/* A worker trap remains process-fatal. Concurrent exit() calls and
   process cleanup handlers are not a safe worker unwind mechanism. */
static inline RT_NORETURN void rt_fatal(int code) {
#ifdef THORN_TASKS
    if (th_task_worker()) {
        fflush(stderr);
        _Exit(code);
    }
#endif
    exit(code);
}
#ifdef THORN_RT_DECL
RT_NORETURN RT_COLD RT_FN void rt_panic(int line, const char *fmt, ...);
RT_NORETURN RT_COLD RT_FN void rt_oom(void);
RT_NORETURN RT_FN void rt_exit(int64_t code);
#else
RT_NORETURN RT_COLD RT_FN void rt_panic(int line, const char *fmt, ...) {
    rt_flush();
    rt_where(line);
    fputs(": runtime error: ", stderr);
    va_list ap;
    va_start(ap, fmt);
    vfprintf(stderr, fmt, ap);
    va_end(ap);
    fputc('\n', stderr);
    rt_fatal(101);
}

RT_NORETURN RT_COLD RT_FN void rt_oom(void) {
    rt_flush();
    fputs("runtime error: out of memory\n", stderr);
    rt_fatal(101);
}

RT_NORETURN RT_FN void rt_exit(int64_t code) {
    rt_flush();
    exit((int)code);
}
#endif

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
RT_GLOBAL(RT_LOCAL int64_t rt_live, );
RT_GLOBAL(RT_LOCAL int64_t rt_forever, );
#ifdef THORN_RT_DECL
RT_NORETURN RT_COLD RT_FN void rt_debug_fail(const char *what);
#else
RT_NORETURN RT_COLD RT_FN void rt_debug_fail(const char *what) {
    rt_flush();
    fprintf(stderr, "thorn debug: %s\n", what);
    rt_fatal(102);
}
#endif
#define RT_CHECK_LIVE(rc) do { if (RT_UNLIKELY((rc) == RT_DEAD)) rt_debug_fail("use of a freed object"); } while (0)
#ifdef THORN_RT_DECL
RT_FN void *rt_debug_alloc(size_t n, bool zero);
#else
RT_FN void *rt_debug_alloc(size_t n, bool zero) {
    size_t total = rt_array_bytes(sizeof(RtHdr) + 8, n, 1);
    RtHdr *h = (RtHdr *)(zero ? calloc(1, total) : malloc(total));
    if (!h) rt_oom();
    h->size = n;
    h->state = 0;
    rt_live++;
    return h + 1;
}
#endif
static inline void *rt_alloc(size_t n) { return rt_debug_alloc(n, false); }
static inline void *rt_calloc(size_t count, size_t size) { return rt_debug_alloc(rt_array_bytes(0, count, size), true); }
#ifdef THORN_RT_DECL
RT_FN void rt_free(void *p);
RT_FN void *rt_realloc(void *p, size_t n);
#else
RT_FN void rt_free(void *p) {
    if (!p) return;
    RtHdr *h = (RtHdr *)p - 1;
    if (h->state == RT_DEAD) rt_debug_fail("double free");
    memset(p, 0xDD, h->size + 8);
    *(int64_t *)p = RT_DEAD;
    h->state = RT_DEAD;
    rt_live--;
}
RT_FN void *rt_realloc(void *p, size_t n) {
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
#endif
#else
#define RT_CHECK_LIVE(rc) ((void)0)
/* Sanitizer builds use malloc for every block, so that their checks see each one. */
#if defined(__SANITIZE_ADDRESS__) || defined(THORN_PLAIN_MALLOC)
#define RT_PLAIN_MALLOC 1
#elif defined(__has_feature)
#if __has_feature(address_sanitizer) || __has_feature(memory_sanitizer)
#define RT_PLAIN_MALLOC 1
#endif
#endif
#ifdef RT_PLAIN_MALLOC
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
#else
/* Small blocks come from size classes: a free list per 16-byte class, refilled from 64 KiB
   chunks, so most allocations and frees take a few instructions instead of malloc's bins.
   Programs are single-threaded; threads will need lists of their own. Every block starts with an
   8-byte header holding its class, or 0 for a block from malloc. A class block that grows past
   RT_GROW_MAX moves to malloc, which can extend it in place: a container that keeps growing
   would otherwise leave a free block behind in every class it passed through. */
#define RT_GRAIN 16
#define RT_SMALL_MAX 512 /* the largest class block, header included */
#define RT_GROW_MAX 128  /* the largest class block a growing block moves into */
RT_GLOBAL(void *rt_free_lists[RT_SMALL_MAX / RT_GRAIN + 1], );
RT_GLOBAL(char *rt_chunk_p, );
RT_GLOBAL(char *rt_chunk_e, );

static inline void rt_push_free(void *p, size_t c) {
    *(void **)p = rt_free_lists[c];
    rt_free_lists[c] = p;
}

#ifdef THORN_RT_DECL
RT_COLD RT_FN void *rt_carve(size_t c);
RT_FN void *rt_big_alloc(size_t n);
#else
RT_COLD RT_FN void *rt_carve(size_t c) {
    size_t bytes = c * RT_GRAIN;
    /* The first allocation has no backing chunk yet. */
    size_t rest = rt_chunk_p ? (size_t)(rt_chunk_e - rt_chunk_p) : 0;
    if (rest < bytes) {
        /* What is left of the chunk becomes a free block of its own size. */
        if (rest >= RT_GRAIN) {
            ((uint64_t *)rt_chunk_p)[0] = rest / RT_GRAIN;
            rt_push_free((uint64_t *)rt_chunk_p + 1, rest / RT_GRAIN);
        }
        size_t size = (size_t)64 << 10;
        rt_chunk_p = (char *)malloc(size);
        if (RT_UNLIKELY(!rt_chunk_p)) rt_oom();
        rt_chunk_e = rt_chunk_p + size;
    }
    uint64_t *b = (uint64_t *)rt_chunk_p;
    rt_chunk_p += bytes;
    b[0] = c;
    return b + 1;
}

RT_FN void *rt_big_alloc(size_t n) {
    if (RT_UNLIKELY(n > SIZE_MAX - 8)) rt_oom();
    uint64_t *b = (uint64_t *)malloc(n + 8);
    if (RT_UNLIKELY(!b)) rt_oom();
    b[0] = 0;
    return b + 1;
}
#endif

static inline void *rt_alloc(size_t n) {
    if (RT_LIKELY(n <= RT_SMALL_MAX - 8)) {
        size_t c = (n + 8 + RT_GRAIN - 1) / RT_GRAIN;
        void *p = rt_free_lists[c];
        if (RT_LIKELY(p != NULL)) {
            rt_free_lists[c] = *(void **)p;
            return p;
        }
        return rt_carve(c);
    }
    return rt_big_alloc(n);
}

static inline void rt_free(void *p) {
    if (!p) return;
    uint64_t c = ((uint64_t *)p)[-1];
    if (RT_LIKELY(c != 0)) rt_push_free(p, c);
    else free((uint64_t *)p - 1);
}

static inline void *rt_calloc(size_t count, size_t size) {
    size_t n;
    if (RT_UNLIKELY(__builtin_mul_overflow(count, size, &n))) rt_oom();
    if (n <= RT_SMALL_MAX - 8) {
        void *p = rt_alloc(n);
        memset(p, 0, n);
        return p;
    }
    if (RT_UNLIKELY(n > SIZE_MAX - 8)) rt_oom();
    /* calloc can hand over pages the system already zeroed, where memset would touch them all. */
    uint64_t *b = (uint64_t *)calloc(1, n + 8);
    if (RT_UNLIKELY(!b)) rt_oom();
    return b + 1;
}

#ifdef THORN_RT_DECL
RT_FN void *rt_realloc(void *p, size_t n);
#else
RT_FN void *rt_realloc(void *p, size_t n) {
    if (!p) return rt_alloc(n);
    uint64_t c = ((uint64_t *)p)[-1];
    if (c != 0) {
        size_t have = c * RT_GRAIN - 8;
        if (n <= have) return p;
        void *q = n <= RT_GROW_MAX - 8 ? rt_alloc(n) : rt_big_alloc(n);
        memcpy(q, p, have);
        rt_free(p);
        return q;
    }
    if (RT_UNLIKELY(n > SIZE_MAX - 8)) rt_oom();
    uint64_t *b = (uint64_t *)realloc((uint64_t *)p - 1, n + 8);
    if (RT_UNLIKELY(!b)) rt_oom();
    return b + 1;
}
#endif
#endif
#endif

/* Tables: the storage of a local `[int]` list that the compiler keeps narrow (codegen/narrow.rs).
   On Linux a table of 2 MiB or more starts on a 2 MiB boundary, so transparent huge pages can
   back it: far fewer page faults and TLB misses for a big table read at random (Collatz). */
#ifdef THORN_RT_DECL
RT_FN void *rt_table_alloc(size_t bytes);
RT_FN void rt_table_free(void *p);
RT_FN void *rt_table_realloc(void *p, size_t bytes);
#else
RT_FN void *rt_table_alloc(size_t bytes) {
    if (!bytes) return NULL;
#if defined(__linux__) && !defined(THORN_DEBUG_ALLOC)
    void *p;
    if (bytes >= ((size_t)2 << 20)) {
        if (posix_memalign(&p, (size_t)2 << 20, bytes)) rt_oom();
    } else if (!(p = malloc(bytes))) {
        rt_oom();
    }
    return p;
#else
    return rt_alloc(bytes);
#endif
}
RT_FN void rt_table_free(void *p) {
#if defined(__linux__) && !defined(THORN_DEBUG_ALLOC)
    free(p);
#else
    rt_free(p);
#endif
}
RT_FN void *rt_table_realloc(void *p, size_t bytes) {
#if defined(__linux__) && !defined(THORN_DEBUG_ALLOC)
    void *q = realloc(p, bytes);
    if (RT_UNLIKELY(!q)) rt_oom();
    return q;
#else
    return rt_realloc(p, bytes);
#endif
}
#endif

static inline int64_t rt_grow(int64_t cap, int64_t need) {
    int64_t c = 4;
    /* If speculative growth doesn't fit, request only the size actually needed. */
    if (cap >= 4 && __builtin_add_overflow(cap, cap / 2, &c)) return need;
    return c < need ? need : c;
}

/* ------------------------------------------------------------------ checked integer arithmetic */

/* With a constant operand (`i+1`, `3*x`), `+` and `*` check overflow as a range test on the other
   operand before plain arithmetic. The result and the check are the same as the overflow
   builtins', but the C compiler can still see what the arithmetic does to known bits and
   ranges, which it cannot through the builtins: after `x=3*x+1` with x odd, it knows x is even
   (Collatz, 10% faster). */
static inline int64_t rt_add(int64_t a, int64_t b, int line) {
    if (__builtin_constant_p(a) && !__builtin_constant_p(b)) {
        int64_t t = a;
        a = b;
        b = t;
    }
    if (__builtin_constant_p(b)) {
        if (RT_UNLIKELY(b >= 0 ? a > INT64_MAX - b : a < INT64_MIN - b)) rt_panic(line, "integer overflow in +");
        return a + b;
    }
    int64_t r;
    if (RT_UNLIKELY(__builtin_add_overflow(a, b, &r))) rt_panic(line, "integer overflow in +");
    return r;
}
/* Not for `-`: with `r-1` and `r+2` both visible, GCC relates the bounds of a 3x3 neighbour
   loop (Life) and reshapes it with a spilled counter, 18% slower. */
static inline int64_t rt_sub(int64_t a, int64_t b, int line) {
    int64_t r;
    if (RT_UNLIKELY(__builtin_sub_overflow(a, b, &r))) rt_panic(line, "integer overflow in -");
    return r;
}
static inline int64_t rt_mul(int64_t a, int64_t b, int line) {
    if (__builtin_constant_p(a) && !__builtin_constant_p(b)) {
        int64_t t = a;
        a = b;
        b = t;
    }
    if (__builtin_constant_p(b)) {
        bool over = b > 1    ? a > INT64_MAX / b || a < INT64_MIN / b
                    : b < -1 ? a < INT64_MAX / b || a > INT64_MIN / b
                    : b == -1 ? a == INT64_MIN
                              : false;
        if (RT_UNLIKELY(over)) rt_panic(line, "integer overflow in *");
        return b == -1 ? -a : a * b;
    }
    int64_t r;
    if (RT_UNLIKELY(__builtin_mul_overflow(a, b, &r))) rt_panic(line, "integer overflow in *");
    return r;
}
/* Guarded loops (codegen/guarded.rs): whether i + k + w, computed without overflow, lies in
   [0, n); and the same for i + k - w. */
static inline bool rt_gin(int64_t i, int64_t k, int64_t w, int64_t n) {
    int64_t r;
    return !__builtin_add_overflow(i, k, &r) && !__builtin_add_overflow(r, w, &r) && r >= 0 && r < n;
}
static inline bool rt_gin_sub(int64_t i, int64_t k, int64_t w, int64_t n) {
    int64_t r;
    return !__builtin_add_overflow(i, k, &r) && !__builtin_sub_overflow(r, w, &r) && r >= 0 && r < n;
}
static inline int64_t rt_neg(int64_t a, int line) {
    if (RT_UNLIKELY(a == INT64_MIN)) rt_panic(line, "integer overflow in negation");
    return -a;
}
static inline int64_t rt_abs(int64_t a, int line) { return a < 0 ? rt_neg(a, line) : a; }
/* `//` and `%` divide by the same d (b, or 1 for b == -1, where `//` negates instead, so that
   INT64_MIN % -1 cannot trap): `n%b` and a later `n//b` can then share one division. */
static inline int64_t rt_floordiv(int64_t a, int64_t b, int line) {
    if (RT_UNLIKELY(b == 0)) rt_panic(line, "division by zero");
    if (RT_UNLIKELY(a == INT64_MIN && b == -1)) rt_panic(line, "integer overflow in //");
    int64_t d = b + 2 * (int64_t)(b == -1); /* 1 for b == -1, else b; no branch, so GCC sees one value */
    int64_t q = a / d, r = a % d;
    if (b == -1) q = -q;
    if (r != 0 && ((r < 0) != (b < 0))) q--;
    return q;
}
static inline int64_t rt_mod(int64_t a, int64_t b, int line) {
    if (RT_UNLIKELY(b == 0)) rt_panic(line, "modulo by zero");
    int64_t d = b + 2 * (int64_t)(b == -1); /* 1 for b == -1, else b; no branch, so GCC sees one value */
    int64_t r = a % d;
    if (r != 0 && ((r < 0) != (b < 0))) r += b;
    return r;
}
#ifdef THORN_RT_DECL
RT_FN int64_t rt_pow(int64_t base, int64_t exp, int line);
#else
RT_FN int64_t rt_pow(int64_t base, int64_t exp, int line) {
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
#endif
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

/* A narrow list: 32-bit values until one does not fit, then 64-bit. Only the function that owns
   it sees it, through these functions, so no other code depends on the representation. */
typedef struct {
    int64_t len;
    void *data;
    bool wide;
} RtNarrow;

static inline bool rt_fits_i32(int64_t v) { return v >= INT32_MIN && v <= INT32_MAX; }

/* `l=[c]*n`. The old storage is released after the new one is made, as for a list. */
#ifdef THORN_RT_DECL
RT_FN void rt_narrow_new(RtNarrow *l, int64_t c, int64_t n);
#else
RT_FN void rt_narrow_new(RtNarrow *l, int64_t c, int64_t n) {
    if (n < 0) n = 0;
    bool wide = !rt_fits_i32(c);
    void *d = rt_table_alloc(rt_array_bytes(0, (uint64_t)n, wide ? 8 : 4));
    if (wide) {
        for (int64_t j = 0; j < n; j++) ((int64_t *)d)[j] = c;
    } else if (c == 0) {
        if (n) memset(d, 0, (size_t)n * 4);
    } else {
        for (int64_t j = 0; j < n; j++) ((int32_t *)d)[j] = (int32_t)c;
    }
    rt_table_free(l->data);
    l->data = d;
    l->len = n;
    l->wide = wide;
}
#endif

static inline void rt_narrow_free(RtNarrow *l) {
    rt_table_free(l->data);
    l->data = NULL;
    l->len = 0;
}

/* Every value to 64 bits, in place from the end: element j moves from bytes [4j, 4j+4) to
   [8j, 8j+8), which hold only elements already moved. memcpy keeps the C compiler from
   reordering the two views of the same bytes. */
#ifdef THORN_RT_DECL
RT_COLD RT_FN void rt_narrow_widen(RtNarrow *l);
#else
RT_COLD RT_FN void rt_narrow_widen(RtNarrow *l) {
    int64_t n = l->len;
    char *d = (char *)rt_table_realloc(l->data, rt_array_bytes(0, (uint64_t)n, 8));
    for (int64_t j = n - 1; j >= 0; j--) {
        int32_t v;
        memcpy(&v, d + 4 * j, 4);
        int64_t w = v;
        memcpy(d + 8 * j, &w, 8);
    }
    l->data = d;
    l->wide = true;
}
#endif

static inline int64_t rt_narrow_get(const RtNarrow *l, int64_t i, int line) {
    int64_t j = rt_index(i, l->len, line);
    return l->wide ? ((const int64_t *)l->data)[j] : ((const int32_t *)l->data)[j];
}

static inline void rt_narrow_set(RtNarrow *l, int64_t i, int64_t v, int line) {
    int64_t j = rt_index(i, l->len, line);
    if (!l->wide) {
        if (__builtin_expect(rt_fits_i32(v), 1)) {
            ((int32_t *)l->data)[j] = (int32_t)v;
            return;
        }
        rt_narrow_widen(l);
    }
    ((int64_t *)l->data)[j] = v;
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
/* Fixed-size loads, so that GCC never calls memcpy for a short key. */
static inline uint64_t rt_r8(const char *p) {
    uint64_t v;
    memcpy(&v, p, 8);
    /* Byte scans count trailing zeros and comparisons reverse this word.
       Both require p[0] in the least-significant byte. */
#if defined(__BYTE_ORDER__) && __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
    return __builtin_bswap64(v);
#else
    return v;
#endif
}
static inline uint64_t rt_r4(const char *p) {
    uint32_t v;
    memcpy(&v, p, 4);
    return v;
}
/* The low and high halves of a 64x64-bit product, folded: one multiply that mixes every bit. */
static inline uint64_t rt_mum(uint64_t a, uint64_t b) {
#ifdef __SIZEOF_INT128__
    unsigned __int128 r = (unsigned __int128)a * b;
    return (uint64_t)r ^ (uint64_t)(r >> 64);
#else
    uint64_t ha = a >> 32, la = (uint32_t)a, hb = b >> 32, lb = (uint32_t)b;
    uint64_t rh = ha * hb, rm0 = ha * lb, rm1 = hb * la, rl = la * lb, t = rl + (rm0 << 32);
    uint64_t c = t < rl, lo = t + (rm1 << 32);
    c += lo < t;
    return lo ^ (rh + (rm0 >> 32) + (rm1 >> 32) + c);
#endif
}
/* wyhash's structure: up to 16 bytes are read with at most four fixed-size loads, longer keys
   16 bytes per multiply. Only the layout of hash tables depends on it; iteration follows the order
   of insertion. */
static uint64_t rt_hash_bytes(const char *p, int64_t n) {
    const uint64_t s0 = 0xa0761d6478bd642fULL, s1 = 0xe7037ed1a0b428dbULL;
    uint64_t a, b, seed = 0x243f6a8885a308d3ULL;
    if (RT_LIKELY(n <= 16)) {
        if (n >= 4) {
            int64_t d = (n >> 3) << 2;
            a = (rt_r4(p) << 32) | rt_r4(p + d);
            b = (rt_r4(p + n - 4) << 32) | rt_r4(p + n - 4 - d);
        } else if (n > 0) {
            a = ((uint64_t)(unsigned char)p[0] << 16) | ((uint64_t)(unsigned char)p[n >> 1] << 8) |
                (unsigned char)p[n - 1];
            b = 0;
        } else {
            a = b = 0;
        }
    } else {
        int64_t i = n;
        while (i > 16) {
            seed = rt_mum(rt_r8(p) ^ s1, rt_r8(p + 8) ^ seed);
            p += 16;
            i -= 16;
        }
        a = rt_r8(p + i - 16);
        b = rt_r8(p + i - 8);
    }
    return rt_mum(s1 ^ (uint64_t)n, rt_mum(a ^ s1, b ^ seed ^ s0));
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

#ifdef THORN_RT_DECL
RT_FN Str str_alloc(int64_t cap);
#else
RT_FN Str str_alloc(int64_t cap) {
    Str s = (Str)rt_alloc(rt_array_bytes(sizeof(RtStr) + 1, cap, 1));
    s->rc = 1;
    s->len = 0;
    s->cap = cap;
    s->hash = 0;
    s->ascii = -1;
    s->data[0] = 0;
    return s;
}
#endif

/* memmove for the short strings most programs make, without a call: all reads come before any
   write, so the regions may overlap. */
static inline void rt_copy(char *d, const char *s, int64_t n) {
    if (n <= 16) {
        if (n >= 8) {
            uint64_t a, b;
            memcpy(&a, s, 8);
            memcpy(&b, s + n - 8, 8);
            memcpy(d, &a, 8);
            memcpy(d + n - 8, &b, 8);
        } else if (n >= 4) {
            uint32_t a, b;
            memcpy(&a, s, 4);
            memcpy(&b, s + n - 4, 4);
            memcpy(d, &a, 4);
            memcpy(d + n - 4, &b, 4);
        } else if (n > 0) {
            char a = s[0], b = s[n / 2], c = s[n - 1];
            d[0] = a;
            d[n / 2] = b;
            d[n - 1] = c;
        }
        return;
    }
    memmove(d, s, (size_t)n);
}

#ifdef THORN_RT_DECL
RT_FN Str str_new(const char *p, int64_t n);
RT_FN Str str_immortal(const char *p, int64_t n);
#else
RT_FN Str str_new(const char *p, int64_t n) {
    if (n == 0) return NULL;
    Str s = str_alloc(n);
    rt_copy(s->data, p, n);
    s->data[n] = 0;
    s->len = n;
    return s;
}

RT_FN Str str_immortal(const char *p, int64_t n) {
    Str s = str_new(p, n);
#ifdef THORN_TASKS
    /* The only shared runtime values are immortal. Finish their normally
       lazy caches before any thread starts, so even these are read-only. */
    if (s) {
        s->hash = rt_hash_bytes(s->data, n) | 1;
        s->ascii = 1;
        for (int64_t i = 0; i < n; ++i) {
            if ((unsigned char)p[i] >= 128) { s->ascii = 0; break; }
        }
    }
#endif
    if (s) s->rc = -1;
#ifdef THORN_DEBUG_ALLOC
    if (s) rt_forever++;
#endif
    return s;
}
#endif

RT_GLOBAL(Str rt_char_strs[256], );

static inline Str str_char(unsigned char c) { return rt_char_strs[c]; }

/* Make *sb unique with room for `extra` more bytes, for in-place appends. */
#ifdef THORN_RT_DECL
RT_FN void str_reserve_more(Str *sb, int64_t extra);
#else
RT_FN void str_reserve_more(Str *sb, int64_t extra) {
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
#endif

static inline void str_reserve(Str *sb, int64_t extra) {
    Str s = *sb;
    if (RT_LIKELY(s && s->rc == 1 && extra >= 0 && s->cap - s->len >= extra)) return;
    str_reserve_more(sb, extra);
}

/* Out of line: inlined, it changed register allocation in hot loops that only end with output
   (Life 9.7 -> 11.9 ms). */
/* static in every mode: small, and called per character or piece, so worth inlining */
static __attribute__((noinline)) void sb_add(Str *sb, const char *p, int64_t n) {
    if (n == 0) return;
    str_reserve(sb, n);
    Str s = *sb;
    rt_copy(s->data + s->len, p, n);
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
RT_GLOBAL(uint64_t rt_quiet_words[2], );
#define RT_QUIET ((Str)(void *)&rt_quiet_words[0])
#define RT_QUIET_FAILED ((Str)(void *)&rt_quiet_words[1])
#ifdef THORN_RT_DECL
RT_FN Str rt_errf(const char *fmt, ...);
#else
RT_FN Str rt_errf(const char *fmt, ...) {
    char b[512];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(b, sizeof b, fmt, ap);
    va_end(ap);
    if (n < 0) n = 0;
    if (n >= (int)sizeof b) n = (int)sizeof b - 1;
    return str_new(b, n);
}
#endif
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
#ifdef THORN_RT_DECL
RT_NORETURN RT_COLD RT_FN void rt_fail_main(Str msg, int line);
#else
RT_NORETURN RT_COLD RT_FN void rt_fail_main(Str msg, int line) {
    rt_flush();
    rt_where(line);
    fprintf(stderr, ": error: %.*s\n", (int)str_bytes(msg), str_ptr(msg));
    exit(1);
}
#endif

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

/* s = t + s, in place when s is unique. The caller ensures t is not s. */
#ifdef THORN_RT_DECL
RT_FN void str_prepend(Str *s, Str t);
#else
RT_FN void str_prepend(Str *s, Str t) {
    int64_t m = str_bytes(t);
    if (!m) return;
    Str d = *s;
    if (!d || d->rc != 1) {
        *s = str_concat(t, d);
        release_str(d);
        return;
    }
    int64_t n = d->len;
    int32_t ascii = d->ascii == 1 && t->ascii == 1 ? 1 : -1;
    str_reserve(s, m);
    d = *s;
    rt_copy(d->data + m, d->data, n + 1);
    rt_copy(d->data, t->data, m);
    d->len = n + m;
    d->hash = 0;
    d->ascii = ascii;
}
#endif

/* s = "": keep the buffer when nothing else holds the string, for the appends that follow. */
static inline void str_clear(Str *s) {
    Str d = *s;
    if (d && d->rc == 1) {
        d->len = 0;
        d->data[0] = 0;
        d->hash = 0;
        d->ascii = 1;
        return;
    }
    *s = NULL;
    release_str(d);
}

/* s += t, in place when s is unique. In `s+=s` the bytes to add belong to the string that grows,
   and growing may move or free them: a second reference keeps them until they are copied. */
/* s += t keeps a known ASCII flag: the result is ASCII when both parts are. */
static inline void str_append(Str *s, Str t) {
    int64_t n = str_bytes(t);
    if (!n) return;
    Str d = *s;
    int32_t ascii = (!d || !d->len || d->ascii == 1) && t->ascii == 1 ? 1 : -1;
    if (RT_UNLIKELY(t == d)) {
        retain_str(t);
        sb_add(s, t->data, n);
        release_str(t);
    } else {
        sb_add(s, t->data, n);
    }
    (*s)->ascii = ascii;
}

/* Whether the bytes are all ASCII: eight at a time, 64 between exits. */
#ifdef THORN_RT_DECL
RT_FN bool rt_bytes_ascii(const char *p, int64_t n);
RT_FN bool str_is_ascii(Str s);
RT_FN int64_t str_len(Str s);
#else
RT_FN bool rt_bytes_ascii(const char *p, int64_t n) {
    uint64_t any = 0;
    while (n >= 64) {
        for (int k = 0; k < 8; k++) {
            uint64_t w;
            memcpy(&w, p + 8 * k, 8);
            any |= w;
        }
        if (any & 0x8080808080808080ULL) return false;
        p += 64;
        n -= 64;
    }
    while (n >= 8) {
        uint64_t w;
        memcpy(&w, p, 8);
        any |= w;
        p += 8;
        n -= 8;
    }
    while (n > 0) {
        any |= (unsigned char)*p++;
        n--;
    }
    return !(any & 0x8080808080808080ULL);
}

RT_FN bool str_is_ascii(Str s) {
    if (!s) return true;
    if (s->ascii < 0) s->ascii = rt_bytes_ascii(s->data, s->len);
    return s->ascii == 1;
}

/* Length in code points. */
RT_FN int64_t str_len(Str s) {
    if (str_is_ascii(s)) return str_bytes(s);
    int64_t n = 0;
    for (int64_t i = 0; i < s->len; i++) n += ((unsigned char)s->data[i] & 0xC0) != 0x80;
    return n;
}
#endif

/* `s.len` in a program: the length of a string already known to be ASCII without a call. (The
   runtime's own callers keep str_len out of line: inlining it there changed register allocation
   in unrelated hot loops, 18% on Life.) */
static inline int64_t rt_str_len(Str s) { return s && s->ascii == 1 ? s->len : str_len(s); }

/* Byte offset of code point `cp` (cp may equal the length). */
#ifdef THORN_RT_DECL
RT_FN int64_t str_offset(Str s, int64_t cp);
#else
RT_FN int64_t str_offset(Str s, int64_t cp) {
    if (str_is_ascii(s)) return cp;
    int64_t i = 0;
    while (cp > 0 && i < s->len) {
        i++;
        while (i < s->len && ((unsigned char)s->data[i] & 0xC0) == 0x80) i++;
        cp--;
    }
    return i;
}
#endif

static inline int64_t utf8_width(unsigned char c) { return c < 0x80 ? 1 : c < 0xE0 ? 2 : c < 0xF0 ? 3 : 4; }

/* Raw I/O may supply an incomplete final code point. No character operation may
   copy more bytes than are actually left in its string. */
static inline int64_t utf8_bounded_width(unsigned char lead, int64_t remaining) {
    int64_t width = utf8_width(lead);
    return width < remaining ? width : remaining;
}

/* s[i] as a one-character string (owned or immortal). */
#ifdef THORN_RT_DECL
RT_FN Str str_at_e(Str s, int64_t i, int line, Str *err);
#else
RT_FN Str str_at_e(Str s, int64_t i, int line, Str *err) {
    int64_t n = str_is_ascii(s) ? str_bytes(s) : str_len(s);
    int64_t j = rt_index_e(i, n, line, err);
    if (j < 0) return NULL;
    if (str_is_ascii(s)) return str_char((unsigned char)str_ptr(s)[j]);
    int64_t off = str_offset(s, j);
    return str_new(s->data + off, utf8_bounded_width((unsigned char)s->data[off], s->len - off));
}
#endif
static inline Str str_at(Str s, int64_t i, int line) {
    if (s && s->ascii == 1) return str_char((unsigned char)s->data[rt_index(i, s->len, line)]);
    return str_at_e(s, i, line, NULL);
}

static inline void slice_bounds(int64_t n, bool has_lo, int64_t lo, bool has_hi, int64_t hi, int64_t *a, int64_t *b) {
    lo = has_lo ? (lo < 0 ? lo + n : lo) : 0;
    hi = has_hi ? (hi < 0 ? hi + n : hi) : n;
    lo = lo < 0 ? 0 : lo > n ? n : lo;
    hi = hi < 0 ? 0 : hi > n ? n : hi;
    *a = lo;
    *b = hi < lo ? lo : hi;
}

#ifdef THORN_RT_DECL
RT_FN Str str_slice(Str s, bool has_lo, int64_t lo, bool has_hi, int64_t hi);
#else
RT_FN Str str_slice(Str s, bool has_lo, int64_t lo, bool has_hi, int64_t hi) {
    int64_t a, b;
    slice_bounds(str_len(s), has_lo, lo, has_hi, hi, &a, &b);
    int64_t x = str_offset(s, a), y = str_offset(s, b);
    if (x == 0 && y == str_bytes(s)) return retain_str(s);
    return str_new(str_ptr(s) + x, y - x);
}
#endif

/* Equal bytes; up to 16 bytes compared with overlapping fixed-size loads instead of a memcmp call.
   No load reads outside [p, p+n) or [q, q+n). */
static inline bool rt_bytes_eq(const char *p, const char *q, int64_t n) {
    if (n >= 8) {
        if (n > 16) return memcmp(p, q, (size_t)n) == 0;
        return (rt_r8(p) ^ rt_r8(q)) == 0 && (rt_r8(p + n - 8) ^ rt_r8(q + n - 8)) == 0;
    }
    if (n >= 4) return rt_r4(p) == rt_r4(q) && rt_r4(p + n - 4) == rt_r4(q + n - 4);
    for (int64_t i = 0; i < n; i++)
        if (p[i] != q[i]) return false;
    return true;
}
/* s == a one-byte ASCII literal, `b` */
static inline bool rt_str_is_byte(Str s, unsigned char b) { return s && s->len == 1 && (unsigned char)s->data[0] == b; }

static inline bool str_eq(Str a, Str b) {
    if (a == b) return true;
    int64_t n = str_bytes(a);
    return n == str_bytes(b) && rt_bytes_eq(str_ptr(a), str_ptr(b), n);
}

/* Byte order: the first eight bytes are compared as one big-endian word, as is the last word of a
   common prefix up to 16 bytes long; longer prefixes go to memcmp. */
static inline int cmp_str(Str a, Str b) {
    int64_t n = str_bytes(a), m = str_bytes(b), k = n < m ? n : m;
    const char *p = str_ptr(a), *q = str_ptr(b);
    if (k >= 8) {
        uint64_t x = rt_r8(p), y = rt_r8(q);
        if (x == y && k > 8) {
            if (k > 16) {
                int c = memcmp(p + 8, q + 8, (size_t)(k - 8));
                if (c) return c < 0 ? -1 : 1;
            } else {
                x = rt_r8(p + k - 8);
                y = rt_r8(q + k - 8);
            }
        }
        if (x != y) {
            x = __builtin_bswap64(x);
            y = __builtin_bswap64(y);
            return x < y ? -1 : 1;
        }
    } else {
        for (int64_t i = 0; i < k; i++)
            if (p[i] != q[i]) return (unsigned char)p[i] < (unsigned char)q[i] ? -1 : 1;
    }
    return n < m ? -1 : n > m;
}
static inline bool eq_str(Str a, Str b) { return str_eq(a, b); }

static inline uint64_t hash_str(Str s) {
    /* Every empty string hashes alike: most are NULL, but some operations (`a+a` on empty
       strings, an interpolation of empty pieces) leave an allocated string of no bytes. */
    if (!s || !s->len) return 0x51ed270b27a5d0c7ULL;
    if (!s->hash) s->hash = rt_hash_bytes(s->data, s->len) | 1;
    return s->hash;
}

/* The first `c` in h[from..n), or -1. A short range is scanned inline: a call to memchr costs
   more than the scan for the few bytes of a typical `c in "([{"`. */
/* The first c in h[from..n), or -1. The first 64 bytes are tested eight at a time (the lowest byte
   the zero-byte test flags is a real match), the rest by memchr. No load reads past h[n-1]. */
static inline int64_t rt_find_byte(const char *h, int64_t from, int64_t n, char c) {
    const uint64_t ones = 0x0101010101010101ULL, pat = ones * (unsigned char)c;
    int64_t i = from, stop = from + 64 < n ? from + 64 : n;
    for (; i + 8 <= stop; i += 8) {
        uint64_t w = rt_r8(h + i) ^ pat;
        uint64_t m = (w - ones) & ~w & 0x8080808080808080ULL;
        if (m) return i + (__builtin_ctzll(m) >> 3);
    }
    if (i + 8 <= n) {
        const char *p = (const char *)memchr(h + i, c, (size_t)(n - i));
        return p ? p - h : -1;
    }
    for (; i < n; i++)
        if (h[i] == c) return i;
    return -1;
}

#ifdef THORN_RT_DECL
RT_FN int64_t str_find_bytes(Str hay, Str needle, int64_t from);
#else
RT_FN int64_t str_find_bytes(Str hay, Str needle, int64_t from) {
    int64_t n = str_bytes(hay), m = str_bytes(needle);
    if (m == 0) return from <= n ? from : -1;
    const char *h = str_ptr(hay), *nd = str_ptr(needle);
    if (m == 1) return from < n ? rt_find_byte(h, from, n, nd[0]) : -1;
    for (int64_t i = from; i + m <= n; i++) {
        const char *p = memchr(h + i, nd[0], (size_t)(n - m - i + 1));
        if (!p) return -1;
        i = p - h;
        if (memcmp(p, nd, (size_t)m) == 0) return i;
    }
    return -1;
}
#endif

static inline bool str_contains(Str hay, Str needle) {
    if (needle && needle->len == 1) return rt_find_byte(str_ptr(hay), 0, str_bytes(hay), needle->data[0]) >= 0;
    return str_find_bytes(hay, needle, 0) >= 0;
}

/* `x in "..."` with a literal: a one-byte needle is compared with the literal's bytes, which the C
   compiler sees as constants. Anything else is an ordinary substring search. */
/* The byte of a one-byte ASCII string, or -1: the keys a text map keeps a direct table for. */
static inline int rt_key_byte(Str k) { return k && k->len == 1 && (unsigned char)k->data[0] < 128 ? (unsigned char)k->data[0] : -1; }

/* Whether byte b is one of an ASCII literal's bytes: lo and hi hold its bytes below 64 and
   from 64 to 127. */
static inline bool rt_byte_in_mask(unsigned b, uint64_t lo, uint64_t hi) {
    /* without branches: text mixes bytes below and above 64 unpredictably */
    return ((b < 64 ? lo : hi) >> (b & 63)) & (b < 128);
}
/* needle in an ASCII literal, also given as its masks */
static inline bool rt_in_mask(Str needle, Str hay, uint64_t lo, uint64_t hi) {
    if (needle && needle->len == 1) return rt_byte_in_mask((unsigned char)needle->data[0], lo, hi);
    return str_contains(hay, needle);
}
static inline bool rt_in_lit(Str needle, Str hay, const char *lit, int64_t n) {
    if (needle && needle->len == 1) {
        char c = needle->data[0];
        for (int64_t i = 0; i < n; i++)
            if (lit[i] == c) return true;
        return false;
    }
    return str_contains(hay, needle);
}

/* index in code points, or -1 */
#ifdef THORN_RT_DECL
RT_FN int64_t str_find(Str hay, Str needle);
RT_FN int64_t str_count(Str hay, Str needle);
RT_FN Str str_replace(Str s, Str a, Str b);
RT_FN Str str_repeat(Str s, int64_t k, int line);
RT_FN void str_append_repeat_more(Str *s, Str t, int64_t k, int line);
#else
RT_FN int64_t str_find(Str hay, Str needle) {
    int64_t b = str_find_bytes(hay, needle, 0);
    if (b <= 0 || str_is_ascii(hay)) return b;
    int64_t n = 0;
    for (int64_t i = 0; i < b; i++) n += ((unsigned char)hay->data[i] & 0xC0) != 0x80;
    return n;
}

RT_FN int64_t str_count(Str hay, Str needle) {
    int64_t m = str_bytes(needle);
    if (m == 0) return str_len(hay) + 1;
    int64_t c = 0, i = 0;
    while ((i = str_find_bytes(hay, needle, i)) >= 0) {
        c++;
        i += m;
    }
    return c;
}

RT_FN Str str_replace(Str s, Str a, Str b) {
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

RT_FN Str str_repeat(Str s, int64_t k, int line) {
    if (k <= 0 || !s) return NULL;
    int64_t total;
    if (__builtin_mul_overflow(str_bytes(s), k, &total)) rt_panic(line, "string repetition is too large");
    Str r = str_alloc(total);
    int64_t n = s->len;
    for (int64_t i = 0; i < k; i++) memcpy(r->data + i * n, s->data, (size_t)n);
    r->data[total] = 0;
    r->len = total;
    r->ascii = s->ascii;
    return r;
}

/* s += t*k without making t*k. */
RT_FN void str_append_repeat_more(Str *s, Str t, int64_t k, int line) {
    int64_t total;
    if (__builtin_mul_overflow(str_bytes(t), k, &total)) rt_panic(line, "string repetition is too large");
    if (RT_UNLIKELY(t == *s)) {
        Str r = str_repeat(t, k, line);
        str_append(s, r);
        release_str(r);
        return;
    }
    str_reserve(s, total);
    Str d = *s;
    int64_t n = t->len;
    for (int64_t i = 0; i < k; i++) rt_copy(d->data + d->len + i * n, t->data, n);
    d->len += total;
    d->data[d->len] = 0;
    d->hash = 0;
    d->ascii = d->ascii == 1 && t->ascii == 1 ? 1 : -1;
}
#endif
/* The count is often 0 (roman numerals): no call then. A few copies of a short string go into a
   string that nothing else holds and has room for them without a call. */
static inline void str_append_repeat(Str *s, Str t, int64_t k, int line) {
    if (k <= 0 || !t) return;
    Str d = *s;
    int64_t n = t->len;
    if (d && d != t && d->rc == 1 && k <= 8 && n <= 8 && d->cap - d->len >= n * k) {
        char *q = d->data + d->len;
        for (int64_t i = 0; i < k; i++)
            for (int64_t j = 0; j < n; j++) *q++ = t->data[j];
        *q = 0;
        d->len = q - d->data;
        d->hash = 0;
        d->ascii = d->ascii == 1 && t->ascii == 1 ? 1 : -1;
        return;
    }
    str_append_repeat_more(s, t, k, line);
}

static inline bool rt_isspace(unsigned char c) { return c == ' ' || (c >= '\t' && c <= '\r'); }

/* The decimal fast path of int() on the bytes p[0..n): an optional sign and 1 to 18 digits,
   which cannot overflow. Returns false for anything else, which int() reads the slow way. */
static inline bool rt_parse_dec_mem(const char *p, int64_t n, int64_t *out) {
    int64_t i = 0;
    bool neg = false;
    if (n > 0 && (p[0] == '-' || p[0] == '+')) {
        neg = p[0] == '-';
        i = 1;
    }
    if (n - i < 1 || n - i > 18) return false;
    uint64_t v = 0;
    for (; i < n; i++) {
        unsigned d = (unsigned)(unsigned char)p[i] - '0';
        if (d > 9) return false;
        v = v * 10 + d;
    }
    *out = neg ? -(int64_t)v : (int64_t)v;
    return true;
}

/* The first whitespace byte in p[j..n), or n. Eight bytes at a time: every whitespace byte is
   below 0x21, and the lowest byte the test flags really is (a borrow only reaches the bytes above a
   flagged one), so only that byte needs the exact test. No load reads past p[n-1]. */
static inline int64_t rt_ws_end(const char *p, int64_t j, int64_t n) {
    while (j + 8 <= n) {
        uint64_t w = rt_r8(p + j);
        uint64_t m = (w - 0x2121212121212121ULL) & ~w & 0x8080808080808080ULL;
        if (!m) {
            j += 8;
            continue;
        }
        j += __builtin_ctzll(m) >> 3;
        if (rt_isspace((unsigned char)p[j])) return j;
        j++; /* a control character inside a piece */
    }
    while (j < n && !rt_isspace((unsigned char)p[j])) j++;
    return j;
}

#ifdef THORN_RT_DECL
RT_FN Str str_trim(Str s);
RT_FN Str str_case(Str s, bool upper);
RT_FN Str str_case_own(Str s, bool upper);
RT_FN bool str_starts(Str s, Str p);
RT_FN bool str_ends(Str s, Str p);
RT_FN Str str_rev(Str s);
#else
RT_FN Str str_trim(Str s) {
    int64_t a = 0, b = str_bytes(s);
    const char *p = str_ptr(s);
    while (a < b && rt_isspace((unsigned char)p[a])) a++;
    while (b > a && rt_isspace((unsigned char)p[b - 1])) b--;
    if (a == 0 && b == str_bytes(s)) return retain_str(s);
    return str_new(p + a, b - a);
}

RT_FN Str str_case(Str s, bool upper) {
    int64_t n = str_bytes(s);
    if (!n) return NULL;
    /* Only ASCII letters change. A string with none to change is shared, not copied. */
    const unsigned char from = upper ? 'a' : 'A';
    const unsigned char *p = (const unsigned char *)s->data;
    int64_t i = 0;
    while (i < n && (unsigned char)(p[i] - from) >= 26) i++;
    if (i == n) return retain_str(s);
    Str r = str_alloc(n);
    memcpy(r->data, p, (size_t)i);
    for (; i < n; i++) {
        unsigned char c = p[i];
        r->data[i] = (char)(c ^ ((unsigned char)(c - from) < 26 ? 32 : 0));
    }
    r->data[n] = 0;
    r->len = n;
    r->ascii = s->ascii;
    return r;
}

/* str_case for a string the caller hands over: one that nothing else holds changes in place. */
RT_FN Str str_case_own(Str s, bool upper) {
    if (!s || s->rc != 1) {
        Str r = str_case(s, upper);
        release_str(s);
        return r;
    }
    const unsigned char from = upper ? 'a' : 'A';
    unsigned char *p = (unsigned char *)s->data;
    bool changed = false;
    for (int64_t i = 0, n = s->len; i < n; i++) {
        unsigned char c = p[i], d = (unsigned char)(c - from) < 26 ? 32 : 0;
        p[i] = (unsigned char)(c ^ d);
        changed |= d != 0;
    }
    if (changed) s->hash = 0;
    return s;
}

RT_FN bool str_starts(Str s, Str p) {
    int64_t n = str_bytes(p);
    return n <= str_bytes(s) && memcmp(str_ptr(s), str_ptr(p), (size_t)n) == 0;
}
RT_FN bool str_ends(Str s, Str p) {
    int64_t n = str_bytes(p), m = str_bytes(s);
    return n <= m && memcmp(str_ptr(s) + m - n, str_ptr(p), (size_t)n) == 0;
}

RT_FN Str str_rev(Str s) {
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
#endif

typedef bool (*rt_charpred)(unsigned char);
static inline bool rt_is_digit(unsigned char c) { return c >= '0' && c <= '9'; }
static inline bool rt_is_alpha(unsigned char c) { return (c | 32) >= 'a' && (c | 32) <= 'z'; }
static inline bool rt_is_alnum(unsigned char c) { return rt_is_digit(c) || rt_is_alpha(c); }
static inline bool rt_is_space(unsigned char c) { return rt_isspace(c); }
static inline bool rt_is_upper(unsigned char c) { return c >= 'A' && c <= 'Z'; }
static inline bool rt_is_lower(unsigned char c) { return c >= 'a' && c <= 'z'; }
static inline bool str_all(Str s, rt_charpred f) {
    int64_t n = str_bytes(s);
    if (!n) return false;
    for (int64_t i = 0; i < n; i++)
        if (!f((unsigned char)s->data[i])) return false;
    return true;
}
/* `isdigit` and friends: true for a non-empty string of such characters. Spelled out per test so
   the test is inlined; a one-character string (from `chars` or indexing) is the common case. */
#define RT_ALL_CHARS(name, pred)                                          \
    static inline bool name(Str s) {                                      \
        int64_t n = str_bytes(s);                                         \
        if (n == 1) return pred((unsigned char)s->data[0]);              \
        if (!n) return false;                                             \
        for (int64_t i = 0; i < n; i++)                                   \
            if (!pred((unsigned char)s->data[i])) return false;          \
        return true;                                                      \
    }
RT_ALL_CHARS(str_isdigit, rt_is_digit)
RT_ALL_CHARS(str_isalpha, rt_is_alpha)
RT_ALL_CHARS(str_isalnum, rt_is_alnum)
RT_ALL_CHARS(str_isspace, rt_is_space)
/* Python semantics: isupper/islower need at least one cased character and no opposite case. */
static inline bool str_cased(Str s, bool upper) {
    if (s && s->len == 1) {
        unsigned char c = (unsigned char)s->data[0];
        return upper ? rt_is_upper(c) : rt_is_lower(c);
    }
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
#ifdef THORN_RT_DECL
RT_FN void strs_push(RtStrs *v, Str s);
#else
RT_FN void strs_push(RtStrs *v, Str s) {
    if (v->n == v->cap) {
        v->cap = rt_grow(v->cap, rt_len_add(v->n, 1));
        v->p = (Str *)rt_realloc(v->p, rt_array_bytes(0, v->cap, sizeof(Str)));
    }
    v->p[v->n++] = s;
}
#endif

/* Pieces of a string, one at a time. Each `str_next_*` returns false when no piece is left;
   otherwise it stores a new reference to the next piece in *out and advances *pos, which starts
   at 0. The list builders below are made from them, so a loop that walks the pieces without
   building the list (generated code does this for `for l in s.lines` and `s.split.map{...}`)
   sees exactly the pieces the list would hold. */
/* p[0..n), a piece of s: a piece of a string known to be ASCII is ASCII. */
static inline Str rt_piece(Str s, const char *p, int64_t n) {
    Str r = str_new(p, n);
    if (r && s->ascii == 1) r->ascii = 1;
    return r;
}

static inline bool str_next_ws(Str s, int64_t *pos, Str *out) {
    int64_t n = str_bytes(s), i = *pos;
    const char *p = str_ptr(s);
    while (i < n && rt_isspace((unsigned char)p[i])) i++;
    if (i >= n) {
        *pos = n;
        return false;
    }
    int64_t j = rt_ws_end(p, i + 1, n);
    *out = j - i == 1 ? str_char((unsigned char)p[i]) : rt_piece(s, p + i, j - i);
    *pos = j;
    return true;
}

/* The separator is not empty (callers check). *pos is -1 once the last piece is taken. */
static inline bool str_next_sep(Str s, Str sep, int64_t *pos, Str *out) {
    int64_t i = *pos;
    if (i < 0) return false;
    int64_t j = str_find_bytes(s, sep, i);
    if (j >= 0) {
        *out = rt_piece(s, s->data + i, j - i);
        *pos = j + str_bytes(sep);
    } else {
        *out = s ? rt_piece(s, s->data + i, s->len - i) : NULL;
        *pos = -1;
    }
    return true;
}

/* s[i..i+n) into *out in place of its old value: the old buffer is reused when nothing else
   holds it and it is large enough (the caller holds s, so it is never that buffer). A piece of an
   ASCII string is ASCII. */
#ifdef THORN_RT_DECL
RT_FN void rt_piece_into(Str *out, Str s, int64_t i, int64_t n);
#else
RT_FN void rt_piece_into(Str *out, Str s, int64_t i, int64_t n) {
    Str d = *out;
    const char *p = str_ptr(s) + i;
    if (n > 0 && d && d->rc == 1 && d->cap >= n) {
        rt_copy(d->data, p, n);
        d->data[n] = 0;
        d->len = n;
        d->hash = 0;
    } else {
        release_str(d);
        d = n == 1 ? str_char((unsigned char)p[0]) : str_new(p, n);
        *out = d;
    }
    if (d && d->rc > 0) d->ascii = s->ascii == 1 ? 1 : -1;
}
#endif
/* str_next_ws and str_next_sep writing the piece into *out (see rt_piece_into). */
static inline bool str_next_ws_into(Str s, int64_t *pos, Str *out) {
    int64_t n = str_bytes(s), i = *pos;
    const char *p = str_ptr(s);
    while (i < n && rt_isspace((unsigned char)p[i])) i++;
    if (i >= n) {
        *pos = n;
        return false;
    }
    int64_t j = rt_ws_end(p, i + 1, n);
    rt_piece_into(out, s, i, j - i);
    *pos = j;
    return true;
}
/* Whether a piece of s.split follows position pos. */
static inline bool str_more_ws(Str s, int64_t pos) {
    int64_t n = str_bytes(s);
    const char *p = str_ptr(s);
    while (pos < n && rt_isspace((unsigned char)p[pos])) pos++;
    return pos < n;
}
/* `split(sep)` with a one-byte separator known when compiling: the pieces str_next_sep and
   str_next_sep_into give, with the search inlined on a constant byte and no separator string. */
static inline bool str_next_byte(Str s, char c, int64_t *pos, Str *out) {
    int64_t i = *pos;
    if (i < 0) return false;
    int64_t n = str_bytes(s), j = i < n ? rt_find_byte(str_ptr(s), i, n, c) : -1;
    if (j >= 0) {
        *out = rt_piece(s, s->data + i, j - i);
        *pos = j + 1;
    } else {
        *out = s ? rt_piece(s, s->data + i, s->len - i) : NULL;
        *pos = -1;
    }
    return true;
}
static inline bool str_next_byte_into(Str s, char c, int64_t *pos, Str *out) {
    int64_t i = *pos;
    if (i < 0) return false;
    int64_t n = str_bytes(s), j = i < n ? rt_find_byte(str_ptr(s), i, n, c) : -1;
    if (j >= 0) {
        rt_piece_into(out, s, i, j - i);
        *pos = j + 1;
    } else {
        rt_piece_into(out, s, i, n - i);
        *pos = -1;
    }
    return true;
}
static inline bool str_next_sep_into(Str s, Str sep, int64_t *pos, Str *out) {
    int64_t i = *pos;
    if (i < 0) return false;
    int64_t j = str_find_bytes(s, sep, i);
    if (j >= 0) {
        rt_piece_into(out, s, i, j - i);
        *pos = j + str_bytes(sep);
    } else {
        rt_piece_into(out, s, i, str_bytes(s) - i);
        *pos = -1;
    }
    return true;
}

static inline bool str_next_line(Str s, int64_t *pos, Str *out) {
    int64_t n = str_bytes(s), i = *pos;
    if (i >= n) return false;
    const char *p = s->data;
    const char *nl = memchr(p + i, '\n', (size_t)(n - i));
    int64_t j = nl ? nl - p : n;
    int64_t e = (j > i && p[j - 1] == '\r') ? j - 1 : j;
    *out = rt_piece(s, p + i, e - i);
    *pos = j + 1;
    return true;
}

static inline bool str_next_word(Str s, int64_t *pos, Str *out) {
    int64_t n = str_bytes(s), i = *pos;
    const char *p = str_ptr(s);
    while (i < n && !rt_is_alpha((unsigned char)p[i])) i++;
    if (i >= n) {
        *pos = n;
        return false;
    }
    int64_t j = i;
    while (j < n && rt_is_alpha((unsigned char)p[j])) j++;
    *out = j - i == 1 ? str_char((unsigned char)p[i]) : rt_piece(s, p + i, j - i);
    *pos = j;
    return true;
}

static inline bool str_next_char(Str s, int64_t *pos, Str *out) {
    int64_t n = str_bytes(s), i = *pos;
    if (i >= n) return false;
    unsigned char c = (unsigned char)s->data[i];
    int64_t w = utf8_bounded_width(c, n - i);
    *out = w == 1 ? str_char(c) : str_new(s->data + i, w);
    *pos = i + w;
    return true;
}

#ifdef THORN_RT_DECL
RT_FN RtStrs str_split_ws(Str s);
RT_FN RtStrs str_split_sep(Str s, Str sep, int line);
RT_FN RtStrs str_lines(Str s);
RT_FN RtStrs str_words(Str s);
RT_FN RtStrs str_chars(Str s);
#else
RT_FN RtStrs str_split_ws(Str s) {
    RtStrs v = {0};
    int64_t i = 0;
    Str x;
    while (str_next_ws(s, &i, &x)) strs_push(&v, x);
    return v;
}

RT_FN RtStrs str_split_sep(Str s, Str sep, int line) {
    RtStrs v = {0};
    if (str_bytes(sep) == 0) rt_panic(line, "split separator is empty");
    int64_t i = 0;
    Str x;
    while (str_next_sep(s, sep, &i, &x)) strs_push(&v, x);
    return v;
}

RT_FN RtStrs str_lines(Str s) {
    RtStrs v = {0};
    int64_t i = 0;
    Str x;
    while (str_next_line(s, &i, &x)) strs_push(&v, x);
    return v;
}

RT_FN RtStrs str_words(Str s) {
    RtStrs v = {0};
    int64_t i = 0;
    Str x;
    while (str_next_word(s, &i, &x)) strs_push(&v, x);
    return v;
}

RT_FN RtStrs str_chars(Str s) {
    RtStrs v = {0};
    int64_t i = 0;
    Str x;
    while (str_next_char(s, &i, &x)) strs_push(&v, x);
    return v;
}

#endif
/* static in every mode: small, and called per character or piece, so worth inlining */
static int64_t rt_ord(Str s, int line) {
    if (s && s->len == 1 && (unsigned char)s->data[0] < 0x80) return (unsigned char)s->data[0];
    if (str_len(s) != 1) rt_panic(line, "ord() needs a string of length 1, got length %lld", (long long)str_len(s));
    const unsigned char *p = (const unsigned char *)s->data;
    int64_t w = utf8_width(p[0]);
    if (w == 1) return p[0];
    int64_t cp = p[0] & (0x7F >> w);
    for (int64_t i = 1; i < w && i < s->len; i++) cp = (cp << 6) | (p[i] & 0x3F);
    return cp;
}

/* s[i] read only by a comparison, an `in "..."` test, a character test or ord(): an ASCII
   character stays a byte and makes no string. Any other character is the one-character string
   str_at gives, a new reference that the operation releases. It is made where str_at would have
   run, so the index check and its error stay where they were. */
typedef struct {
    int32_t b; /* the byte of an ASCII character, or -1 */
    Str s;     /* otherwise the character */
} RtCh;
#ifdef THORN_RT_DECL
RT_COLD RT_FN RtCh rt_ch_at_slow(Str s, int64_t i, int line);
#else
RT_COLD RT_FN RtCh rt_ch_at_slow(Str s, int64_t i, int line) {
    Str c = str_at_e(s, i, line, NULL);
    if (c && c->len == 1 && (unsigned char)c->data[0] < 0x80) {
        int32_t b = (unsigned char)c->data[0];
        release_str(c);
        return (RtCh){b, NULL};
    }
    return (RtCh){-1, c};
}
#endif
static inline RtCh rt_ch_at(Str s, int64_t i, int line) {
    if (RT_LIKELY(s && s->ascii == 1)) return (RtCh){(unsigned char)s->data[rt_index(i, s->len, line)], NULL};
    return rt_ch_at_slow(s, i, line);
}
/* The character as a string again, for the slow paths: borrowed. */
static inline Str rt_ch_str(RtCh c) { return c.b >= 0 ? str_char((unsigned char)c.b) : c.s; }
#ifdef THORN_RT_DECL
RT_COLD RT_FN bool rt_ch_eq_slow(RtCh a, Str b);
#else
RT_COLD RT_FN bool rt_ch_eq_slow(RtCh a, Str b) {
    bool r = str_eq(rt_ch_str(a), b);
    release_str(a.s);
    return r;
}
#endif
/* a == b for two characters */
static inline bool rt_ch_eq(RtCh a, RtCh b) {
    if (RT_LIKELY((a.b | b.b) >= 0)) return a.b == b.b;
    bool r = rt_ch_eq_slow(a, rt_ch_str(b));
    release_str(b.s);
    return r;
}
/* a == t for a character and any string */
static inline bool rt_ch_eq_str(RtCh a, Str t) {
    if (RT_LIKELY(a.b >= 0)) return t && t->len == 1 && (unsigned char)t->data[0] == (unsigned)a.b;
    return rt_ch_eq_slow(a, t);
}
/* a == t for a character and a literal of one ASCII byte, `byte` */
static inline bool rt_ch_eq_byte(RtCh a, int32_t byte, Str t) {
    if (RT_LIKELY(a.b >= 0)) return a.b == byte;
    return rt_ch_eq_slow(a, t);
}
/* a in an ASCII literal, given as its masks */
static inline bool rt_ch_in_mask(RtCh a, Str hay, uint64_t lo, uint64_t hi) {
    if (RT_LIKELY(a.b >= 0)) return rt_byte_in_mask((unsigned)a.b, lo, hi);
    bool r = str_contains(hay, a.s);
    release_str(a.s);
    return r;
}
/* a in "...", the literal also given as its bytes */
static inline bool rt_ch_in_lit(RtCh a, Str hay, const char *lit, int64_t n) {
    if (RT_LIKELY(a.b >= 0)) {
        for (int64_t k = 0; k < n; k++)
            if ((unsigned char)lit[k] == (unsigned)a.b) return true;
        return false;
    }
    bool r = str_contains(hay, a.s);
    release_str(a.s);
    return r;
}
/* *sb += a character. An ASCII byte leaves the string's ASCII flag as it was. */
static inline void rt_ch_add(Str *sb, RtCh c) {
    if (RT_LIKELY(c.b >= 0)) {
        Str s = *sb;
        if (RT_LIKELY(s && s->rc == 1 && s->cap > s->len)) {
            s->data[s->len] = (char)c.b;
            s->data[++s->len] = 0;
            s->hash = 0;
            return;
        }
        sb_addstr(sb, str_char((unsigned char)c.b));
        return;
    }
    sb_addstr(sb, c.s);
    release_str(c.s);
}

/* Character tests and ord() on a character: the byte's own test when it is ASCII. */
#define RT_CH_TEST(name, test, slow)                       \
    static inline bool name(RtCh a) {                      \
        if (RT_LIKELY(a.b >= 0)) return test((unsigned char)a.b); \
        bool r = slow;                                     \
        release_str(a.s);                                  \
        return r;                                          \
    }
RT_CH_TEST(rt_ch_isdigit, rt_is_digit, str_isdigit(a.s))
RT_CH_TEST(rt_ch_isalpha, rt_is_alpha, str_isalpha(a.s))
RT_CH_TEST(rt_ch_isalnum, rt_is_alnum, str_isalnum(a.s))
RT_CH_TEST(rt_ch_isspace, rt_is_space, str_isspace(a.s))
RT_CH_TEST(rt_ch_isupper, rt_is_upper, str_cased(a.s, true))
RT_CH_TEST(rt_ch_islower, rt_is_lower, str_cased(a.s, false))
static inline int64_t rt_ch_ord(RtCh a, int line) {
    if (RT_LIKELY(a.b >= 0)) return a.b;
    int64_t r = rt_ord(a.s, line);
    release_str(a.s);
    return r;
}

/* static in every mode: small, and called per character or piece, so worth inlining */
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

static const char rt_digit_pairs[201] =
    "00010203040506070809101112131415161718192021222324252627282930313233343536373839"
    "40414243444546474849505152535455565758596061626364656667686970717273747576777879"
    "8081828384858687888990919293949596979899";
/* v in decimal: count the digits, then write them two at a time from the end. */
#ifdef THORN_RT_DECL
RT_FN int rt_fmt_u64(char *buf, uint64_t v);
RT_FN int rt_fmt_i64(char *buf, int64_t v);
RT_FN void rt_print_i64(int64_t v);
#else
RT_FN int rt_fmt_u64(char *buf, uint64_t v) {
    int n = 1;
    for (uint64_t t = v; t >= 10; t /= 10) n++;
    char *p = buf + n;
    while (v >= 100) {
        uint64_t q = v / 100;
        p -= 2;
        memcpy(p, rt_digit_pairs + 2 * (v - q * 100), 2);
        v = q;
    }
    if (v >= 10) {
        memcpy(p - 2, rt_digit_pairs + 2 * v, 2);
    } else {
        p[-1] = (char)('0' + v);
    }
    return n;
}

RT_FN int rt_fmt_i64(char *buf, int64_t v) {
    if (v < 0) {
        buf[0] = '-';
        return 1 + rt_fmt_u64(buf + 1, (uint64_t)0 - (uint64_t)v);
    }
    return rt_fmt_u64(buf, (uint64_t)v);
}

/* print_int's work in one call: format straight into the output buffer when it has room. */
RT_FN void rt_print_i64(int64_t v) {
    if (RT_LIKELY(sizeof rt_out - rt_out_len >= 24)) {
        rt_out_len += (size_t)rt_fmt_i64(rt_out + rt_out_len, v);
    } else {
        char b[24];
        rt_write(b, (size_t)rt_fmt_i64(b, v));
    }
}
#endif

static inline bool rt_decimal_matches(const char *s, double x, bool single) {
    return single ? (double)strtof(s, NULL) == x : strtod(s, NULL) == x;
}

/* Increase the positive scientific significand by one unit at this precision.
   's' holds the positive %e spelling of a finite, nonzero IEEE number. */
#ifdef THORN_RT_DECL
RT_FN void rt_next_decimal(char *s, size_t capacity);
RT_FN int rt_fmt_real(char *out, double x, bool single);
RT_FN int rt_fmt_float(char *out, double x);
#else
RT_FN void rt_next_decimal(char *s, size_t capacity) {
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
RT_FN int rt_fmt_real(char *out, double x, bool single) {
    if (isnan(x)) return sprintf(out, "nan");
    if (isinf(x)) return sprintf(out, x < 0 ? "-inf" : "inf");
    if (x == 0.0) return sprintf(out, signbit(x) ? "-0.0" : "0.0");
    bool neg = signbit(x);
    x = fabs(x);
    /* Whether x (finite, above zero) is a power of two: a normal number with no fraction bits,
       or a subnormal with one. As frexp(x) == 0.5, without calling into the math library: a
       program that does no math of its own then need not load it. */
    uint64_t bits;
    memcpy(&bits, &x, sizeof bits);
    uint64_t fraction = bits & ((UINT64_C(1) << 52) - 1);
    bool power_of_two = bits >> 52 ? fraction == 0 : (fraction & (fraction - 1)) == 0;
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
RT_FN int rt_fmt_float(char *out, double x) { return rt_fmt_real(out, x, false); }
#endif

static inline void print_int(int64_t v) { rt_print_i64(v); }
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
#ifdef THORN_RT_DECL
RT_FN void repr_str(Str *sb, Str s);
RT_FN Str to_str_int(int64_t v);
RT_FN Str to_str_float(double v);
#else
RT_FN void repr_str(Str *sb, Str s) {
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

RT_FN Str to_str_int(int64_t v) {
    if (v >= 0 && v < 10) return str_char((unsigned char)('0' + v));
    char b[24];
    return str_new(b, rt_fmt_i64(b, v));
}
RT_FN Str to_str_float(double v) {
    char b[48];
    return str_new(b, rt_fmt_float(b, v));
}
#endif
static inline Str to_str_bool(bool v) { return v ? str_new("true", 4) : str_new("false", 5); }

/* Parse an integer for `what` (int or u64; u64 takes no minus sign), returning its bits. */
/* The value of a digit character in bases up to 36, or 99. */
static const uint8_t rt_digit_val[256] = {
#define RT_D99_16 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99
    RT_D99_16, RT_D99_16, RT_D99_16,
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 99, 99, 99, 99, 99, 99,
    99, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
    25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 99, 99, 99, 99, 99,
    99, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
    25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 99, 99, 99, 99, 99,
    RT_D99_16, RT_D99_16, RT_D99_16, RT_D99_16, RT_D99_16, RT_D99_16, RT_D99_16, RT_D99_16,
#undef RT_D99_16
};
/* The most digits in each base whose value cannot pass INT64_MAX: the largest k with
   base^k <= 2^63. Below every limit of rt_parse_bits, so such a number needs no checks. */
static const uint8_t rt_safe_digits[37] = {0,  0,  63, 39, 31, 27, 24, 22, 21, 19, 18, 18, 17,
                                           17, 16, 16, 15, 15, 15, 14, 14, 14, 14, 13, 13, 13,
                                           13, 13, 13, 12, 12, 12, 12, 12, 12, 12, 12};

#ifdef THORN_RT_DECL
RT_FN uint64_t rt_parse_bits(Str s, int64_t base, bool u64, const char *what, int line, Str *err);
RT_FN int64_t rt_parse_int_base_e(Str s, int64_t base, int line, Str *err);
RT_FN int64_t rt_parse_int_as_e(Str s, int64_t base, const char *what, int line, Str *err);
#else
RT_FN uint64_t rt_parse_bits(Str s, int64_t base, bool u64, const char *what, int line, Str *err) {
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
    bool any = false, unchecked = n - i <= rt_safe_digits[base];
    for (; i < n; i++) {
        unsigned d = rt_digit_val[(unsigned char)p[i]];
        if (RT_UNLIKELY(d >= (unsigned)base)) {
            if (p[i] == '_' && any && i + 1 < n && p[i + 1] != '_') continue;
            goto bad;
        }
        if (unchecked) {
            v = v * (uint64_t)base + d;
        } else {
            /* v*base+d > limit, tested without a division per digit */
            uint64_t t;
            if (__builtin_mul_overflow(v, (uint64_t)base, &t) || __builtin_add_overflow(t, (uint64_t)d, &t) || t > limit)
                RT_FAIL(err, line, 0, "%s() value is too large: '%.*s'", what, (int)(str_bytes(s) > 60 ? 60 : str_bytes(s)), str_ptr(s));
            v = t;
        }
        any = true;
    }
    return neg ? 0 - v : v;
bad:
    RT_FAIL(err, line, 0, "invalid number for %s(): '%.*s'", what, (int)(str_bytes(s) > 60 ? 60 : str_bytes(s)), str_ptr(s));
}
/* int(s) in base 10 for the common text: an optional sign and 1 to 18 digits, which cannot
   overflow. Anything else, valid or not, goes to rt_parse_bits, which reads it the same way. */
static inline bool rt_parse_dec_fast(Str s, int64_t *out) { return rt_parse_dec_mem(str_ptr(s), str_bytes(s), out); }
RT_FN int64_t rt_parse_int_base_e(Str s, int64_t base, int line, Str *err) {
    int64_t v;
    if (base == 10 && rt_parse_dec_fast(s, &v)) return v;
    return (int64_t)rt_parse_bits(s, base, false, "int", line, err);
}
/* the same for a fixed-width type, named in the error (`u8()`): the range is checked after */
RT_FN int64_t rt_parse_int_as_e(Str s, int64_t base, const char *what, int line, Str *err) {
    return (int64_t)rt_parse_bits(s, base, false, what, line, err);
}
#endif
static inline int64_t rt_parse_int_base(Str s, int64_t base, int line) { return rt_parse_int_base_e(s, base, line, NULL); }
static inline int64_t rt_parse_int(Str s, int line) { return rt_parse_int_base_e(s, 10, line, NULL); }

#ifdef THORN_RT_DECL
RT_COLD RT_FN int64_t rt_parse_int_piece(Str s, const char *p, int64_t n, int line);
#else
/* A piece int() cannot read in place: made into a string as `split` makes it, then read by int(). */
RT_COLD RT_FN int64_t rt_parse_int_piece(Str s, const char *p, int64_t n, int line) {
    Str t = n == 1 ? str_char((unsigned char)p[0]) : rt_piece(s, p, n);
    int64_t v = rt_parse_int_base_e(t, 10, line, NULL);
    release_str(t);
    return v;
}
#endif
/* `s.split.map{int(_)}` without a string per piece: the next piece's value, read in place when it
   is a plain decimal and otherwise as int() reads the piece `split` would have made, so values
   and errors are the same. */
static inline bool rt_next_ws_int(Str s, int64_t *pos, int64_t *out, int line) {
    int64_t n = str_bytes(s), i = *pos;
    const char *p = str_ptr(s);
    while (i < n && rt_isspace((unsigned char)p[i])) i++;
    if (i >= n) {
        *pos = n;
        return false;
    }
    /* One pass for the common piece: an optional sign and 1 to 18 digits that end at whitespace
       or the end of the string, which is the piece rt_parse_dec_mem reads, with its value. */
    int64_t k = i;
    bool neg = p[k] == '-';
    if (neg || p[k] == '+') k++;
    int64_t d = k;
    uint64_t v = 0;
    for (unsigned c; k < n && k - d < 19 && (c = (unsigned)(unsigned char)p[k] - '0') <= 9; k++) v = v * 10 + c;
    if (k > d && k - d <= 18 && (k == n || rt_isspace((unsigned char)p[k]))) {
        *out = neg ? -(int64_t)v : (int64_t)v;
        *pos = k;
        return true;
    }
    int64_t j = rt_ws_end(p, i + 1, n);
    *pos = j;
    *out = rt_parse_int_piece(s, p + i, j - i, line);
    return true;
}

/* Clinger's fast path: a plain decimal [+-]digits[.digits][(e|E)[+-]digits] with at most 19
   significant digits whose value w fits in 53 bits, scaled by 10^e with |e| <= 22. w and 10^|e|
   are exact doubles, so the one multiplication or division rounds the exact value correctly, as
   strtod does. Anything else (more digits, larger exponents, hex, inf, nan) returns false and
   goes to strtod. */
#ifdef THORN_RT_DECL
RT_FN bool rt_float_fast(const char *p, int64_t n, double *out);
RT_FN double rt_parse_float_as_e(Str s, const char *what, int line, Str *err);
#else
RT_FN bool rt_float_fast(const char *p, int64_t n, double *out) {
    static const double p10[23] = {1e0,  1e1,  1e2,  1e3,  1e4,  1e5,  1e6,  1e7,  1e8,  1e9,  1e10, 1e11,
                                   1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22};
    int64_t i = 0;
    bool neg = false;
    if (i < n && (p[i] == '+' || p[i] == '-')) neg = p[i++] == '-';
    uint64_t w = 0;
    int digits = 0, sig = 0, scale = 0;
    for (; i < n && p[i] >= '0' && p[i] <= '9'; i++, digits++) {
        if (w == 0 && p[i] == '0') continue;
        if (++sig > 19) return false;
        w = w * 10 + (uint64_t)(p[i] - '0');
    }
    if (i < n && p[i] == '.') {
        for (i++; i < n && p[i] >= '0' && p[i] <= '9'; i++, digits++) {
            scale--;
            if (w == 0 && p[i] == '0') continue;
            if (++sig > 19) return false;
            w = w * 10 + (uint64_t)(p[i] - '0');
        }
    }
    if (digits == 0) return false;
    if (i < n && (p[i] == 'e' || p[i] == 'E')) {
        i++;
        bool eneg = false;
        if (i < n && (p[i] == '+' || p[i] == '-')) eneg = p[i++] == '-';
        if (i >= n || p[i] < '0' || p[i] > '9') return false;
        int e = 0;
        for (; i < n && p[i] >= '0' && p[i] <= '9'; i++) {
            if (e > 100000) return false;
            e = e * 10 + (p[i] - '0');
        }
        scale += eneg ? -e : e;
    }
    if (i != n) return false;
    double v;
    if (w == 0) {
        v = 0.0;
    } else {
        if (w > (UINT64_C(1) << 53) || scale < -22 || scale > 22) return false;
        v = scale < 0 ? (double)w / p10[-scale] : (double)w * p10[scale];
    }
    *out = neg ? -v : v;
    return true;
}
RT_FN double rt_parse_float_as_e(Str s, const char *what, int line, Str *err) {
    char buf[128];
    int64_t n = str_bytes(s);
    const char *p = str_ptr(s);
    while (n && rt_isspace((unsigned char)*p)) {
        p++;
        n--;
    }
    while (n && rt_isspace((unsigned char)p[n - 1])) n--;
    /* Both parsers accept the same trimmed input lengths. */
    if (n == 0 || n >= (int64_t)sizeof buf) goto bad;
    double fast;
    if (rt_float_fast(p, n, &fast)) return fast;
    memcpy(buf, p, (size_t)n);
    buf[n] = 0;
    char *end;
    double v = strtod(buf, &end);
    if (*end) goto bad;
    return v;
bad:
    RT_FAIL(err, line, 0, "invalid number for %s(): '%.*s'", what, (int)(str_bytes(s) > 60 ? 60 : str_bytes(s)), str_ptr(s));
}
#endif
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

#ifdef THORN_RT_DECL
RT_FN void rt_pad(Str *sb, const char *body, int64_t n, const RtSpec *sp, char default_align, int64_t sign_len);
RT_FN int64_t rt_group(char *dst, const char *digits, int64_t n);
RT_FN void fmt_float_spec(Str *sb, double v, const RtSpec *sp);
RT_FN void fmt_mag_spec(Str *sb, uint64_t a, bool neg, const RtSpec *sp);
RT_FN void fmt_int_spec(Str *sb, int64_t v, const RtSpec *sp);
RT_FN void fmt_u64_spec(Str *sb, uint64_t v, const RtSpec *sp);
RT_FN void fmt_text_spec(Str *sb, Str s, const RtSpec *sp);
#else
RT_FN void rt_pad(Str *sb, const char *body, int64_t n, const RtSpec *sp, char default_align, int64_t sign_len) {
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
RT_FN int64_t rt_group(char *dst, const char *digits, int64_t n) {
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

RT_FN void fmt_float_spec(Str *sb, double v, const RtSpec *sp) {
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
RT_FN void fmt_mag_spec(Str *sb, uint64_t a, bool neg, const RtSpec *sp) {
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
RT_FN void fmt_int_spec(Str *sb, int64_t v, const RtSpec *sp) {
    fmt_mag_spec(sb, v < 0 ? (uint64_t)0 - (uint64_t)v : (uint64_t)v, v < 0, sp);
}
RT_FN void fmt_u64_spec(Str *sb, uint64_t v, const RtSpec *sp) { fmt_mag_spec(sb, v, false, sp); }

RT_FN void fmt_text_spec(Str *sb, Str s, const RtSpec *sp) {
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
#endif

/* ------------------------------------------------------------------ process I/O */

RT_GLOBAL(int rt_argc, );
RT_GLOBAL(char **rt_argv, );
RT_GLOBAL(Str rt_stdin_cache, );
RT_GLOBAL(bool rt_stdin_read, );

#ifdef THORN_RT_DECL
RT_FN Str rt_stdin(void);
RT_FN Str rt_stdin_take(void);
#else
RT_FN Str rt_stdin(void) {
    if (!rt_stdin_read) {
        rt_stdin_read = true;
        /* Read straight into the string, doubling its room as it fills: stdio reads requests this
           large without its own buffer, so each byte is copied once. */
        Str s = str_alloc(1 << 16);
        for (;;) {
            if (s->cap - s->len < (1 << 15)) str_reserve(&s, s->cap);
            size_t n = fread(s->data + s->len, 1, (size_t)(s->cap - s->len), stdin);
            if (n == 0) break;
            s->len += (int64_t)n;
        }
        s->data[s->len] = 0;
        if (s->len == 0) {
            release_str(s);
            s = NULL;
        } else {
            s->rc = -1;
            s->ascii = rt_bytes_ascii(s->data, s->len) ? 1 : 0;
        }
        rt_stdin_cache = s;
    }
    return rt_stdin_cache;
}

/* stdin for a program that reads it once, outside every loop (codegen's stdin_once): the input is
   handed over instead of kept, so that it can change in place (`stdin.lower`) and is freed once
   the program is done with it. */
RT_FN Str rt_stdin_take(void) {
    Str s = rt_stdin();
    if (s && rt_stdin_cache == s) {
        s->rc = 1;
        rt_stdin_cache = NULL;
    }
    return s;
}
#endif

/* Streamed stdin. When the program's only use of `stdin` is one `for x in stdin.lines` (or
   `stdin.split`) that runs at most once, the loop reads the input in blocks instead of keeping all
   of it: nothing else can see the difference. The pieces are exactly those str_next_line and
   str_next_ws give on the whole input. The block buffer is the runtime's own, like stdio's. */
typedef struct {
    char *buf;
    int64_t lo, hi, cap; /* unconsumed input is buf[lo..hi) */
    bool eof;
    bool ascii; /* buf[lo..hi) is all ASCII, so every piece from it is */
} RtIn;
RT_GLOBAL(RtIn rt_in, );

/* Read more input after the unconsumed bytes, which move to the front first; the buffer grows
   only when they fill it. False at the end of the input. */
#ifdef THORN_RT_DECL
RT_FN bool rt_in_fill(void);
#else
RT_FN bool rt_in_fill(void) {
    if (rt_in.eof) return false;
    if (rt_in.lo > 0) {
        memmove(rt_in.buf, rt_in.buf + rt_in.lo, (size_t)(rt_in.hi - rt_in.lo));
        rt_in.hi -= rt_in.lo;
        rt_in.lo = 0;
    }
    if (rt_in.hi == rt_in.cap) {
        int64_t cap;
        if (!rt_in.cap) cap = (int64_t)1 << 16;
        else if (__builtin_mul_overflow(rt_in.cap, 2, &cap)) rt_oom();
        char *b = (char *)realloc(rt_in.buf, (size_t)cap);
        if (!b) rt_oom();
        rt_in.buf = b;
        rt_in.cap = cap;
    }
    size_t n = fread(rt_in.buf + rt_in.hi, 1, (size_t)(rt_in.cap - rt_in.hi), stdin);
    if (n == 0) {
        rt_in.eof = true;
        return false;
    }
    rt_in.hi += (int64_t)n;
    rt_in.ascii = rt_bytes_ascii(rt_in.buf + rt_in.lo, rt_in.hi - rt_in.lo);
    return true;
}
#endif

/* The next piece of input, p[0..n), into *out in place of its old value: the old buffer is
   reused when nothing else holds it and it is large enough. */
#ifdef THORN_RT_DECL
RT_FN void rt_in_piece(Str *out, const char *p, int64_t n);
RT_FN bool rt_stdin_next_line(Str *out);
RT_FN bool rt_stdin_next_ws(Str *out);
RT_FN Str rt_read_file_e(Str path, int line, Str *err);
#else
RT_FN void rt_in_piece(Str *out, const char *p, int64_t n) {
    Str d = *out;
    if (d && d->rc == 1 && d->cap >= n) {
        rt_copy(d->data, p, n);
        d->data[n] = 0;
        d->len = n;
        d->hash = 0;
    } else {
        release_str(d);
        d = str_new(p, n);
        *out = d;
    }
    if (d) d->ascii = rt_in.ascii ? 1 : -1;
}

RT_FN bool rt_stdin_next_line(Str *out) {
    int64_t scanned = 0; /* bytes after lo known to hold no newline */
    for (;;) {
        int64_t from = rt_in.lo + scanned;
        if (from < rt_in.hi) {
            const char *nl = (const char *)memchr(rt_in.buf + from, '\n', (size_t)(rt_in.hi - from));
            if (nl) {
                int64_t i = rt_in.lo, j = nl - rt_in.buf;
                int64_t e = (j > i && rt_in.buf[j - 1] == '\r') ? j - 1 : j;
                rt_in_piece(out, rt_in.buf + i, e - i);
                rt_in.lo = j + 1;
                return true;
            }
        }
        scanned = rt_in.hi - rt_in.lo;
        if (!rt_in_fill()) break;
    }
    /* The last line has no newline after it. */
    int64_t i = rt_in.lo, j = rt_in.hi;
    if (i >= j) return false;
    int64_t e = rt_in.buf[j - 1] == '\r' ? j - 1 : j;
    rt_in_piece(out, rt_in.buf + i, e - i);
    rt_in.lo = j;
    return true;
}

RT_FN bool rt_stdin_next_ws(Str *out) {
    for (;;) {
        while (rt_in.lo < rt_in.hi && rt_isspace((unsigned char)rt_in.buf[rt_in.lo])) rt_in.lo++;
        if (rt_in.lo < rt_in.hi) break;
        if (!rt_in_fill()) return false;
    }
    int64_t len = 0; /* bytes of the piece found so far, from lo */
    for (;;) {
        int64_t j = rt_ws_end(rt_in.buf, rt_in.lo + len, rt_in.hi);
        len = j - rt_in.lo;
        if (j < rt_in.hi || !rt_in_fill()) break;
    }
    const char *p = rt_in.buf + rt_in.lo;
    if (len == 1) {
        release_str(*out);
        *out = str_char((unsigned char)p[0]);
    } else {
        rt_in_piece(out, p, len);
    }
    rt_in.lo += len;
    return true;
}

RT_FN Str rt_read_file_e(Str path, int line, Str *err) {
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
#endif
static inline Str rt_read_file(Str path, int line) { return rt_read_file_e(path, line, NULL); }

#ifdef THORN_RT_DECL
RT_FN bool rt_write_file_e(Str path, Str data, int line, Str *err);
#else
RT_FN bool rt_write_file_e(Str path, Str data, int line, Str *err) {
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
#endif
static inline void rt_write_file(Str path, Str data, int line) { (void)rt_write_file_e(path, data, line, NULL); }

#ifdef THORN_RT_DECL
RT_NORETURN RT_FN void rt_user_panic(Str msg, int line);
RT_FN void rt_init(int argc, char **argv, const char *file);
RT_FN void rt_finish(void);
#else
RT_NORETURN RT_FN void rt_user_panic(Str msg, int line) {
    rt_panic(line, "%.*s", (int)str_bytes(msg), str_ptr(msg));
}

RT_FN void rt_init(int argc, char **argv, const char *file) {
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
RT_FN void rt_finish(void) {
    rt_flush();
#ifdef THORN_DEBUG_ALLOC
    if (rt_stdin_cache) rt_forever++;
    if (rt_live != rt_forever) {
        fprintf(stderr, "thorn debug: %lld allocation(s) leaked\n", (long long)(rt_live - rt_forever));
        exit(102);
    }
#endif
}
#endif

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
#ifdef THORN_RT_DECL
RT_FN uint64_t rt_parse_u64_e(Str s, int64_t base, int line, Str *err);
#else
RT_FN uint64_t rt_parse_u64_e(Str s, int64_t base, int line, Str *err) {
    return rt_parse_bits(s, base, true, "u64", line, err);
}
#endif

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
#ifdef THORN_RT_DECL
RT_FN Str to_str_f32(float v);
#else
RT_FN Str to_str_f32(float v) {
    char b[48];
    return str_new(b, rt_fmt_real(b, (double)v, true));
}
#endif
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
