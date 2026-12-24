/* engine_c/platforms/cdi/cdi_lib.c — minimal bare-metal support for CD-i.
   Provides the few libc symbols the engine references (mem/string ops, a
   bump-arena allocator) plus no-op stdio stubs. Link with -lgcc for the
   32x32 mul/div helpers the m68000 lacks in hardware. */
#include <stddef.h>
#include <stdint.h>
#include <stdarg.h>
#include "rabuka.h"   /* route rand() to the engine's deterministic RNG */

/* ── bump arena (one-shot; free() is a no-op, realloc copies) ── */
#ifndef CDI_ARENA_SIZE
#define CDI_ARENA_SIZE (4u * 1024u)
#endif
static unsigned char cdi_arena[CDI_ARENA_SIZE];
static size_t cdi_off = 0;

void *malloc(size_t n) {
    n = (n + 7u) & ~(size_t)7u;
    if (cdi_off + n > CDI_ARENA_SIZE) return NULL;
    void *p = cdi_arena + cdi_off;
    cdi_off += n;
    return p;
}
void free(void *p) { (void)p; }
void *calloc(size_t a, size_t b) {
    size_t n = a * b;
    void *p = malloc(n);
    if (p) { unsigned char *q = (unsigned char *)p; while (n--) *q++ = 0; }
    return p;
}
void *realloc(void *p, size_t n) {
    if (!p) return malloc(n);
    void *q = malloc(n);
    return q; /* callers that grow re-read source; old block leaks (one-shot) */
}

/* ── mem / string ── */
void *memcpy(void *d, const void *s, size_t n) {
    unsigned char *a = d; const unsigned char *b = s;
    while (n--) *a++ = *b++;
    return d;
}
void *memmove(void *d, const void *s, size_t n) {
    unsigned char *a = d; const unsigned char *b = s;
    if (a < b) { while (n--) *a++ = *b++; }
    else { a += n; b += n; while (n--) *--a = *--b; }
    return d;
}
void *memset(void *d, int v, size_t n) {
    unsigned char *a = d; unsigned char c = (unsigned char)v;
    while (n--) *a++ = c;
    return d;
}
int memcmp(const void *s1, const void *s2, size_t n) {
    const unsigned char *a = s1, *b = s2;
    while (n--) { if (*a != *b) return (int)*a - (int)*b; a++; b++; }
    return 0;
}
size_t strlen(const char *s) { size_t n = 0; while (*s++) n++; return n; }
int strcmp(const char *a, const char *b) {
    while (*a && *a == *b) { a++; b++; }
    return (int)(unsigned char)*a - (int)(unsigned char)*b;
}
char *strncpy(char *d, const char *s, size_t n) {
    size_t i = 0;
    while (i < n && s[i]) { d[i] = s[i]; i++; }
    while (i < n) d[i++] = 0;
    return d;
}
char *strstr(const char *h, const char *n) {
    if (!*n) return (char *)h;
    for (; *h; h++) {
        const char *p = h, *q = n;
        while (*p && *p == *q) { p++; q++; }
        if (!*q) return (char *)h;
    }
    return NULL;
}
const char *strchr(const char *s, int c) {
    while (*s) { if (*s == (char)c) return s; s++; }
    return (c == 0) ? s : NULL;
}
const char *strrchr(const char *s, int c) {
    const char *last = NULL;
    while (*s) { if (*s == (char)c) last = s; s++; }
    return (c == 0) ? s : last;
}
const char *strpbrk(const char *s, const char *d) {
    for (; *s; s++)
        for (const char *p = d; *p; p++)
            if (*s == *p) return s;
    return NULL;
}
int strncmp(const char *a, const char *b, size_t n) {
    for (size_t i = 0; i < n; i++) {
        unsigned char x = (unsigned char)a[i], y = (unsigned char)b[i];
        if (x != y) return (int)x - (int)y;
        if (!x) return 0;
    }
    return 0;
}
char *strcpy(char *d, const char *s) {
    char *o = d;
    while ((*d++ = *s++)) {}
    return o;
}
char *strcat(char *d, const char *s) {
    char *o = d;
    while (*d) d++;
    while ((*d++ = *s++)) {}
    return o;
}
char *strncat(char *d, const char *s, size_t n) {
    char *o = d;
    while (*d) d++;
    while (n-- && *s) { *d++ = *s++; }
    *d = 0;
    return o;
}
/* Heapsort — non-recursive, O(1) stack, no libc callout. Used by card.c's
   pair-index build and game_setup.c's GBA deck ordering (gameplay-critical). */
