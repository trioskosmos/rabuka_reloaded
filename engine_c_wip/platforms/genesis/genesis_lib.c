/* engine_c/platforms/genesis/genesis_lib.c -- libc glue on top of SGDK.
   SGDK's libmd.a already provides MEM_alloc/MEM_free (malloc/free via macro),
   memcpy, memset, memcmp, qsort, sprintf, strcmp/strcpy/strlen/strncpy and
   VBlank/timer. This file supplies only the extra libc symbols the C engine
   references that SGDK does not: snprintf/vsnprintf, strtol/strtoul/atoi,
   strstr/strchr/strncmp/strncat/strtok/strcasecmp/strcat/strrchr/strpbrk,
   no-op stdio stubs, getenv(NULL), and rand routed to the engine RNG. */
#include <stddef.h>
#include <stdint.h>
#include <stdarg.h>
#include <string.h>
#include "sgdk_glue.h"
#include "rabuka.h"

/* SGDK's MEM_alloc takes uint16_t size and returns NULL on failure. */
void *malloc(size_t n) { return (n > 0xFFFFu) ? NULL : MEM_alloc((uint16_t)n); }
void free(void *p) { MEM_free(p); }
void *calloc(size_t a, size_t b) {
    size_t n = a * b;
    void *p = malloc(n);
    if (p) memset(p, 0, n);
    return p;
}
void *realloc(void *p, size_t n) {
    if (!p) return malloc(n);
    void *q = malloc(n);
    if (q) { memcpy(q, p, (n < 64) ? n : 64); }
    free(p);
    return q;
}
void *memmove(void *d, const void *s, size_t n) {
    unsigned char *a = d; const unsigned char *b = s;
    if (a < b) { while (n--) *a++ = *b++; }
    else { a += n; b += n; while (n--) *--a = *--b; }
    return d;
}
int strcasecmp(const char *a, const char *b) {
    while (*a) {
        int ca = *a, cb = *b;
        if (ca >= 'A' && ca <= 'Z') ca += 32;
        if (cb >= 'A' && cb <= 'Z') cb += 32;
        if (ca != cb) return ca - cb;
        a++; b++;
    }
    return -(unsigned char)*b;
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
int strncmp(const char *a, const char *b, size_t n) {
    while (n--) {
        if (*a != *b) return (int)(unsigned char)*a - (int)(unsigned char)*b;
        if (!*a) break;
        a++; b++;
    }
    return 0;
}
char *strncat(char *d, const char *s, size_t n) {
    char *p = d + strlen(d);
    while (n-- && *s) *p++ = *s++;
    *p = 0;
    return d;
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
unsigned long strtoul(const char *s, char **end, int base);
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
unsigned long strtoul(const char *s, char **end, int base) {
    unsigned long v = 0; int neg = 0;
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
        v = v * base + (unsigned long)d; s++;
    }
    if (end) *end = (char *)s;
    return neg ? -v : v;
}

/* ── stdio stubs (no terminal on the console; debug output is dropped) ── */
void *stderr = (void *)0;
void *stdout = (void *)0;
int fprintf(void *f, const char *fmt, ...) { (void)f; (void)fmt; return 0; }
int printf(const char *fmt, ...) { (void)fmt; return 0; }
int vfprintf(void *f, const char *fmt, void *ap) { (void)f; (void)fmt; (void)ap; return 0; }
int fflush(void *f) { (void)f; return 0; }
void abort(void) { for (;;) {} }

/* Subset of snprintf used by the engine: %s %c %d %i %u %x %X %% with
   optional '0' flag and width. Returns C99 length of the full string. */
int vsnprintf(char *b, size_t cap, const char *fmt, va_list ap) {
    size_t at = 0;
    for (; *fmt; fmt++) {
        if (*fmt != '%') {
            if (at + 1 < cap) b[at] = *fmt;
            at++;
            continue;
        }
        fmt++;
        int zero = 0, width = 0;
        if (*fmt == '0') { zero = 1; fmt++; }
        while (*fmt >= '0' && *fmt <= '9') { width = width * 10 + (*fmt - '0'); fmt++; }
        char tmp[16];
        const char *s = tmp;
        size_t len = 0;
        if (*fmt == 's') {
            s = va_arg(ap, const char *);
            if (!s) s = "(null)";
            len = strlen(s);
        } else if (*fmt == 'c') {
            tmp[0] = (char)va_arg(ap, int);
            len = 1;
        } else if (*fmt == '%') {
            tmp[0] = '%';
            len = 1;
        } else if (*fmt == 'd' || *fmt == 'i' || *fmt == 'u' || *fmt == 'x' || *fmt == 'X') {
            unsigned v;
            if (*fmt == 'd' || *fmt == 'i') {
                int sv = va_arg(ap, int);
                v = (sv < 0) ? (unsigned)(-(long)sv) : (unsigned)sv;
                if (sv < 0) tmp[len++] = '-';
            } else {
                v = va_arg(ap, unsigned);
            }
            char dig[12];
            int nd = 0;
            int base = (*fmt == 'x' || *fmt == 'X') ? 16 : 10;
            const char *hex = (*fmt == 'X') ? "0123456789ABCDEF" : "0123456789abcdef";
            if (v == 0) dig[nd++] = '0';
            while (v) { dig[nd++] = hex[v % (unsigned)base]; v /= (unsigned)base; }
            while (nd) tmp[len++] = dig[--nd];
        }
        while ((int)len < width) {
            if (at + 1 < cap) b[at] = zero ? '0' : ' ';
            at++;
            width--;
        }
        for (size_t i = 0; i < len; i++) {
            if (at + 1 < cap) b[at] = s[i];
            at++;
        }
    }
    if (cap) b[at < cap ? at : cap - 1] = 0;
    return (int)at;
}
int snprintf(char *b, size_t n, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = vsnprintf(b, n, fmt, ap);
    va_end(ap);
    return r;
}
char *strrchr(const char *s, int c) {
    const char *last = NULL;
    do { if (*s == (char)c) last = s; } while (*s++);
    return (char *)last;
}
char *strpbrk(const char *s, const char *accept) {
    for (; *s; s++) if (strchr(accept, *s)) return (char *)s;
    return NULL;
}
char *getenv(const char *name) { (void)name; return NULL; }

struct _reent *_impure_ptr = 0;

int rand(void) { return (int)(rb_rand() & 0x7fffffff); }
void srand(unsigned s) { rb_seed((uint32_t)s); }
