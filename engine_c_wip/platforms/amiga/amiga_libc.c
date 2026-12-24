/* ============================================================================
 * amiga_libc.c -- Freestanding C11 runtime for Amiga 500 (m68k-amiga-elf-gcc
 *                 -nostdlib), backed by AmigaOS exec.library (AllocMem/FreeMem)
 *                 and dos.library (Open/Read/Seek/Close).
 *
 * Allocations use MEMF_ANY (prefers Slow/Fast RAM so Chip RAM stays free for
 * the 640x256 2-bitplane display). File I/O exposes POSIX open/lseek/read/close
 * so rb_load_cdi() streams cards.bin / abilities_strings.bin / bytecode.bin /
 * gen_data.bin directly from DH0: without duplicating loader code.
 * ==========================================================================*/
#include <stddef.h>
#include <stdint.h>
#include <stdarg.h>

#include <exec/types.h>
#include <exec/memory.h>
#include <dos/dos.h>
#include <proto/exec.h>
#include <proto/dos.h>

extern struct ExecBase   *SysBase;
extern struct DosLibrary *DOSBase;

/* Forward declaration from rabuka.h (deterministic RNG). */
extern uint32_t rb_rand_u32(void);

/* ── Allocator: AllocMem/FreeMem with 8-byte size header ─────────────────── */
void *malloc(size_t n)
{
    if (n == 0) n = 1;
    ULONG total = (ULONG)((n + 8u + 7u) & ~(size_t)7u);
    ULONG *raw = (ULONG *)AllocMem(total, MEMF_ANY);
    if (!raw) return NULL;
    raw[0] = total;
    raw[1] = 0x52424B41u; /* 'RBKA' */
    return (void *)(raw + 2);
}

void *calloc(size_t a, size_t b)
{
    size_t n = a * b;
    if (n == 0) n = 1;
    ULONG total = (ULONG)((n + 8u + 7u) & ~(size_t)7u);
    ULONG *raw = (ULONG *)AllocMem(total, MEMF_ANY | MEMF_CLEAR);
    if (!raw) return NULL;
    raw[0] = total;
    raw[1] = 0x52424B41u;
    return (void *)(raw + 2);
}

void free(void *p)
{
    if (!p) return;
    ULONG *raw = ((ULONG *)p) - 2;
    ULONG total = raw[0];
    if (total > 8u && raw[1] == 0x52424B41u) {
        raw[1] = 0;
        FreeMem(raw, total);
    }
}

void *realloc(void *p, size_t n)
{
    if (!p) return malloc(n);
    if (n == 0) { free(p); return NULL; }
    ULONG *raw = ((ULONG *)p) - 2;
    size_t old_sz = (size_t)(raw[0] - 8u);
    if (n <= old_sz) return p;
    void *q = malloc(n);
    if (!q) return NULL;
    unsigned char *dst = (unsigned char *)q;
    const unsigned char *src = (const unsigned char *)p;
    for (size_t i = 0; i < old_sz; i++) dst[i] = src[i];
    free(p);
    return q;
}

/* Used by CDI_DISC_DATA loader in data.c / gen_data_cdi.c for boot blobs. */
void *cdi_sysram_alloc(size_t n)
{
    return malloc(n);
}

/* ── POSIX fd shim over AmigaOS dos.library (for rb_load_cdi) ────────────── */
#define AMIGA_MAX_FDS 8
static BPTR s_fds[AMIGA_MAX_FDS];

int open(const char *path, int flags, ...)
{
    (void)flags;
    if (!DOSBase || !path) return -1;
    /* Strip leading '/' if rb_load_cdi("") passes "/cards.bin". */
    while (*path == '/') path++;
    for (int i = 0; i < AMIGA_MAX_FDS; i++) {
        if (!s_fds[i]) {
            BPTR fh = Open((CONST_STRPTR)path, MODE_OLDFILE);
            if (!fh) return -1;
            s_fds[i] = fh;
            return i + 3;
        }
    }
    return -1;
}

int close(int fd)
{
    int idx = fd - 3;
    if (idx < 0 || idx >= AMIGA_MAX_FDS || !s_fds[idx]) return -1;
    Close(s_fds[idx]);
    s_fds[idx] = 0;
    return 0;
}

long read(int fd, void *buf, size_t count)
{
    int idx = fd - 3;
    if (idx < 0 || idx >= AMIGA_MAX_FDS || !s_fds[idx]) return -1;
    return (long)Read(s_fds[idx], buf, (LONG)count);
}

