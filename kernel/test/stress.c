#define _GNU_SOURCE
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/eventfd.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/reboot.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#include <poll.h>
#include <spawn.h>
extern char **environ;
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
static volatile int alarms; static void al(int s) { alarms++; }
static void *thr(void *a) { long s = 0; for (int i = 0; i < 200; i++) { char *p = malloc(100000); memset(p, i, 100000); s += p[i * 7]; free(p); usleep(10); } return (void *)s; }
static int worker(int n, double end) {
    int k = 0; signal(SIGALRM, al); struct timespec t0 = {0, 100000};
    timer_t tm; struct itimerspec it = {{0, 700000}, {0, 700000}}; struct sigevent se = {.sigev_notify = SIGEV_SIGNAL, .sigev_signo = SIGALRM}; timer_create(CLOCK_MONOTONIC, &se, &tm); timer_settime(tm, 0, &it, 0);
    double f = 1.5;
    while (now() < end) {
        k++; f = f * 1.0000001; int p[2], q[2]; if (pipe(p) || pipe(q)) return 2;
        pid_t c = fork();
        if (!c) { long x; for (int i = 0; i < 50; i++) { while (read(p[0], &x, 8) != 8); x = x * 3 + 1; while (write(q[1], &x, 8) != 8); } if (k % 3 == 0) { char *a[] = {"/init", "child", 0}; execv("/init", a); _exit(9); } _exit(7); }
        for (long i = 0; i < 50; i++) { long x = i * k; while (write(p[1], &x, 8) != 8); while (read(q[0], &x, 8) != 8); if (x != i * k * 3 + 1) { printf("WRONG pipe\n"); return 3; } }
        int s; while (waitpid(c, &s, 0) != c); if (WEXITSTATUS(s) != 7) { printf("WRONG exit %x\n", s); return 4; }
        close(p[0]); close(p[1]); close(q[0]); close(q[1]);
        if (k % 5 == 0) { pthread_t t[4]; for (int i = 0; i < 4; i++) pthread_create(&t[i], 0, thr, 0); for (int i = 0; i < 4; i++) pthread_join(t[i], 0); }
        nanosleep(&t0, 0);
    }
    double g = 1.5; for (int i = 0; i < k; i++) g = g * 1.0000001; if (g != f) { printf("WRONG floating point\n"); return 5; }
    printf("worker %d: %d rounds, %d alarms\n", n, k, alarms); return 0;
}
int main(int argc, char **argv) {
    setvbuf(stdout, 0, _IONBF, 0);
    if (argc > 1) { char *p = malloc(300000); memset(p, 5, 300000); return p[299999] + 2; }
    mount("proc", "/proc", "proc", 0, 0); double b = now(); int bad = 0, s;
    for (int i = 0; i < 12; i++) if (!fork()) _exit(worker(i, b + 8));
    while (wait(&s) > 0) if (s) { bad++; printf("WRONG worker %x\n", s); }
    printf(bad ? "stress: FAILED\n" : "stress: right, %.1f s\n", now() - b); reboot(RB_POWER_OFF);
}
