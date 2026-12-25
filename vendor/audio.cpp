// The audio service of the vendor side. Cuttlefish's own is a 32-bit program, which newer phones cannot run; its drivers are there in
// 64 bits too. Libraries are looked up when it starts, because the NDK has none of the vendor side's.
#include <dlfcn.h>
#include <stdio.h>
#include <string>

int main() {
    void* lib = dlopen("libhidlbase.so", RTLD_NOW);
    auto pool = (void (*)(size_t, bool))dlsym(lib, "_ZN7android8hardware22configureRpcThreadpoolEmb");
    auto join = (void (*)())dlsym(lib, "_ZN7android8hardware17joinRpcThreadpoolEv");
    auto serve = (int (*)(const std::string&, const std::string&, const std::string&))dlsym(lib,
        "_ZN7android8hardware40registerPassthroughServiceImplementationERKNSt3__112basic_stringIcNS1_11char_traitsIcEENS1_9allocatorIcEEEES9_S9_");
    if (!pool || !join || !serve) { fprintf(stderr, "audio: %s\n", dlerror()); return 1; }
    pool(16, true);
    // The interface, the one it has to be found as, and the name.
    const std::string devices = "android.hardware.audio@7.1::IDevicesFactory", effects = "android.hardware.audio.effect@7.0::IEffectsFactory";
    int a = serve(devices, devices, "default"), b = serve(effects, effects, "default");
    if (a || b) { fprintf(stderr, "audio: devices %d, effects %d\n", a, b); return 1; }
    join();
}
