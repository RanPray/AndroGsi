/*
 * What Android's runtime does where its system has no code compiled ahead that fits: the first program compiles into a memfd, and
 * each child of it, when that is done, moves a private copy of the memfd over its own memory while its threads go on.
 */
#define _GNU_SOURCE
#include <fcntl.h>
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
#define PAGES 1600L /* more than a page table */ 
#define SIZE (PAGES * 4096)
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
static unsigned long *base; static atomic_int moved, stop;
/* Old, new, or new with what this program wrote. */
static void *reader(void *seed) {
    unsigned x = (long)seed * 2654435761u + 1; long bad = 0;
    while (!stop) for (int i = 0; i < 500; i++) {
        int m = moved; x = x * 1664525 + 1013904223; long p = x % PAGES, w = (x >> 12) % 512; unsigned long v = ((volatile unsigned long *)base)[p * 512 + w];
        if ((v & 0xffffffff) != (unsigned long)(p * 512 + w) || v >> 32 > 3 || (m && v >> 32 < 2)) if (bad++ < 3) printf("WRONG page %ld word %ld: %lx, moved %d\n", p, w, v, m);
    }
    return (void *)bad;
}
static int child(int fd, int n) {
    pthread_t t[3]; long sum = 0; void *r;
    for (long p = n % 7; p < PAGES; p += 7) base[p * 512 + 3] = 1UL << 32 | (p * 512 + 3); /* some pages of its own */
    for (long i = 0; i < 3; i++) pthread_create(&t[i], 0, reader, (void *)(n * 10 + i));
    usleep(1000 + n * 700);
    unsigned long *m = mmap(0, SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE, fd, 0); if (m == MAP_FAILED) return 1;
    for (long p = n % 5; p < PAGES; p += 5) m[p * 512 + 9] = 3UL << 32 | (p * 512 + 9);
    /* In pieces, as there is one for each part of the boot image: some within a page table, one over whole ones. */
    for (long p = 0, k; p < PAGES; p += k) if (k = p < 100 ? 25 : PAGES - p, mremap(m + p * 512, k * 4096, k * 4096, MREMAP_MAYMOVE | MREMAP_FIXED, base + p * 512) != base + p * 512) { printf("WRONG mremap\n"); return 1; }
    moved = 1; usleep(5000); stop = 1;
    for (int i = 0; i < 3; i++) { pthread_join(t[i], &r); sum += (long)r; }
    for (long p = 0; p < PAGES; p++) if (base[p * 512 + 9] >> 32 != (p % 5 == n % 5 ? 3 : 2)) sum++;
    return !!sum;
}
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); double began = now(); int bad = 0, s, rounds = 0;
    for (; now() < began + 8; rounds++) {
        int fd = memfd_create("boot-image-methods", MFD_ALLOW_SEALING); if (ftruncate(fd, SIZE)) return 1;
        unsigned long *shared = mmap(0, SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        base = mmap(0, SIZE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        for (long i = 0; i < SIZE / 8; i++) base[i] = i;
        for (long i = 0; i < SIZE / 8; i++) shared[i] = 2UL << 32 | i;
        fcntl(fd, F_ADD_SEALS, F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_FUTURE_WRITE | F_SEAL_SEAL);
        for (int n = 0; n < 12; n++) if (!fork()) _exit(child(fd, n));
        munmap(shared, SIZE); munmap(base, SIZE); close(fd);
        while (wait(&s) > 0) if (s) { if (!bad++) printf("WRONG end %x\n", s); }
    }
    printf(bad ? "remap: FAILED, %d of %d\n" : "remap: right, %d bad of %d rounds\n", bad, rounds); reboot(RB_POWER_OFF);
}
