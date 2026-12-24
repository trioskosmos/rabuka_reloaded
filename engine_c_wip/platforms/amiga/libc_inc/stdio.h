#ifndef AMIGA_STDIO_H
#define AMIGA_STDIO_H
#include <stddef.h>
#include <stdarg.h>
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2
typedef void FILE;
extern FILE *stderr;
extern FILE *stdout;
int snprintf(char *buf, size_t cap, const char *fmt, ...);
int vsnprintf(char *buf, size_t cap, const char *fmt, va_list ap);
int fprintf(FILE *f, const char *fmt, ...);
int printf(const char *fmt, ...);
int fflush(FILE *f);
int puts(const char *s);
int putchar(int c);
int fputs(const char *s, FILE *f);
int fputc(int c, FILE *f);
FILE  *fopen(const char *p, const char *m);
int    fclose(FILE *f);
int    fseek(FILE *f, long off, int w);
long   ftell(FILE *f);
size_t fread(void *p, size_t sz, size_t n, FILE *f);
size_t fwrite(const void *p, size_t sz, size_t n, FILE *f);
#endif
