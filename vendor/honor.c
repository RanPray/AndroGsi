// MagicOS asks Honor's own hardware service for what the factory wrote into the phone, and its system server ends when there is none.
// This one knows nothing: every answer is "no result". On other systems it leaves at once.
#include <android/binder_ibinder.h>
#include <android/binder_parcel.h>
#include <android/binder_status.h>
#include <dlfcn.h>
#include <stdio.h>
#include <unistd.h>


#define NAME "vendor.honor.hardware.hwfactoryinterface.IHwFactoryInterface"

static void* made(void* a) { return a; }
static void gone(void* a) { (void)a; }

// The call's answer after the first number: s a text, b bytes, i a number; - is a plain number without a parcelable around it.
static const char* kind(transaction_code_t c) {
    switch (c) {
        case 2: case 3: case 10: return "ss";
        case 4: case 6: case 7: case 8: case 11: case 14: case 16: case 17: case 19: case 25: case 31: case 32: case 33: case 42: return "s";
        case 35: case 36: return "b";
        case 41: return "ii";
        default: return c >= 43 && c <= 52 ? "s" : "-";
    }
}

static binder_status_t answer(AIBinder* b, transaction_code_t c, const AParcel* in, AParcel* out) {
    (void)b; (void)in;
    AStatus* ok = AStatus_newOk();
    AParcel_writeStatusHeader(out, ok);
    AStatus_delete(ok);
    if (c == 16777215) return AParcel_writeInt32(out, 1);
    if (c == 16777214) return AParcel_writeString(out, "56cbff01ec196d796b2d7c319d1427e9d9dad883", 40);
    if (c > 53) return STATUS_UNKNOWN_TRANSACTION;
    const char* k = kind(c);
    if (*k == '-') return AParcel_writeInt32(out, 0);
    AParcel_writeInt32(out, 1); // it is not null
    int32_t from = AParcel_getDataPosition(out);
    AParcel_writeInt32(out, 0);
    AParcel_writeInt32(out, c == 42 ? 0 : -1);
    for (; *k; k++) {
        if (*k == 's') AParcel_writeString(out, "", 0);
        else if (*k == 'b') AParcel_writeByteArray(out, (const int8_t*)"", 0);
        else AParcel_writeInt32(out, 0);
    }
    int32_t to = AParcel_getDataPosition(out);
    AParcel_setDataPosition(out, from);
    AParcel_writeInt32(out, to - from);
    return AParcel_setDataPosition(out, to);
}

int main(void) {
    if (access("/system/framework/vendor.honor.hardware.hwfactoryinterface-V1-java.jar", F_OK)) return 0;
    // libbinder_ndk has these for vendors, not for apps, and the NDK does not know them.
    void (*stable)(AIBinder*) = (void (*)(AIBinder*))dlsym(RTLD_DEFAULT, "AIBinder_markVintfStability");
    binder_exception_t (*add)(AIBinder*, const char*) = (binder_exception_t (*)(AIBinder*, const char*))dlsym(RTLD_DEFAULT, "AServiceManager_addService");
    void (*start)(void) = (void (*)(void))dlsym(RTLD_DEFAULT, "ABinderProcess_startThreadPool");
    void (*join)(void) = (void (*)(void))dlsym(RTLD_DEFAULT, "ABinderProcess_joinThreadPool");
    if (!stable || !add || !start || !join) { fprintf(stderr, "honor: %s\n", dlerror()); return 1; }
    AIBinder* b = AIBinder_new(AIBinder_Class_define(NAME, made, gone, answer), NULL);
    stable(b);
    int e = add(b, NAME "/hwfactoryinterface_hal");
    if (e) { fprintf(stderr, "honor: %d\n", e); return 1; }
    start();
    join();
}
