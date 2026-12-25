#!/bin/bash
# build.sh <out folder>: what a GSI needs beside itself. The vendor side is that of Cuttlefish, AOSP's virtual phone, from Android's own
# build server, with AndroGsi's start-up, fstab and drivers in the place of Cuttlefish's. Needs root (images are mounted), erofs-utils,
# e2fsprogs, simg2img, attr, and guest/ and mesa/ built before.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); mkdir -p "$1"; OUT=$(cd "$1" && pwd); W=$(mktemp -d); cd "$W"
BUILD=17174557 TARGET=aosp_cf_arm64_only_phone
ZIP=$TARGET-img-$BUILD.zip
curl -sSfL --retry 3 -o cf.zip "https://ci.android.com/builds/submitted/$BUILD/$TARGET-userdebug/latest/raw/$ZIP"
unzip -q cf.zip super.img; rm cf.zip
simg2img super.img super.raw; rm super.img
python3 "$HERE/lpunpack.py" super.raw . vendor odm; rm super.raw
mkdir m o v; mount -o ro,loop vendor.img m; mount -o ro,loop odm.img o
cp -a m/. v/; umount m

# HALs come as APEXes. Kept are the ones a system does not start without, or that have something to do here.
keep=" audio authsecret gatekeeper.nonsecure graphics.composer.drm_hwcomposer keymint.rust_nonsecure memtrack power vibrator "
for a in v/apex/*.apex; do
    n=$(basename "$a" .apex)
    case "$n" in com.android.hardware.*) [[ $keep == *" ${n#com.android.hardware.} "* ]] || rm "$a";; com.google.cf.gralloc|com.google.cf.health|com.google.cf.light|com.google.cf.vulkan.pastel) ;; *) rm "$a";; esac
done
cd v
# In a GSI, /odm is made of links into here; Cuttlefish links back.
rm -f odm; mkdir -p odm/{apex,app,bin,etc/init,firmware,framework,lib,lib64,overlay,priv-app,usr}
rm -rf lib/modules lib64/modules bin/dlkm_loader bin/init_dev_config bin/socket_vsock_proxy bin/suspend_blocker bin/v4l2-* bin/snapshot_hook_* bin/cuttlefish_sensor_injection \
    bin/hw/*biometrics* bin/hw/*sensors* bin/hw/*motioncontext* etc/init/{init.cutf_cvm,init_graphics.vendor,seriallogging,face-default,fingerprint-default,motioncontext-service-default,android.hardware.sensors-service-multihal}.rc \
    etc/fstab.* etc/bpf etc/sensors etc/config/emu_camera* etc/telephony priv-app/CuttlefishService overlay/*Cuttlefish* overlay/cuttlefish_overlay_{nfc,uwb}* firmware \
    etc/vintf/manifest/{android.hardware.sensors-multihal,face-default,fingerprint-default,motioncontext-service-default}.xml
# Hardware that this phone does not have.
rm -f etc/permissions/android.hardware.{biometrics.face,fingerprint,bluetooth_le*,camera.*,npu,sensor.*,uwb,wifi*,usb.host}.xml etc/permissions/{features_com.android.virt,sample_camera_extensions,privapp-permissions-cuttlefish}.xml etc/default-permissions/default-permissions-cuttlefish.xml

p=build.prop
sed -i -E '/^(ro\.build\.ab_update|ro\.vendor\.build\.ab_ota|ro\.virtual_ab|ro\.frp\.pst|ro\.rebootescrow|vendor\.ser\.bt|ro\.vendor\.(uwb|virtwifi|fingerprint|init_dev)|bluetooth\.|wifi\.|persist\.sys\.zram|ro\.oem_unlock|ro\.boot\.(dynamic|vendor)|ro\.crypto\.metadata|ro\.telephony|ro\.vendor\.hwcomposer)/d' $p
sed -i -E 's/^(ro\.product\.vendor\.(brand|manufacturer))=.*/\1=AndroGsi/; s/^(ro\.product\.vendor\.model)=.*/\1=AndroGsi/; s/^(ro\.soc\.model|ro\.product\.board)=.*/\1=androgsi/' $p
cat >> $p <<'P'
ro.build.ab_update=false
ro.radio.noril=true
persist.sys.zram_enabled=0
ro.crypto.state=unencrypted
P
cp -r "$HERE"/files/. .
install -m 755 "$HERE/../guest/target/aarch64-unknown-linux-musl/release/agent" bin/androgsi-agent
# A driver for the graphics card, if it was built.
if [ -d "$HERE/../mesa/out" ]; then cp "$HERE"/../mesa/out/egl/* lib64/egl/; cp "$HERE"/../mesa/out/*.so lib64/; fi
rm -f lib64/egl/*_emulation.so
cd ..
# What is part of the vendor side in Cuttlefish's odm: only its properties and policy, which name Cuttlefish.
umount o
# The labels of the policy: every new file gets that of its folder's kind.
label() { find "$1" -exec sh -c 'for f; do getfattr -h -n security.selinux "$f" > /dev/null 2>&1 || setfattr -h -n security.selinux -v "$0" "$f"; done' "$2" {} +; }
label v/etc u:object_r:vendor_configs_file:s0; label v/lib64 u:object_r:same_process_hal_file:s0; label v u:object_r:vendor_file:s0
chown -R 0:2000 v/bin/androgsi-agent; chown -R 0:0 v/etc/init v/etc/fstab.androgsi v/lib64/egl; chmod 644 v/etc/init/*.rc v/etc/fstab.androgsi v/lib64/*.so
(cd v; ls apex bin bin/hw etc/init etc/vintf/manifest lib64/egl lib64/hw etc/permissions | tr '\n' ' '; echo)
mkfs.erofs -zlz4hc,12 -C65536 -T0 "$OUT/libvendor.so" v | tail -3

# /metadata as it is on a phone's first day: an empty ext4.
truncate -s 32M metadata.img; mkfs.ext4 -q -F -O ^metadata_csum,^orphan_file metadata.img; gzip -9 -c metadata.img > "$OUT/libmetadata.so"
# The first program, as the initramfs of the kernel.
mkdir i; cp "$HERE/../guest/target/aarch64-unknown-linux-musl/release/init" i/init; (cd i; find . | cpio -o -H newc -R 0:0 --quiet) > "$OUT/libinitrd.so"
{ echo "The vendor side is from the Android Open Source Project, device/google/cuttlefish, build $BUILD of aosp-android-latest-release."; zcat v/etc/NOTICE.xml.gz; } | gzip -9 > "$OUT/vendor-licenses.txt.gz"
chmod a+r "$OUT"/*; ls -la "$OUT"; cd /; rm -rf "$W"
