// What a program with several threads must be able to rely on, and how much they run at once.
#define _GNU_SOURCE
#include <pthread.h>
#include <setjmp.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/reboot.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
static atomic_int stop; static _Thread_local sigjmp_buf out; static int bad;
static void fault(int s) { siglongjmp(out, 1); }
#define CHECK(c, ...) do { if (!(c)) { bad++; printf("WRONG: " __VA_ARGS__); printf("\n"); } } while (0)
static void *spin(void *a) { volatile unsigned long x = 1; for (long i = 0; i < (long)a; i++) x = x * 6364136223846793005UL + 1; return 0; }
static double run(int n, long work) {
    pthread_t t[16]; double b = now();
    for (int i = 0; i < n; i++) pthread_create(&t[i], 0, spin, (void *)work);
    for (int i = 0; i < n; i++) pthread_join(t[i], 0);
    return now() - b;
}
// Writes to an address that comes and goes.
static char *volatile where;
static void *writer(void *a) {
    signal(SIGSEGV, fault);
    while (!stop) { if (sigsetjmp(out, 1)) continue; for (;;) { if (stop) return 0; *(volatile int *)where = 0xbad; } }
    return 0;
}
static volatile long *count;
static void *counter(void *a) { while (!stop) __atomic_fetch_add(&count[(long)a], 1, __ATOMIC_RELAXED); return 0; }
static pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER; static long shared;
static void *locked(void *a) { for (int i = 0; i < 20000; i++) { pthread_mutex_lock(&m); shared++; pthread_mutex_unlock(&m); } return 0; }
static __thread int mine;
static void *tls(void *a) { for (int i = 0; i < 20000; i++) { mine = (int)(long)a * 100000 + i; if (i % 64 == 0) getppid(); if (mine != (int)(long)a * 100000 + i) return (void *)1; } return 0; }
static void *pages(void *a) {
    for (int i = 0; i < 1000; i++) {
        int n = 1 + (i * 7 + (long)a) % 9; long *p = mmap(0, n * 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        for (int k = 0; k < n; k++) p[k * 512] = (long)a * 1000003 + i + k;
        for (int k = 0; k < n; k++) if (p[k * 512] != (long)a * 1000003 + i + k) return (void *)1;
        munmap(p, n * 4096);
    }
    return 0;
}
// The clock is the same for all threads: none sees a time before one that another has seen.
static atomic_llong seen; static atomic_int back;
static void *clocks(void *a) {
    for (int i = 0; i < 100000; i++) {
        long long before = seen, t; struct timespec n; clock_gettime(CLOCK_MONOTONIC, &n); t = n.tv_sec * 1000000000LL + n.tv_nsec;
        if (t < before) back++;
        while (before < t && !atomic_compare_exchange_weak(&seen, &before, t)) ;
    }
    return 0;
}
// Where an unknown instruction is, Android 17's compiled code has to be told.
void unknown(void);
#ifdef __aarch64__
asm(".globl unknown\nunknown: udf #1");
#else
asm(".globl unknown\nunknown: ud2");
#endif
static void *at;
static void illegal(int s, siginfo_t *i, void *u) { at = i->si_addr; siglongjmp(out, 1); }
int main(int argc, char **argv) {
    setvbuf(stdout, 0, _IONBF, 0);
    if (getpid() == 1) { mount("proc", "/proc", "proc", 0, 0); if (fork()) { while (wait(0) > 0) ; reboot(RB_POWER_OFF); } }
    printf("CPUs: %ld\n", sysconf(_SC_NPROCESSORS_ONLN));
    long work = 1 << 24; double one; do { work *= 2; one = run(1, work); } while (one < 0.3);
    double four = run(4, work); printf("one thread %.3f s, four at once %.3f s: %.2f times the work\n", one, four, 4 * one / four);
    pthread_t t[8]; void *r;
    for (long i = 0; i < 4; i++) pthread_create(&t[i], 0, locked, (void *)i);
    for (int i = 0; i < 4; i++) pthread_join(t[i], 0);
    CHECK(shared == 80000, "a mutex: %ld", shared);
    for (long i = 0; i < 6; i++) pthread_create(&t[i], 0, tls, (void *)i);
    for (int i = 0; i < 6; i++) { pthread_join(t[i], &r); CHECK(!r, "thread-local memory"); }
    double b = now();
    pages((void *)9); printf("1000 mmaps: %.3f s, ", now() - b); b = now();
    for (long i = 0; i < 4; i++) pthread_create(&t[i], 0, pages, (void *)i);
    for (int i = 0; i < 4; i++) { pthread_join(t[i], &r); CHECK(!r, "a page was not ours"); }
    printf("4 x 1000 at once: %.3f s\n", now() - b);
    b = now(); clocks(0); printf("the clock: %.2f us\n", (now() - b) * 10);
    for (int i = 0; i < 4; i++) pthread_create(&t[i], 0, clocks, 0);
    for (int i = 0; i < 4; i++) pthread_join(t[i], 0);
    CHECK(!back, "%d times before another thread's", back);
    struct timespec r1, r2; time_t s = time(0); clock_gettime(CLOCK_REALTIME, &r1); syscall(SYS_clock_gettime, CLOCK_REALTIME, &r2);
    CHECK(r2.tv_sec - s < 2 && r2.tv_sec - r1.tv_sec < 2, "the clock and the kernel's: %ld, %ld", (long)r1.tv_sec, (long)r2.tv_sec);
    // A page that was unmapped belongs to someone else at once.
    where = (char *)0x40000000; stop = 0;
    for (int i = 0; i < 3; i++) pthread_create(&t[i], 0, writer, 0);
    int lost = 0; b = now();
    for (int i = 0; i < 1500; i++) {
        mmap(where, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED, -1, 0); *(volatile int *)where = 1;
        for (double e = now() + 50e-6; now() < e;) ;
        munmap(where, 4096);
        int *p = mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); memset(p, 0x55, 4096);
        for (double e = now() + 50e-6; now() < e;) ;
        for (int k = 0; k < 1024; k++) if (p[k] != 0x55555555) { lost++; break; }
        munmap(p, 4096);
    }
    stop = 1; for (int i = 0; i < 3; i++) pthread_join(t[i], 0);
    CHECK(!lost, "%d of 1500 pages changed by a thread that had lost them", lost); printf("unmapping: %.3f s\n", now() - b);
    // What a fork copied stays as it was.
    count = mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); stop = 0;
    for (long i = 0; i < 3; i++) pthread_create(&t[i], 0, counter, (void *)i);
    int leaks = 0;
    for (int i = 0; i < 200; i++) {
        pid_t p = fork();
        if (!p) { long a = count[0], c = count[1]; for (double e = now() + 300e-6; now() < e;) ; _exit(count[0] != a || count[1] != c); }
        int s; waitpid(p, &s, 0); if (s) leaks++;
    }
    stop = 1; for (int i = 0; i < 3; i++) pthread_join(t[i], 0);
    CHECK(!leaks, "%d of 200 forks saw the parent go on", leaks);
    struct sigaction sa = {.sa_sigaction = illegal, .sa_flags = SA_SIGINFO};
    sigaction(SIGILL, &sa, 0);
    if (!sigsetjmp(out, 1)) unknown();
    CHECK(at == (void *)unknown, "an unknown instruction at %p, not %p", at, (void *)unknown);
    // Android 16 asks a memfd what ashmem answered: its size.
    int fd = memfd_create("a", MFD_ALLOW_SEALING);
    CHECK(!ftruncate(fd, 4096) && ioctl(fd, _IO(0x77, 4)) == 4096, "a memfd has no size for ashmem");
    CHECK(!ioctl(fd, _IOW(0x77, 5, unsigned long), PROT_READ) && ioctl(fd, _IO(0x77, 6)) == (PROT_READ | PROT_EXEC), "a memfd for reading can be written");
    // More pages apart from each other than the host allows a process mappings (65530).
    enum { MANY = 80000 }; b = now();
    char *big = mmap(0, MANY * 8192L, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    for (int i = 0; i < MANY; i++) *(int *)(big + i * 8192L) = i;
    int wrong = 0; for (int i = 0; i < MANY; i++) wrong += *(int *)(big + i * 8192L) != i;
    CHECK(!wrong, "%d of %d pages", wrong, MANY); printf("%d pages apart: %.3f s\n", MANY, now() - b);
    printf(bad ? "threads: FAILED\n" : "threads: right\n");
    return bad;
}
