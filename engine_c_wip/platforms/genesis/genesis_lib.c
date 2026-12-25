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
    if (n == 0) { free(p); return NULL; }
    /* SGDK MEM_alloc stores (block_bytes | 1) in the u16 immediately before p. */
    uint16_t old_blk = ((const uint16_t *)p)[-1] & (uint16_t)~1u;
    size_t old_sz = (old_blk >= 2u) ? (size_t)(old_blk - 2u) : 0u;
    void *q = malloc(n);
    if (!q) return NULL;
    size_t cp = (old_sz < n) ? old_sz : n;
    if (cp) memcpy(q, p, cp);
    free(p);
    return q;
}
/* Standard C11 32-bit-ABI string/memory functions.
   CRITICAL: SGDK's libmd.a compiles strcmp() returning s8 (only sets d0.b,
   leaving garbage in the upper 24 bits of d0!) and strlen() returning u16
   (garbage in upper 16 bits of d0!). Because engine sources include standard
   <string.h> expecting 32-bit int/size_t returns, every strcmp()==0 and
   strlen() call in the engine breaks if resolved from libmd.a. Defining them
   here (linked BEFORE libmd.a) satisfies both SGDK and standard C11 callers. */
size_t strlen(const char *s) {
    const char *p = s;
    while (*p) p++;
    return (size_t)(p - s);
}
int strcmp(const char *a, const char *b) {
    const unsigned char *p = (const unsigned char *)a;
    const unsigned char *q = (const unsigned char *)b;
    while (*p && *p == *q) { p++; q++; }
    return (int)*p - (int)*q;
}
char *strcpy(char *d, const char *s) {
    char *r = d;
    while ((*d++ = *s++)) {}
    return r;
}
char *strncpy(char *d, const char *s, size_t n) {
    char *r = d;
    while (n && *s) { *d++ = *s++; n--; }
    while (n--) *d++ = '\0';
    return r;
}
char *strcat(char *d, const char *s) {
    char *p = d;
    while (*p) p++;
    while ((*p++ = *s++)) {}
    return d;
}
char *strchr(const char *s, int c) {
    char ch = (char)c;
    for (; *s; s++) if (*s == ch) return (char *)s;
    return ch == '\0' ? (char *)s : NULL;
}
/* 68000 word/long-aligned fast paths. The 68000 bus faults on odd-address word
   or long accesses, so only widen when the pointer is even. Engine struct
   zeroings (RbCardFilter 2 KB, AbilityEffect 488 B) and SGDK heap blocks are
   even-aligned, so this cuts byte-loop cost ~4x on a 7.67 MHz 68000. */
void *memcpy(void *d, const void *s, size_t n) {
    unsigned char *a = (unsigned char *)d;
    const unsigned char *b = (const unsigned char *)s;
    if ((((uintptr_t)a | (uintptr_t)b) & 1u) == 0u) {
        while (n >= 4) {
            *(uint32_t *)a = *(const uint32_t *)b;
            a += 4; b += 4; n -= 4;
        }
        if (n >= 2) {
            *(uint16_t *)a = *(const uint16_t *)b;
            a += 2; b += 2; n -= 2;
        }
    }
    while (n--) *a++ = *b++;
    return d;
}
void *memset(void *d, int c, size_t n) {
    unsigned char *a = (unsigned char *)d;
    unsigned char v = (unsigned char)c;
    if (((uintptr_t)a & 1u) == 0u) {
        uint32_t v4 = (uint32_t)v * 0x01010101UL;
        while (n >= 4) {
            *(uint32_t *)a = v4;
            a += 4; n -= 4;
        }
        if (n >= 2) {
            *(uint16_t *)a = (uint16_t)(v * 0x0101u);
            a += 2; n -= 2;
        }
    }
    while (n--) *a++ = v;
    return d;
}
int memcmp(const void *a, const void *b, size_t n) {
    const unsigned char *p = (const unsigned char *)a;
    const unsigned char *q = (const unsigned char *)b;
    while (n--) {
        if (*p != *q) return (int)*p - (int)*q;
        p++; q++;
    }
    return 0;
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
   optional '-', '0' flags, width, '.precision', and 'l'/'z' length modifiers.
   Returns C99 length of the full string. */
int vsnprintf(char *b, size_t cap, const char *fmt, va_list ap) {
    size_t at = 0;
    for (; *fmt; fmt++) {
        if (*fmt != '%') {
            if (at + 1 < cap) b[at] = *fmt;
            at++;
            continue;
        }
        fmt++;
        int left = 0, zero = 0, width = 0, prec = -1;
        while (*fmt == '-' || *fmt == '0' || *fmt == ' ' || *fmt == '+') {
            if (*fmt == '-') left = 1;
            else if (*fmt == '0') zero = 1;
            fmt++;
        }
        if (left) zero = 0;
        while (*fmt >= '0' && *fmt <= '9') { width = width * 10 + (*fmt - '0'); fmt++; }
        if (*fmt == '.') {
            fmt++;
            prec = 0;
            while (*fmt >= '0' && *fmt <= '9') { prec = prec * 10 + (*fmt - '0'); fmt++; }
        }
        int is_long = 0;
        while (*fmt == 'l' || *fmt == 'z' || *fmt == 'h') {
            if (*fmt == 'l' || *fmt == 'z') is_long = 1;
            fmt++;
        }
        if (!*fmt) break;
        char tmp[24];
        const char *s = tmp;
        size_t len = 0;
        if (*fmt == 's') {
            s = va_arg(ap, const char *);
            if (!s) s = "(null)";
            len = strlen(s);
            if (prec >= 0 && (size_t)prec < len) len = (size_t)prec;
        } else if (*fmt == 'c') {
            tmp[0] = (char)va_arg(ap, int);
            len = 1;
        } else if (*fmt == '%') {
            tmp[0] = '%';
            len = 1;
        } else if (*fmt == 'd' || *fmt == 'i' || *fmt == 'u' || *fmt == 'x' || *fmt == 'X' || *fmt == 'p') {
            unsigned long v;
            int neg = 0;
            if (*fmt == 'd' || *fmt == 'i') {
                long sv = is_long ? va_arg(ap, long) : (long)va_arg(ap, int);
                if (sv < 0) { neg = 1; v = (unsigned long)(-sv); }
                else v = (unsigned long)sv;
            } else if (*fmt == 'p') {
                v = (unsigned long)va_arg(ap, void *);
            } else {
                v = is_long ? va_arg(ap, unsigned long) : (unsigned long)va_arg(ap, unsigned);
            }
            char dig[16];
            int nd = 0;
            int base = (*fmt == 'x' || *fmt == 'X' || *fmt == 'p') ? 16 : 10;
            const char *hex = (*fmt == 'X') ? "0123456789ABCDEF" : "0123456789abcdef";
            if (v == 0) dig[nd++] = '0';
            while (v) { dig[nd++] = hex[v % (unsigned long)base]; v /= (unsigned long)base; }
            if (neg) tmp[len++] = '-';
            while (nd) tmp[len++] = dig[--nd];
        } else {
            tmp[0] = '%';
            tmp[1] = *fmt;
            len = 2;
        }
        int pad = width - (int)len;
        if (!left) {
            while (pad > 0) {
                if (at + 1 < cap) b[at] = zero ? '0' : ' ';
                at++;
                pad--;
            }
        }
        for (size_t i = 0; i < len; i++) {
            if (at + 1 < cap) b[at] = s[i];
            at++;
        }
        if (left) {
            while (pad > 0) {
                if (at + 1 < cap) b[at] = ' ';
                at++;
                pad--;
            }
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
