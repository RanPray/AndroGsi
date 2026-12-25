// TEMPORARY: what libselinux says, and why.
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>
static int k;
static void say(const char* f, ...) { char b[900]; va_list a; va_start(a, f); int n = snprintf(b, 20, "<2>ask: "); n += vsnprintf(b + n, 800, f, a); va_end(a); if (b[n-1] != '\n') b[n++] = '\n'; write(k, b, n); }
static int log_cb(int type, const char* f, ...) { char b[700]; va_list a; va_start(a, f); vsnprintf(b, 700, f, a); va_end(a); say("log %d: %s", type, b); return 0; }
union cb { int (*log)(int, const char*, ...); void* p; };
int main() {
    k = open("/dev/kmsg", O_WRONLY);
    void* l = dlopen("libselinux.so", RTLD_NOW);
    if (!l) { say("%s", dlerror()); return 1; }
    int (*check)(const char*, const char*, const char*, const char*, void*) = dlsym(l, "selinux_check_access");
    void (*set)(int, union cb) = dlsym(l, "selinux_set_callback");
    int (*enforce)(void) = dlsym(l, "security_getenforce");
    union cb c; c.log = log_cb; set(0, c);
    int s = open("/sys/fs/selinux/status", O_RDONLY);
    unsigned* m = mmap(0, 4096, PROT_READ, MAP_SHARED, s, 0);
    if (m != MAP_FAILED) say("status version %u sequence %u enforcing %u policyload %u deny_unknown %u", m[0], m[1], m[2], m[3], m[4]); else say("status mmap %s", strerror(errno));
    say("getenforce %d", enforce());
    const char* t[] = {"init_mnt_ns_prop", "use_memfd_prop", "exported_default_prop", "default_prop", "debug_prop", "cold_boot_done_prop"};
    for (int i = 0; i < 12; i++) { char b[100]; sprintf(b, "u:object_r:%s:s0", t[i % 6]); errno = 0; int r = check("u:r:init:s0", b, "property_service", "set", 0); say("%s: %d %s", t[i % 6], r, strerror(errno)); }
}
