#ifndef AMIGA_STDLIB_H
#define AMIGA_STDLIB_H
#include <stddef.h>
void *malloc(size_t n);
void *calloc(size_t a, size_t b);
void *realloc(void *p, size_t n);
void  free(void *p);
int   atoi(const char *s);
long  strtol(const char *s, char **end, int base);
unsigned long strtoul(const char *s, char **end, int base);
int   rand(void);
void  srand(unsigned s);
void  abort(void);
void  exit(int c);
void  qsort(void *base, size_t nmemb, size_t size,
            int (*compar)(const void *, const void *));
static inline int abs(int x) { return x < 0 ? -x : x; }
static inline const char *getenv(const char *n) { (void)n; return NULL; }
#endif
