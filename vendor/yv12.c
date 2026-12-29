// The colours of a video. Android's YV12 has them in rows half as long as those of the brightness, and its decoders write them so without
// asking. The allocator, made for another host, hands out rows as long as the brightness's: half of a video was green. This sits in front
// of it (LD_PRELOAD) and changes the table of the planes in each buffer that it gives (cros_gralloc_handle: 4 strides, 4 offsets, 4 sizes,
// an id, the width, the height, the format).
#include <dlfcn.h>
#include <stdint.h>
#include <string.h>

int AParcel_writeInt32Array(void* parcel, const int32_t* a, int32_t n) {
    int (*write)(void*, const int32_t*, int32_t) = dlsym(RTLD_NEXT, "AParcel_writeInt32Array");
    int32_t b[64];
    if (a && n >= 16 && n <= 64 && a[15] == 0x37393939 /* '9997' */ && a[1] == a[0] && a[2] == a[0]) {
        memcpy(b, a, n * sizeof *b);
        b[1] = b[2] = a[0] / 2;
        b[6] = a[5] + (a[6] - a[5]) / 2;
        b[9] = a[9] / 2, b[10] = a[10] / 2;
        a = b;
    }
    return write(parcel, a, n);
}
