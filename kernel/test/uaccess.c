/*
 * The kernel writes into a program's memory (read(), a futex) while another thread of it gives that memory back. What was given back
 * is soon somebody else's: a program that takes fresh memory all the time sees whether the kernel still writes there.
 */
#define _GNU_SOURCE
#include <errno.h>
#include <linux/futex.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/reboot.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#define PAGES 1536L /* three page tables */
#define SIZE (PAGES * 4096)
#define THEIRS 0xEEEEEEEEEEEEEEEEul
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
static char *base; static int file; static atomic_int stop;
static void *reads(void *seed) {
    unsigned x = (long)seed * 2654435761u + 1; long n = 0;
    while (!stop) {
        x = x * 1664525 + 1013904223; char *at = base + x % (PAGES - 1) * 4096;
        /* Where nothing is mapped just now this fails, which is right. */
        if (pread(file, at + (x >> 20 & 2040), 4096, 0) > 0) n++;
        syscall(SYS_futex, at, FUTEX_WAKE_OP, 1, 1, at + 64, FUTEX_OP(FUTEX_OP_SET, 0xEEE, FUTEX_OP_CMP_EQ, 0));
    }
    return (void *)n;
}
static void *gives(void *unused) {
    for (unsigned n = 0; !stop; n++) {
        if (n % 3) madvise(base, SIZE, MADV_DONTNEED);
        else mmap(base, SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0);
    }
    return unused;
}
static int other(int tag) {
    long bad = 0, rounds = 0;
    for (double end = now() + 9; now() < end; rounds++) {
        unsigned long *m = mmap(0, 128 * 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        for (long i = 0; i < 128 * 512; i++) { if (m[i] && bad++ < 2) printf("WRONG fresh word %ld: %lx\n", i, m[i]); m[i] = (unsigned long)tag << 32 | i; }
        for (long i = 0; i < 128 * 512; i++) if (m[i] != ((unsigned long)tag << 32 | i) && bad++ < 4) printf("WRONG word %ld: %lx\n", i, m[i]);
        munmap(m, 128 * 4096);
    }
    return !!bad;
}
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); double began = now(); int bad = 0, s; pthread_t t[3], g; long n = 0; void *r;
    file = memfd_create("x", 0); unsigned long w[512]; for (int i = 0; i < 512; i++) w[i] = THEIRS; if (write(file, w, 4096) != 4096) return 1;
    for (int i = 1; i <= 3; i++) if (!fork()) _exit(other(i));
    base = mmap(0, SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    for (long i = 0; i < 3; i++) pthread_create(&t[i], 0, reads, (void *)i);
    pthread_create(&g, 0, gives, 0);
    while (now() < began + 8) usleep(100000);
    stop = 1; pthread_join(g, 0); for (int i = 0; i < 3; i++) { pthread_join(t[i], &r); n += (long)r; }
    while (wait(&s) > 0) if (s) { bad++; printf("WRONG end %x\n", s); }
    if (n < 1000) bad++;
    printf(bad ? "uaccess: FAILED, %d; %ld reads\n" : "uaccess: right, %d bad; %ld reads\n", bad, n); reboot(RB_POWER_OFF);
}