long lseek(int fd, long offset, int whence)
{
    int idx = fd - 3;
    if (idx < 0 || idx >= AMIGA_MAX_FDS || !s_fds[idx]) return -1;
    LONG mode = OFFSET_BEGINNING;
    if (whence == 1) mode = OFFSET_CURRENT;
    else if (whence == 2) mode = OFFSET_END;
    LONG prev = Seek(s_fds[idx], (LONG)offset, mode);
    if (prev < 0) return -1;
    if (mode == OFFSET_BEGINNING) return offset;
    /* Query new position */
    return (long)Seek(s_fds[idx], 0, OFFSET_CURRENT);
}

/* ── Memory / string primitives ──────────────────────────────────────────── */
__attribute__((optimize("no-tree-loop-distribute-patterns")))
void *memcpy(void *d, const void *s, size_t n)
{
    unsigned char *a = (unsigned char *)d;
    const unsigned char *b = (const unsigned char *)s;
    while (n--) *a++ = *b++;
    return d;
}

__attribute__((optimize("no-tree-loop-distribute-patterns")))
void *memmove(void *d, const void *s, size_t n)
{
    unsigned char *a = (unsigned char *)d;
    const unsigned char *b = (const unsigned char *)s;
    if (a < b) {
        while (n--) *a++ = *b++;
    } else {
        a += n; b += n;
        while (n--) *--a = *--b;
    }
    return d;
}

__attribute__((optimize("no-tree-loop-distribute-patterns")))
void *memset(void *d, int v, size_t n)
{
    unsigned char *a = (unsigned char *)d;
    unsigned char c = (unsigned char)v;
    while (n--) *a++ = c;
    return d;
}

int memcmp(const void *s1, const void *s2, size_t n)
{
    const unsigned char *a = (const unsigned char *)s1;
    const unsigned char *b = (const unsigned char *)s2;
    while (n--) {
        if (*a != *b) return (int)*a - (int)*b;
        a++; b++;
    }
    return 0;
}

void *memchr(const void *s, int c, size_t n)
{
    const unsigned char *p = (const unsigned char *)s;
    while (n--) {
        if (*p == (unsigned char)c) return (void *)p;
        p++;
    }
    return NULL;
}

size_t strlen(const char *s)
{
    size_t n = 0;
    if (!s) return 0;
    while (*s++) n++;
    return n;
}

int strcmp(const char *a, const char *b)
{
    while (*a && *a == *b) { a++; b++; }
    return (int)(unsigned char)*a - (int)(unsigned char)*b;
}

int strncmp(const char *a, const char *b, size_t n)
{
    while (n && *a && *a == *b) { a++; b++; n--; }
    return n ? (int)(unsigned char)*a - (int)(unsigned char)*b : 0;
}

int strcasecmp(const char *a, const char *b)
{
    while (*a) {
        int ca = (unsigned char)*a, cb = (unsigned char)*b;
        if (ca >= 'A' && ca <= 'Z') ca += 32;
        if (cb >= 'A' && cb <= 'Z') cb += 32;
        if (ca != cb) return ca - cb;
        a++; b++;
    }
    return -(int)(unsigned char)*b;
}

int strncasecmp(const char *a, const char *b, size_t n)
{
    while (n && *a) {
        int ca = (unsigned char)*a, cb = (unsigned char)*b;
        if (ca >= 'A' && ca <= 'Z') ca += 32;
        if (cb >= 'A' && cb <= 'Z') cb += 32;
        if (ca != cb) return ca - cb;
        a++; b++; n--;
    }
    return n ? -(int)(unsigned char)*b : 0;
}

char *strcpy(char *d, const char *s)
{
    char *r = d;
    while ((*d++ = *s++)) {}
    return r;
}

char *strncpy(char *d, const char *s, size_t n)
{
    size_t i = 0;
    while (i < n && s[i]) { d[i] = s[i]; i++; }
    while (i < n) d[i++] = 0;
    return d;
}

char *strcat(char *d, const char *s)
{
    char *r = d;
    while (*d) d++;
    while ((*d++ = *s++)) {}
    return r;
}

char *strncat(char *d, const char *s, size_t n)
{
    char *r = d;
    while (*d) d++;
    while (n-- && *s) *d++ = *s++;
    *d = 0;
    return r;
}

char *strchr(const char *s, int c)
{
    for (;; s++) {
        if (*s == (char)c) return (char *)s;
        if (!*s) return NULL;
    }
}

