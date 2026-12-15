#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>
#define PAGE 4096
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e6 + t.tv_nsec / 1e3; }
static unsigned long long s = 88172645463325252ULL;
static unsigned long long rnd(void) { s ^= s << 13; s ^= s >> 7; s ^= s << 17; return s; }
static int fd; static char *rooms[64]; static const long pages = 300000;
static long *at; 
/* calls x parts pages each, at the places in at[] (one a call); us a call */
static double run(int calls, int parts, long step) {
    struct iovec v[64];
    for (int i = 0; i < parts; i++) { v[i].iov_base = rooms[i]; v[i].iov_len = PAGE; }
    double t = now();
    for (int c = 0; c < calls; c++) pwritev(fd, v, parts, at[c * step] * PAGE);
    return (now() - t) / calls;
}
int main(void) {
    fd = open("f", O_RDWR | O_CREAT | O_TRUNC, 0600);
    static char buf[64 * PAGE]; memset(buf, 7, sizeof buf);
    for (int i = 0; i < 64; i++) { rooms[i] = malloc(PAGE); memset(rooms[i], i, PAGE); }
    for (long p = 0; p < pages; p += 64) pwrite(fd, buf, sizeof buf, p * PAGE);
    const int n = 20000;
    at = malloc(sizeof(long) * n);
    int shapes[] = {1, 4, 14, 55};
    for (int align = 0; align < 2; align++)
    for (int k = 0; k < 4; k++) {
        int parts = shapes[k];
        if (align && parts == 1) continue;
        for (int i = 0; i < n; i++) { at[i] = rnd() % (pages - 64); if (align) at[i] &= ~3L; }
        fsync(fd);
        double clean = run(n / 4, parts, 1);          /* pages cached and clean */
        double dirty = run(n / 4, parts, 1);          /* the same pages again, dirty */
        printf("%2d pages a call%s: clean %6.1f us a call (%5.2f a page), dirty again %5.1f us a call (%5.2f a page)\n",
               parts, align ? ", on 16K" : "        ", clean, clean / parts, dirty, dirty / parts);
    }
    /* a commit of 55 pages: one run on clean, 4 runs on clean, 55 singles dirty, one run dirty */
    close(fd); unlink("f");
    return 0;
}