void qsort(void *base, size_t n, size_t sz, int (*cmp)(const void *, const void *)) {
    unsigned char *a = base;
    if (n < 2 || sz == 0 || !cmp) return;
    for (size_t start = n / 2; start-- > 0;) {
        size_t root = start;
        for (;;) {
            size_t child = root * 2 + 1;
            if (child >= n) break;
            if (child + 1 < n && cmp(a + child * sz, a + (child + 1) * sz) < 0) child++;
            if (cmp(a + root * sz, a + child * sz) >= 0) break;
            for (size_t k = 0; k < sz; k++) {
                unsigned char t = a[root * sz + k];
                a[root * sz + k] = a[child * sz + k];
                a[child * sz + k] = t;
            }
            root = child;
        }
    }
    for (size_t end = n; end-- > 1;) {
        for (size_t k = 0; k < sz; k++) {
            unsigned char t = a[k];
            a[k] = a[end * sz + k];
            a[end * sz + k] = t;
        }
        size_t root = 0;
        for (;;) {
            size_t child = root * 2 + 1;
            if (child >= end) break;
            if (child + 1 < end && cmp(a + child * sz, a + (child + 1) * sz) < 0) child++;
            if (cmp(a + root * sz, a + child * sz) >= 0) break;
            for (size_t k = 0; k < sz; k++) {
                unsigned char t = a[root * sz + k];
                a[root * sz + k] = a[child * sz + k];
                a[child * sz + k] = t;
            }
            root = child;
        }
    }
}
char *strtok(char *s, const char *d) {
    static char *cur = NULL;
    if (s) cur = s;
    if (!cur) return NULL;
    while (*cur && strchr(d, *cur)) cur++;
    if (!*cur) return NULL;
    char *tok = cur;
    while (*cur && !strchr(d, *cur)) cur++;
    if (*cur) *cur++ = 0;
    return tok;
}
long strtol(const char *s, char **end, int base);
int atoi(const char *s) { return (int)strtol(s, NULL, 10); }
long strtol(const char *s, char **end, int base) {
    long v = 0; int neg = 0;
    while (*s == ' ' || *s == '\t') s++;
    if (*s == '-') { neg = 1; s++; } else if (*s == '+') s++;
    if (base == 0) base = (*s == '0') ? 8 : 10;
    while (*s) {
        int d; char c = *s;
        if (c >= '0' && c <= '9') d = c - '0';
        else if (c >= 'a' && c <= 'f') d = c - 'a' + 10;
        else if (c >= 'A' && c <= 'F') d = c - 'A' + 10;
        else break;
        if (d >= base) break;
        v = v * base + d; s++;
    }
    if (end) *end = (char *)s;
    return neg ? -v : v;
}

/* ── stdio stubs (CD-i has no terminal; debug output is dropped) ── */
/* newlib's <stdio.h> expands stderr to (_impure_ptr->_stderr) at offset 12
   on m68k (int _errno; __FILE *_stdin, *_stdout, *_stderr;). */
struct cdi_reent { int _errno; void *_stdin, *_stdout, *_stderr; };
static struct cdi_reent cdi_reent = {0, NULL, NULL, NULL};
struct cdi_reent *_impure_ptr = &cdi_reent;

char *getenv(const char *name) { (void)name; return NULL; } /* all debug gates off */
int fprintf(void *f, const char *fmt, ...) { (void)f; (void)fmt; return 0; }
int printf(const char *fmt, ...) { (void)fmt; return 0; }
/* Real (compact) formatter: rb_load_streaming builds its CD paths with
   snprintf("%s/cards.bin", dir), so a no-op stub made every read path empty
   and no blob could ever be loaded. Returns the C99 "would-be-written" count. */
int vsnprintf(char *b, size_t n, const char *fmt, va_list ap) {
    size_t used = 0;
    #define PUT(c) do { if (b && used + 1 < n) b[used] = (char)(c); used++; } while (0)
    for (const char *p = fmt; *p; p++) {
        if (*p != '%') { PUT(*p); continue; }
        p++;
        if (!*p) break;
        if (*p == '%') { PUT('%'); continue; }
        int width = 0, zero = 0;
        while (*p >= '0' && *p <= '9') {
            if (*p == '0' && width == 0) zero = 1;
            else width = width * 10 + (*p - '0');
            p++;
        }
        if (*p == 'l' || *p == 'h') p++;
        char buf[24];
        const char *s = NULL;
        int len = 0;
        switch (*p) {
        case 's': s = va_arg(ap, const char *); if (!s) s = "(null)";
                  len = (int)strlen(s); break;
        case 'c': buf[0] = (char)va_arg(ap, int); buf[1] = 0; s = buf; len = 1; break;
        case 'd': case 'u': { unsigned u;
                    if (*p == 'd') { int v = va_arg(ap, int);
                        if (v < 0) { PUT('-'); u = (unsigned)(-(v + 1)) + 1u; }
                        else u = (unsigned)v;
                    } else u = va_arg(ap, unsigned);
                    char t[16]; int k = 0;
                    do { t[k++] = (char)('0' + u % 10); u /= 10; } while (u);
                    while (k) buf[len++] = t[--k];
                    buf[len] = 0; s = buf; break; }
        case 'x': case 'X': { unsigned u = va_arg(ap, unsigned);
                    char t[16]; int k = 0; const char *dig = (*p == 'x') ? "0123456789abcdef" : "0123456789ABCDEF";
                    do { t[k++] = dig[u & 15]; u >>= 4; } while (u);
                    while (k) buf[len++] = t[--k];
                    buf[len] = 0; s = buf; break; }
        case 'p': { unsigned u = (unsigned)va_arg(ap, void *);
                    char t[16]; int k = 0;
                    buf[len++] = '0'; buf[len++] = 'x';
                    do { t[k++] = "0123456789abcdef"[u & 15]; u >>= 4; } while (u);
                    while (k) buf[len++] = t[--k];
                    buf[len] = 0; s = buf; break; }
        default:  buf[0] = *p; buf[1] = 0; s = buf; len = 1; break;
        }
        while (len < width) { PUT(zero ? '0' : ' '); width--; }
        for (int i = 0; i < len; i++) PUT(s[i]);
    }
    #undef PUT
    if (b && n) b[used < n ? used : n - 1] = 0;
    return (int)used;
}
int snprintf(char *b, size_t n, const char *fmt, ...) {
    va_list ap; va_start(ap, fmt);
    int r = vsnprintf(b, n, fmt, ap);
    va_end(ap);
    return r;
}
int vfprintf(void *f, const char *fmt, void *ap) { (void)f; (void)fmt; (void)ap; return 0; }
int fflush(void *f) { (void)f; return 0; }
void abort(void) { for (;;) {} }

/* engine uses rand() in a few effects; route it to the deterministic RNG so
   replays stay stable (rb_seed drives it). */
int rand(void) { return (int)(rb_rand() & 0x7fffffff); }
void srand(unsigned s) { rb_seed((uint32_t)s); }
