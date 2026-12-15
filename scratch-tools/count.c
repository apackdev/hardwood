// SCRATCH: counts a process's file writes, as the door's counting side does: a call that begins on a 4 KiB bound and
// is whole pages long is the data file's; any other (to a descriptor past 2) is a record, LMDB's meta page here.
#include <stdatomic.h>
#include <stdio.h>
#include <sys/uio.h>
#include <unistd.h>
static _Atomic unsigned long records, calls, bytes;
static void counted(int fd, off_t at, size_t len) {
    if (fd <= 2) return;
    if (at % 4096 == 0 && len % 4096 == 0 && len > 0) { calls++; bytes += len; }
    else if (++records % 500 == 0) {
        char line[160];
        int n = snprintf(line, sizeof line, "counted %d records %lu calls %lu bytes %lu\n", getpid(), (unsigned long)records, (unsigned long)calls, (unsigned long)bytes);
        write(2, line, n);
    }
}
static size_t of(const struct iovec *iov, int cnt) { size_t n = 0; for (int i = 0; i < cnt; i++) n += iov[i].iov_len; return n; }
ssize_t c_pwrite(int fd, const void *b, size_t n, off_t at) { counted(fd, at, n); return pwrite(fd, b, n, at); }
ssize_t c_pwritev(int fd, const struct iovec *iov, int cnt, off_t at) { counted(fd, at, of(iov, cnt)); return pwritev(fd, iov, cnt, at); }
ssize_t c_write(int fd, const void *b, size_t n) { counted(fd, lseek(fd, 0, SEEK_CUR), n); return write(fd, b, n); }
ssize_t c_writev(int fd, const struct iovec *iov, int cnt) { counted(fd, lseek(fd, 0, SEEK_CUR), of(iov, cnt)); return writev(fd, iov, cnt); }
#define INTERPOSE(new, old) __attribute__((used)) static struct { const void *n, *o; } i_##old __attribute__((section("__DATA,__interpose"))) = { (const void *)new, (const void *)old };
INTERPOSE(c_pwrite, pwrite) INTERPOSE(c_pwritev, pwritev) INTERPOSE(c_write, write) INTERPOSE(c_writev, writev)
__attribute__((destructor)) static void last(void) {
    char line[160];
    int n = snprintf(line, sizeof line, "counted %d records %lu calls %lu bytes %lu\n", getpid(), (unsigned long)records, (unsigned long)calls, (unsigned long)bytes);
    write(2, line, n);
}
