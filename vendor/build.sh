#!/bin/bash
# build.sh <out folder>: what a GSI needs beside itself. The vendor side is that of Cuttlefish, AOSP's virtual phone, from Android's own
# build server, with AndroGsi's start-up, fstab and drivers in the place of Cuttlefish's. Needs root (images are mounted), erofs-utils,
# e2fsprogs, simg2img, attr, NDK (the Android NDK), and guest/ and mesa/ built before.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); mkdir -p "$1"; OUT=$(cd "$1" && pwd); W=$(mktemp -d); cd "$W"

# partitions <folder> <build> <target> <partition>...
partitions() {
    mkdir "$1"; cd "$1"
    curl -sSfL --retry 3 -o cf.zip "https://ci.android.com/builds/submitted/$2/$3-userdebug/latest/raw/$3-img-$2.zip"
    unzip -q cf.zip super.img; rm cf.zip; simg2img super.img super.raw; rm super.img
    python3 "$HERE/lpunpack.py" super.raw . "${@:4}"; rm super.raw; cd ..
}
# Android 14's: a system can be newer than its vendor side, never older, so the oldest one serves the most GSIs. And GSIs still carry
# the libraries (VNDK) that it wants.
BUILD=17174556; partitions 14 $BUILD aosp_cf_arm64_phone vendor
# Its keys and its lock are programs on the computer around a Cuttlefish. Later ones have both in software, for tests.
partitions 17 17174557 aosp_cf_arm64_only_phone vendor
mkdir m n p v; mount -o ro,loop 14/vendor.img m; mount -o ro,loop 17/vendor.img n; cp -a m/. v/; umount m

cd v
# Every service has its start-up file, its programs and its entry in the manifest; kept are those that a system does not start without, or
# that have something to do here.
keep='allocator|android.hardware.authsecret-service.example|android.hardware.drm-service.clearkey|android.hardware.health-service.cuttlefish|hwc3|inputprocessor-default|lights-default|memtrack-default|power-default|power.stats-default|thermal-example|vibrator-default'
ls etc/init | grep -vxE "($keep)\.rc" | sed 's|^|etc/init/|' | xargs rm -rf
ls bin/hw | grep -vE 'allocator|authsecret|clearkey|composer3|health-service|input.processor|lights|memtrack|power|thermal|vibrator|keymint|gatekeeper' | sed 's|^|bin/hw/|' | xargs rm -f
ls etc/vintf/manifest | grep -E 'boot|cas-|confirmation|gatekeeper|identity|\.ir-|neural|oemlock|radio|usb|wifi|bluetooth|contexthub|dumpstate|face-|fingerprint|gnss|health.storage|nfc|nlinter|rebootescrow|sensors|tetheroff|uwb' | sed 's|^|etc/vintf/manifest/|' | xargs rm -f
rm -f lib64/hw/{vulkan.ranchu,android.hardware.radio-library.compat,audio.bluetooth.default,gralloc.default,local_time.default,power.default,vibrator.default,consumerir.default}.so
rm -rf apex/* lib lib64/modules lib64/egl/*_emulation.so bin/{boringssl_self_test*,bt_vhci_forwarder,cuttlefish_sensor_injection,dlkm_loader,gpu_counter_producer,init.wifi,mac80211_create_radios,rename_netiface,setup_wifi,socket_vsock_proxy,suspend_blocker,vsoc_input_service} \
    etc/boringssl* etc/fstab.* etc/config/emu_camera* etc/wifi etc/libnfc* priv-app framework overlay/{Cuttlefish*,cuttlefish_overlay_settings_provider.apk}
# Hardware that this phone does not have.
rm -f etc/permissions/android.hardware.{biometrics.face,fingerprint,bluetooth*,camera.*,consumerir,faketouch,identity_credential*,location.gps,reboot_escrow,sensor.*,telephony.*,usb.*,wifi*}.xml etc/permissions/{sample_camera_extensions,privapp-permissions-cuttlefish}.xml
# In a GSI, /odm is made of links into here; Cuttlefish links back.
rm -rf odm; mkdir -p odm/{apex,app,bin,etc/init,firmware,framework,lib,lib64,overlay,priv-app,usr} lib

p=build.prop
sed -i -E '/^(ro\.build\.ab_update|ro\.virtual_ab|ro\.rebootescrow|vendor\.(ser\.)?bt|ro\.vendor\.(virtwifi|wifi|fingerprint_virtual|hwcomposer)|wifi\.|wlan\.|persist\.sys\.zram|ro\.oem_unlock|ro\.boot\.dynamic|ro\.crypto\.metadata|ro\.zygote|ro\.bionic\.2nd|dalvik\.vm\.isa\.arm\.|ro\.incremental|ro\.telephony|ro\.cdma|ro\.com\.android\.dataroaming)/d' $p
sed -i -E 's/^(ro\.product\.vendor\.(brand|manufacturer))=.*/\1=AndroGsi/; s/^(ro\.product\.vendor\.model)=.*/\1=AndroGsi/; s/^(ro\.soc\.model|ro\.product\.board)=.*/\1=androgsi/; s/^(ro\.vendor\.product\.cpu\.abilist(64)?)=.*/\1=arm64-v8a/; s/^(ro\.vendor\.product\.cpu\.abilist32)=.*/\1=/' $p
# This kernel runs 64-bit programs only. A GSI that says otherwise in its own build.prop has init give up over a missing sysctl.
cat >> $p <<'P'
ro.build.ab_update=false
ro.radio.noril=true
persist.sys.zram_enabled=0
ro.crypto.state=unencrypted
ro.zygote=zygote64
ro.product.cpu.abilist=arm64-v8a
ro.product.cpu.abilist32=
ro.product.cpu.abilist64=arm64-v8a
dalvik.vm.dex2oat64.enabled=true
ro.mediaserver.64b.enable=true
pm.dexopt.first-boot=skip
dalvik.vm.dex2oat-threads=2
dalvik.vm.background-dex2oat-threads=2
P
# RedMagic, nubia and ZTE have the switches of their own look on the vendor side; without them Android does not even start there.
for f in multheme ui mipop respkg navi_noti doubleapp intellitext windowreply windowreply_abroad windowreply_multi windowreply_floating_icon smartslide super_longscreenshot call; do echo "ro.vendor.feature.mfv_feature_$f=true"; done >> $p
echo ro.vendor.feature.zte_feature_mfv=true >> $p
echo ro.vendor.feature.soc_vendor=qcom >> $p # for any other it starts a service that it does not have

