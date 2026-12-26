/*
 * Less memory than the programs use: the kernel takes pages of files back all the time while programs read them, and gives them to
 * others. A page that a program still sees after that holds somebody else's data. Needs the disk ubda, with ext4 on it. With several
 * GB of memory it is all of that memory instead, filled by a few programs: whether each page is there, and only once.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/reboot.h>
#include <sys/stat.h>
#include <sys/sysinfo.h>
#include <sys/syscall.h>
#include <sys/sysmacros.h>
#include <sys/uio.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#define PAGES 50000L /* of the file: 200 MB */
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
static double end; static unsigned *file;
static void *reader(void *seed) {
    unsigned x = (long)seed * 2654435761u + 1; long bad = 0;
    while (now() < end) for (int i = 0; i < 2000; i++) {
        x = x * 1664525 + 1013904223; long p = i % 4 ? x % PAGES : (x >> 8) % 3000; /* some of them again and again */
        unsigned v = ((volatile unsigned *)file)[p * 1024 + x % 1024]; if (v != (unsigned)p * 1024 + x % 1024) { if (!bad++) printf("WRONG page %ld: %x\n", p, v); }
    }
    return (void *)bad;
}
/* As a phone's maker does with apps in the background: their pages have to go, whatever they do at the moment. */
static void pusher(const int *pids, int n) {
    long done = 0; int fd[8]; for (int i = 0; i < n; i++) fd[i] = syscall(SYS_pidfd_open, pids[i], 0);
    while (now() < end) for (int i = 0; i < n; i++) {
        for (long at = 0; at < PAGES; at += 5000) { struct iovec v = {(char *)file + at * 4096, 5000 * 4096}; if (syscall(SYS_process_madvise, fd[i], &v, 1, MADV_PAGEOUT, 0) > 0) done++; }
        struct iovec text = {(void *)((unsigned long)now & -4096L), 65536}; if (syscall(SYS_process_madvise, fd[i], &text, 1, MADV_PAGEOUT, 0) > 0) done++;
        usleep(3000);
    }
    printf("pushed out %ld times\n", done);
}
/* Memory of its own that comes and goes, for which the files have to make room. */
static void *writer(void *seed) {
    long bad = 0, n = 0;
    while (now() < end) {
        long len = (1 + (n++ + (long)seed) % 8) << 20; unsigned *m = mmap(0, len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); if (m == MAP_FAILED) continue;
        for (long i = 0; i < len / 4; i += 512) m[i] = i ^ n; usleep(2000);
        for (long i = 0; i < len / 4; i += 512) if (m[i] != (unsigned)(i ^ n)) { if (!bad++) printf("WRONG own memory\n"); }
        munmap(m, len);
    }
    return (void *)bad;
}
/* A fifth of all memory. */
static int filler(long seed, long len) {
    unsigned long *m = mmap(0, len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); long bad = 0; if (m == MAP_FAILED) return 1;
    for (int round = 0; round < 2; round++) {
        for (long i = 0; i < len / 8; i += 512) m[i] = i * 8 + (seed + round) * 0x100000001UL;
        while (now() < end + round * 8) usleep(10000); /* the others are done too */
        for (long i = 0; i < len / 8; i += 512) if (m[i] != i * 8 + (seed + round) * 0x100000001UL && !bad++) printf("WRONG memory of %ld at %lx: %lx\n", seed, i * 8, m[i]);
    }
    return !!bad;
}
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); struct sysinfo in; sysinfo(&in); int bad = 0, s;
    if (in.totalram >> 31) {
        double b = now(); end = b + 8; for (long p = 1; p <= 4; p++) if (!fork()) _exit(filler(p, in.totalram / 5 & -4096L));
        while (wait(&s) > 0) if (s) { bad++; printf("WRONG end %x\n", s); }
        printf(bad ? "memory: FAILED\n" : "memory: right, %.1f s\n", now() - b); reboot(RB_POWER_OFF);
    }
    mkdir("/disk", 0755); mknod("/dev/ubda", S_IFBLK | 0600, makedev(98, 0)); mount("/dev/ubda", "/disk", "ext4", 0, 0);
    int f = open("/disk/big", O_CREAT | O_RDWR, 0600); static unsigned b[256 * 1024];
    for (long at = 0; at < PAGES * 1024; at += 256 * 1024) { for (long i = 0; i < 256 * 1024; i++) b[i] = at + i; if (write(f, b, sizeof(b)) != sizeof(b)) { printf("WRONG disk %d\n", errno); break; } }
    file = mmap(0, PAGES * 4096, PROT_READ, MAP_SHARED, f, 0); double began = now(); end = began + 12;
    int pids[6]; for (long p = 0; p < 6; p++) if (!(pids[p] = fork())) {
        pthread_t t[4]; long sum = 0; void *r; int threads = p % 2 ? 4 : 1;
        for (long i = 0; i < threads; i++) pthread_create(&t[i], 0, i == 3 ? writer : reader, (void *)(p * 10 + i));
        for (int i = 0; i < threads; i++) { pthread_join(t[i], &r); sum += (long)r; }
        if (sum) printf("WRONG program %ld: %ld times\n", p, sum); _exit(!!sum);
    }
    if (!fork()) { pusher(pids, 6); _exit(0); }
    while (wait(&s) > 0) if (s) { bad++; printf("WRONG end %x\n", s); }
    printf(bad ? "memory: FAILED\n" : "memory: right, %.1f s\n", now() - began); reboot(RB_POWER_OFF);
}
