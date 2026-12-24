#ifndef AMIGA_UNISTD_H
#define AMIGA_UNISTD_H
#include <stddef.h>
typedef long ssize_t;
typedef long off_t;
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2
int  close(int fd);
long read(int fd, void *buf, size_t count);
long lseek(int fd, long offset, int whence);
#endif
