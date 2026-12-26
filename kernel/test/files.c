/*
 * Folders, files, copies of them by the kernel and mapped files, from many processes at once: what a system does all the time while
 * it starts. On the disk ubda where there is one, with ext4 on it, and otherwise in memory.
 */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/mount.h>
#include <sys/sendfile.h>
#include <sys/sysmacros.h>
#include <sys/reboot.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
static volatile int alarms; static void al(int s) { alarms++; }
static int wrong(const char *what, long a, long b) { printf("WRONG %s: %ld, not %ld (errno %d)\n", what, a, b, errno); return 1; }
#define FILES 40
static int count(const char *d) { DIR *f = opendir(d); struct dirent *e; int n = 0; if (!f) return -1; while ((e = readdir(f))) n += e->d_name[0] != '.'; closedir(f); return n; }
static int check(const char *d, int r) {
    char p[300]; long bad = 0;
    for (int i = 0; i < FILES; i++) {
        sprintf(p, "%s/file.number.%d", d, i); int f = open(p, O_RDONLY | O_CLOEXEC); if (f < 0) return wrong("open", i, 0);
        struct stat s; fstat(f, &s); long len = 5000 + i * 977; if (s.st_size != len) return wrong("size", s.st_size, len);
        unsigned char *m = mmap(0, len, PROT_READ, i & 1 ? MAP_SHARED : MAP_PRIVATE, f, 0); close(f); if (m == MAP_FAILED) return wrong("mmap", i, 0);
        for (long k = 0; k < len; k += 61) bad += m[k] != (unsigned char)(k * 7 + i + r); munmap(m, len);
        if (bad) return wrong("bytes of a mapped file", bad, 0);
    }
    return 0;
}
struct job { const char *d; int r, bad; }; static void *thr(void *a) { struct job *j = a; j->bad = check(j->d, j->r); return 0; }
static int worker(int w, double end) {
    char d[32], p[300]; static unsigned char b[60000]; int r = 0, s;
    signal(SIGALRM, al); timer_t tm; struct itimerspec it = {{0, 900000}, {0, 900000}}; struct sigevent se = {.sigev_notify = SIGEV_SIGNAL, .sigev_signo = SIGALRM};
    timer_create(CLOCK_MONOTONIC, &se, &tm); timer_settime(tm, 0, &it, 0); sprintf(d, "/disk/d%d", w);
    for (; now() < end; r++) {
        if (mkdir(d, 0700)) return wrong("mkdir", w, 0);
        for (int i = 0; i < FILES; i++) {
            long len = 5000 + i * 977; for (long k = 0; k < len; k++) b[k] = k * 7 + i + r;
            sprintf(p, "%s/file.number.%d", d, i); int f = open(p, O_CREAT | O_EXCL | O_RDWR | O_CLOEXEC, 0600); if (f < 0) return wrong("create", i, 0);
            if (write(f, b, len) != len) return wrong("write", i, 0); if (i % 5 == 4) fsync(f);
            if (i % 3) { /* as a copy that the kernel makes, in place of the first one */
                char q[300]; sprintf(q, "%s/.copy", d); int g = open(q, O_CREAT | O_EXCL | O_RDWR | O_CLOEXEC, 0600); long n = 0, m = 1; loff_t at = 0; off_t from = 0;
                while (n < len && m > 0) { m = i % 3 == 1 ? copy_file_range(f, &at, g, 0, len - n, 0) : sendfile(g, f, &from, len - n); if (m > 0) n += m; else if (m < 0 && errno == EINTR) m = 1; }
                if (n != len) return wrong("a copy", n, len); close(g); if (rename(q, p)) return wrong("rename", i, 0);
            }
            close(f);
        }
        if ((s = count(d)) != FILES) return wrong("names in a folder", s, FILES);
        pid_t c = fork(); if (!c) _exit(count(d) != FILES || check(d, r)); while (waitpid(c, &s, 0) != c); if (s) return wrong("a child", s, 0);
        pthread_t t[3]; struct job j[3]; for (int i = 0; i < 3; i++) { j[i] = (struct job){d, r, 0}; pthread_create(&t[i], 0, thr, &j[i]); }
        for (int i = 0; i < 3; i++) { pthread_join(t[i], 0); if (j[i].bad) return 1; }
        DIR *f = opendir(d); struct dirent *e; int n = 0; while ((e = readdir(f))) if (e->d_name[0] != '.') { sprintf(p, "%s/%s", d, e->d_name); if (unlink(p)) return wrong("unlink", n, 0); n++; } closedir(f);
        if (n != FILES) return wrong("names while they go", n, FILES); if (rmdir(d)) return wrong("rmdir", n, 0);
    }
    printf("files, worker %d: %d rounds, %d alarms\n", w, r, alarms); return 0;
}
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); mkdir("/disk", 0755); mknod("/dev/ubda", S_IFBLK | 0600, makedev(98, 0));
    printf("files on %s\n", mount("/dev/ubda", "/disk", "ext4", 0, 0) ? "no disk" : "a disk"); double b = now(); int bad = 0, s;
    for (int i = 0; i < 10; i++) if (!fork()) _exit(worker(i, b + 8));
    while (wait(&s) > 0) if (s) bad++;
    printf(bad ? "files: FAILED\n" : "files: right, %.1f s\n", now() - b); reboot(RB_POWER_OFF);
}