char *strrchr(const char *s, int c)
{
    const char *last = NULL;
    for (;; s++) {
        if (*s == (char)c) last = s;
        if (!*s) return (char *)last;
    }
}

char *strstr(const char *h, const char *n)
{
    if (!*n) return (char *)h;
    size_t nl = strlen(n);
    for (; *h; h++) {
        if (*h == *n && !memcmp(h, n, nl)) return (char *)h;
    }
    return NULL;
}

char *strpbrk(const char *s, const char *accept)
{
    for (; *s; s++) {
        for (const char *a = accept; *a; a++)
            if (*s == *a) return (char *)s;
    }
    return NULL;
}

char *strtok(char *s, const char *delim)
{
    static char *save = NULL;
    if (s) save = s;
    if (!save) return NULL;
    while (*save && strchr(delim, *save)) save++;
    if (!*save) { save = NULL; return NULL; }
    char *tok = save;
    while (*save && !strchr(delim, *save)) save++;
    if (*save) *save++ = '\0';
    else save = NULL;
    return tok;
}

int atoi(const char *s)
{
    int sign = 1, v = 0;
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') s++;
    if (*s == '-') { sign = -1; s++; }
    else if (*s == '+') s++;
    while (*s >= '0' && *s <= '9') { v = v * 10 + (*s - '0'); s++; }
    return sign * v;
}

long strtol(const char *s, char **end, int base)
{
    int sign = 1;
    long v = 0;
    while (*s == ' ' || *s == '\t') s++;
    if (*s == '-') { sign = -1; s++; }
    else if (*s == '+') s++;
    if (base == 0) {
        if (s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) { base = 16; s += 2; }
        else base = 10;
    } else if (base == 16 && s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) {
        s += 2;
    }
    while (*s) {
        int d = -1;
        if (*s >= '0' && *s <= '9') d = *s - '0';
        else if (*s >= 'a' && *s <= 'f') d = *s - 'a' + 10;
        else if (*s >= 'A' && *s <= 'F') d = *s - 'A' + 10;
        if (d < 0 || d >= base) break;
        v = v * base + d;
        s++;
    }
    if (end) *end = (char *)s;
    return sign * v;
}

unsigned long strtoul(const char *s, char **end, int base)
{
    return (unsigned long)strtol(s, end, base);
}

static uint32_t s_amiga_rng = 0x52424B41u;
int rand(void)
{
    uint32_t x = s_amiga_rng;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    s_amiga_rng = x;
    return (int)(x & 0x7FFFFFFFu);
}
void srand(unsigned s) { s_amiga_rng = s ? (uint32_t)s : 0x52424B41u; }
void abort(void) { for (;;) {} }
void exit(int c) { (void)c; for (;;) {} }

/* Insertion sort for small/medium arrays (no recursion, tiny stack). */
void qsort(void *base, size_t nmemb, size_t size,
           int (*compar)(const void *, const void *))
{
    unsigned char *arr = (unsigned char *)base;
    unsigned char tmp[64];
    for (size_t i = 1; i < nmemb; i++) {
        size_t j = i;
        while (j > 0 && compar(arr + (j - 1) * size, arr + j * size) > 0) {
            unsigned char *a = arr + (j - 1) * size;
            unsigned char *b = arr + j * size;
            size_t left = size;
            while (left > 0) {
                size_t chunk = left < sizeof(tmp) ? left : sizeof(tmp);
                memcpy(tmp, a, chunk);
                memcpy(a, b, chunk);
                memcpy(b, tmp, chunk);
                a += chunk; b += chunk; left -= chunk;
            }
            j--;
        }
    }
}