# Later programs in the place of the old, under the old names, which the policy knows, and with their own libraries.
mkdir lib64/androgsi
later() {
    mkdir a; (cd a; unzip -q "../../n/apex/$1.apex" apex_payload.img); mount -o ro,loop a/apex_payload.img ../p
    cat ../p/bin/hw/* > "bin/hw/$2"; cp ../p/lib64/* lib64/androgsi/
    [ -z "${3:-}" ] || for f in ../p/etc/vintf/*.xml; do sed 's/manifest version="[0-9.]*"/manifest version="1.0"/' "$f" > "etc/vintf/manifest/$(basename "$f")"; done
    umount ../p; rm -r a
}
later com.android.hardware.keymint.rust_nonsecure android.hardware.security.keymint-service.rust
later com.android.hardware.gatekeeper.nonsecure android.hardware.gatekeeper-service.remote manifest
CXX=$(echo "$NDK"/toolchains/llvm/prebuilt/*/bin)/aarch64-linux-android34-clang++
# They call one thing that libbinder_ndk has only since Android 16 (older.c).
readelf --dyn-syms -W bin/hw/*keymint* bin/hw/*gatekeeper* lib64/androgsi/*.so | grep -oE '[A-Za-z_]+@LIBBINDER_NDK3[5-9]' | sort | uniq -c
"${CXX%++}" -O2 -Wall -shared -Wno-unused-parameter -Wl,-z,undefs -o lib64/androgsi/libolder.so "$HERE/older.c"
# And they ask which APEX they are in: in none.
echo 'extern "C" { int AApexInfo_create(void**) { return 1; } void AApexInfo_destroy(void*) {} const char* AApexInfo_getName(void*) { return ""; } long AApexInfo_getVersion(void*) { return 0; } }' | "$CXX" -O2 -nostdlib++ -shared -Wl,-soname,libapexsupport.so -x c++ -o lib64/androgsi/libapexsupport.so -
readelf --dyn-syms -W lib64/androgsi/*.so | grep -oE 'UND AApex[A-Za-z_]+' | sort -u
# ColorOS and OxygenOS load an update of their own into netd, which their GSIs leave out; init.rs puts this one there, which does nothing.
mkdir -p lib64/androgsi/netd
echo 'extern "C" { void get_instance() {} void initIptableRestore(void*, void*, void*) {} int dispatch_cmd() { return 0; } int dump_cmd() { return 0; } }' | "$CXX" -O2 -nostdlib++ -shared -x c++ -o lib64/androgsi/netd/liboplusNetd.so -
"${CXX%++}" -O2 -Wall -o bin/hw/androgsi-honor "$HERE/honor.c" -lbinder_ndk
cp bin/hw/androgsi-honor "$(echo bin/hw/*lights*)"
"$CXX" -O2 -static-libstdc++ -o bin/hw/android.hardware.audio.service "$HERE/audio.cpp"
setfattr -h -n security.selinux -v u:object_r:hal_audio_default_exec:s0 bin/hw/android.hardware.audio.service

"${CXX%++}" -O2 -Wall -shared -Wl,-z,undefs -o lib64/androgsi/libyv12.so "$HERE/yv12.c"
sed -i '/^service /a\    setenv LD_PRELOAD /vendor/lib64/androgsi/libyv12.so' etc/init/allocator.rc; cat etc/init/allocator.rc
grep -l AParcel_writeInt32Array bin/hw/*allocator* lib64/*common*ndk*.so lib64/*allocator*.so # who asks for what it changes on the way

# For the test alone: videos on the graphics card (yuv.c).
"${CXX%++}" -O2 -Wall -o bin/androgsi-yuv "$HERE/yuv.c" -lEGL -lGLESv2 -lnativewindow
cp -r "$HERE"/files/. .
# New systems' lists of VNDKs hold no 34, and some lack a service that this side asks for and nothing here uses. Android then warns about the
# device at each start.
python3 - etc/vintf/compatibility_matrix.xml <<'P'
import re, sys
s = open(sys.argv[1]).read(); t = re.sub(r'\s*<(vendor-ndk|hal)\b.*?</\1>', '', s, flags=re.S); assert s != t; print(s); open(sys.argv[1], 'w').write(t)
P
# vivo's zygote ends without the camcorder's table under Qualcomm's name for it.
for n in media_profiles_vendor media_profiles; do [ -e etc/$n.xml ] || ln -s media_profiles_V1_0.xml etc/$n.xml; done
install -m 755 "$HERE/../guest/target/aarch64-unknown-linux-musl/release/agent" bin/androgsi-agent
# A driver for the graphics card, if it was built.
if [ -d "$HERE/../mesa/out" ]; then rm -rf lib64/egl/libGLES_mesa.so lib64/dri; cp "$HERE"/../mesa/out/egl/* lib64/egl/; cp "$HERE"/../mesa/out/*.so lib64/; fi
cd ..; umount n; python3 "$HERE/unused.py" v

# Wi-Fi starts switched off: there is no hardware behind it, and ColorOS does not survive a start of it that fails.
SDK=$(cd "$NDK/../.." && pwd); T=$(ls -d "$SDK"/build-tools/*/ | sort -V | tail -1); mkdir -p r/res/values v/overlay
echo '<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="com.androgsi.overlay.settings" android:versionCode="1" android:versionName="1"><uses-sdk android:minSdkVersion="29" android:targetSdkVersion="34" /><application android:hasCode="false" /><overlay android:targetPackage="com.android.providers.settings" android:isStatic="true" android:priority="999" /></manifest>' > r/AndroidManifest.xml
echo '<resources><bool name="def_wifi_on">false</bool></resources>' > r/res/values/values.xml
"$T/aapt2" compile --dir r/res -o r/res.zip
"$T/aapt2" link -o r/raw.apk -I "$(ls "$SDK"/platforms/android-*/android.jar | sort -V | tail -1)" --manifest r/AndroidManifest.xml r/res.zip
openssl req -x509 -newkey rsa:2048 -sha256 -nodes -days 10950 -subj /CN=AndroGsi -keyout r/k.pem -out r/c.pem 2> /dev/null; openssl pkcs8 -topk8 -nocrypt -outform DER -in r/k.pem -out r/k.pk8
"$T/zipalign" 4 r/raw.apk r/a.apk; "$T/apksigner" sign --key r/k.pk8 --cert r/c.pem --out v/overlay/AndroGsiSettings.apk r/a.apk; rm -f v/overlay/*.idsig

# The labels of the policy: every new file gets that of its folder's kind.
label() { find "$1" -exec sh -c 'for f; do getfattr -h -n security.selinux "$f" > /dev/null 2>&1 || setfattr -h -n security.selinux -v "$0" "$f"; done' "$2" {} +; }
chmod 644 v/overlay/*.apk; label v/etc u:object_r:vendor_configs_file:s0; label v/overlay u:object_r:vendor_overlay_file:s0; label v/lib64 u:object_r:same_process_hal_file:s0; label v u:object_r:vendor_file:s0
chown 0:2000 v/bin/androgsi-* v/bin/hw/*; chmod 755 v/bin/hw/*; chown -R 0:0 v/etc/init v/etc/vintf v/etc/fstab.androgsi v/lib64 v/overlay
chmod 644 v/etc/init/*.rc v/etc/vintf/manifest/*.xml v/etc/fstab.androgsi v/lib64/*.so v/lib64/androgsi/*.so
(cd v; for d in bin bin/hw etc/init etc/vintf/manifest lib64/egl lib64/hw lib64/androgsi etc/permissions overlay; do echo "$d: $(ls $d | tr '\n' ' ')"; done; file bin/* bin/hw/* | grep 32-bit || true)
mkfs.erofs -zlzma,109 -C1048576 -T0 "$OUT/libvendor.so" v | tail -3

# /metadata as it is on a phone's first day: an empty ext4.
truncate -s 32M metadata.img; mkfs.ext4 -q -F -O ^metadata_csum,^orphan_file metadata.img; gzip -9 -c metadata.img > "$OUT/libmetadata.so"
# The first program, as the initramfs of the kernel.
mkdir i; cp "$HERE/../guest/target/aarch64-unknown-linux-musl/release/init" i/init; (cd i; find . | cpio -o -H newc -R 0:0 --quiet) > "$OUT/libinitrd.so"
{ echo "The vendor side is from the Android Open Source Project, device/google/cuttlefish, build $BUILD of aosp-android14-gsi, with programs from build 17174557 of aosp-android-latest-release."; zcat v/etc/NOTICE.xml.gz; } | gzip -9 > "$OUT/vendor-licenses.txt.gz"
chmod a+r "$OUT"/*; ls -la "$OUT"; cd /; rm -rf "$W"
