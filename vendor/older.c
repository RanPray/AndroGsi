// What the programs from Android 17 ask of the system that an older one does not have, in front of its own libraries (LD_PRELOAD).
// And the other way: Android 15 and 16 end their key store when KeyMint says it is newer than they are. It says 3, Android 14's, which
// every later one still takes; the calls themselves are the same.
#include <dlfcn.h>
#include <stdint.h>
#include <string.h>

// It names calls for traces, nothing more.
void AIBinder_Class_setTransactionCodeToFunctionNameMap(void* c, const char** names, unsigned long n) {}

typedef int (*transact)(void* binder, uint32_t code, const void* in, void* out);
static transact keymint;
extern void* AStatus_newOk(void);
extern void AStatus_delete(void*);
extern int AParcel_writeStatusHeader(void*, const void*);
extern int AParcel_writeInt32(void*, int32_t);

static int answer(void* binder, uint32_t code, const void* in, void* out) {
    if (code != 0x00ffffff) return keymint(binder, code, in, out);  // getInterfaceVersion()
    void* ok = AStatus_newOk();
    int e = AParcel_writeStatusHeader(out, ok);
    AStatus_delete(ok);
    return e ? e : AParcel_writeInt32(out, 3);
}

void* AIBinder_Class_define(const char* name, void* create, void* destroy, transact t) {
    void* (*define)(const char*, void*, void*, transact) = dlsym(RTLD_NEXT, "AIBinder_Class_define");
    if (!strcmp(name, "android.hardware.security.keymint.IKeyMintDevice")) { keymint = t; t = answer; }
    return define(name, create, destroy, t);
}