/* ── Minimal vsnprintf / snprintf ────────────────────────────────────────── */
int vsnprintf(char *buf, size_t cap, const char *fmt, va_list ap)
{
    size_t pos = 0;
    #define EMIT(ch) do { if (cap && pos + 1 < cap) buf[pos] = (ch); pos++; } while (0)
    for (; *fmt; fmt++) {
        if (*fmt != '%') { EMIT(*fmt); continue; }
        fmt++;
        int pad_zero = 0, left_align = 0, width = 0, prec = -1, is_long = 0;
        while (*fmt == '-' || *fmt == '0' || *fmt == '+' || *fmt == ' ') {
            if (*fmt == '-') left_align = 1;
            else if (*fmt == '0') pad_zero = 1;
            fmt++;
        }
        if (*fmt == '*') { width = va_arg(ap, int); fmt++; }
        else while (*fmt >= '0' && *fmt <= '9') { width = width * 10 + (*fmt - '0'); fmt++; }
        if (*fmt == '.') {
            fmt++; prec = 0;
            if (*fmt == '*') { prec = va_arg(ap, int); fmt++; }
            else while (*fmt >= '0' && *fmt <= '9') { prec = prec * 10 + (*fmt - '0'); fmt++; }
        }
        while (*fmt == 'l' || *fmt == 'z' || *fmt == 'h') {
            if (*fmt == 'l') is_long++;
            fmt++;
        }
        if (!*fmt) break;
        if (*fmt == '%') { EMIT('%'); continue; }
        if (*fmt == 'c') { EMIT((char)va_arg(ap, int)); continue; }
        if (*fmt == 's') {
            const char *s = va_arg(ap, const char *);
            if (!s) s = "(null)";
            int sl = (int)strlen(s);
            if (prec >= 0 && sl > prec) sl = prec;
            int pad = width > sl ? width - sl : 0;
            if (!left_align) while (pad-- > 0) EMIT(' ');
            for (int i = 0; i < sl; i++) EMIT(s[i]);
            if (left_align) while (pad-- > 0) EMIT(' ');
            continue;
        }
        if (*fmt == 'd' || *fmt == 'i' || *fmt == 'u' || *fmt == 'x' || *fmt == 'X' || *fmt == 'p') {
            unsigned long uv = 0;
            int neg = 0;
            int base = (*fmt == 'x' || *fmt == 'X' || *fmt == 'p') ? 16 : 10;
            const char *digs = (*fmt == 'X') ? "0123456789ABCDEF" : "0123456789abcdef";
            if (*fmt == 'd' || *fmt == 'i') {
                long sv = (is_long >= 2) ? (long)va_arg(ap, long long)
                        : (is_long ? va_arg(ap, long) : (long)va_arg(ap, int));
                if (sv < 0) { neg = 1; uv = (unsigned long)(-sv); }
                else uv = (unsigned long)sv;
            } else if (*fmt == 'p') {
                uv = (unsigned long)(uintptr_t)va_arg(ap, void *);
            } else {
                uv = (is_long >= 2) ? (unsigned long)va_arg(ap, unsigned long long)
                   : (is_long ? va_arg(ap, unsigned long) : (unsigned long)va_arg(ap, unsigned int));
            }
            char tmp[24];
            int n = 0;
            if (uv == 0) tmp[n++] = '0';
            else while (uv) { tmp[n++] = digs[uv % (unsigned)base]; uv /= (unsigned)base; }
            int total = n + (neg ? 1 : 0);
            int pad = width > total ? width - total : 0;
            if (!left_align && !pad_zero) while (pad-- > 0) EMIT(' ');
            if (neg) EMIT('-');
            if (!left_align && pad_zero) while (pad-- > 0) EMIT('0');
            while (n--) EMIT(tmp[n]);
            if (left_align) while (pad-- > 0) EMIT(' ');
            continue;
        }
    }
    if (cap) buf[pos < cap ? pos : cap - 1] = '\0';
    #undef EMIT
    return (int)pos;
}

int snprintf(char *buf, size_t cap, const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt);
    int r = vsnprintf(buf, cap, fmt, ap);
    va_end(ap);
    return r;
}

/* Unused table-verification symbols referenced by data.c under CDI_DISC_DATA */
const uint32_t RBKA_STRINGS_TABLE_LEN = 0;
const uint32_t RBKA_STRINGS_FNV[1] = {0};

/* No-op stdio stubs for any unelided references. */
void *stderr = NULL;
void *stdout = NULL;
int fprintf(void *f, const char *fmt, ...) { (void)f; (void)fmt; return 0; }
int printf(const char *fmt, ...) { (void)fmt; return 0; }
int fflush(void *f) { (void)f; return 0; }
int puts(const char *s) { (void)s; return 0; }
int putchar(int c) { return c; }
int fputs(const char *s, void *f) { (void)s; (void)f; return 0; }
int fputc(int c, void *f) { (void)f; return c; }
void  *fopen(const char *p, const char *m) { (void)p; (void)m; return NULL; }
int    fclose(void *f) { (void)f; return 0; }
int    fseek(void *f, long off, int w) { (void)f; (void)off; (void)w; return -1; }
long   ftell(void *f) { (void)f; return -1; }
size_t fread(void *p, size_t sz, size_t n, void *f) { (void)p; (void)sz; (void)n; (void)f; return 0; }
size_t fwrite(const void *p, size_t sz, size_t n, void *f) { (void)p; (void)sz; (void)n; (void)f; return 0; }
