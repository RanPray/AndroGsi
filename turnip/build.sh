#!/bin/bash
# build.sh <out folder>: another driver for Adreno GPUs, in place of the phone's own: Mesa's Turnip (Vulkan), and on it Mesa's Zink, which
# gives virglrenderer the OpenGL ES that it draws with. NDK: the Android NDK. Needs what mesa/build.sh needs, and git.
# The Mesa is the one that Androi builds its Turnip from: it knows the Adreno 825, which no release does yet.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"; O=$(cd "$1" && pwd); W=${WORK:-$(mktemp -d)}; cd "$W"
B=$(echo "$NDK"/toolchains/llvm/prebuilt/*/bin)
MESA=fe24cbaefe403aad62f8f4705612a68cbf68cc9a
git init -q mesa; git -C mesa fetch -q --depth 1 https://gitlab.freedesktop.org/mesa/mesa.git $MESA; git -C mesa checkout -q FETCH_HEAD
[ "$(git -C mesa rev-parse HEAD)" = $MESA ]
patch -s -d mesa -p1 < "$HERE/androgsi.patch"
curl -sSfL --retry 3 -o drm.tar.xz https://archive.ubuntu.com/ubuntu/pool/main/libd/libdrm/libdrm_2.4.125.orig.tar.xz
echo "d4bae92797a50f81a93524762e0410a49cd84cfa0f997795bc0172ac8fb1d96a  drm.tar.xz" | sha256sum -c -; mkdir drm; tar xf drm.tar.xz -C drm --strip-components=1

cat > cross.txt <<C
[binaries]
ar = '$B/llvm-ar'
c = '$B/aarch64-linux-android33-clang'
cpp = '$B/aarch64-linux-android33-clang++'
strip = '$B/llvm-strip'
pkg-config = 'pkg-config'
[properties]
pkg_config_libdir = '$W/root/lib/pkgconfig'
[built-in options]
cpp_link_args = ['-static-libstdc++']
[host_machine]
system = 'android'
cpu_family = 'aarch64'
cpu = 'armv8'
endian = 'little'
C
run() { "$@" > step.log 2>&1 || { grep -m 20 -iE "error" step.log; tail -n 40 step.log; exit 1; }; }
run meson setup drm/out drm --cross-file cross.txt --prefix "$W/root" --libdir lib -Dbuildtype=release -Ddefault_library=static \
  -Dintel=disabled -Dradeon=disabled -Damdgpu=disabled -Dnouveau=disabled -Dvmwgfx=disabled -Dfreedreno=disabled -Dvc4=disabled -Detnaviv=disabled \
  -Dcairo-tests=disabled -Dman-pages=disabled -Dvalgrind=disabled -Dtests=false
run ninja -C drm/out install
# Android's own zlib comes without a word for pkg-config.
printf 'Name: zlib\nDescription: of Android\nVersion: 1.3\nLibs: -lz\nCflags:\n' > root/lib/pkgconfig/zlib.pc
# Not for Android as a platform: that needs libraries which Android keeps from apps.
run meson setup mesa/out mesa --cross-file cross.txt --libdir lib -Dbuildtype=release -Db_ndebug=true -Dplatforms= -Dgallium-drivers=zink \
  -Dvulkan-drivers=freedreno -Dfreedreno-kmds=kgsl -Dglx=disabled -Dgbm=disabled -Degl=enabled -Dgles1=disabled -Dgles2=enabled -Dllvm=disabled \
  -Dexpat=disabled -Dxmlconfig=disabled -Dzstd=disabled -Dzlib=enabled -Dvideo-codecs= -Dshader-cache=enabled \
  -Degl-lib-suffix=_turnip -Dgles-lib-suffix=_turnip -Dbuild-tests=false
run ninja -C mesa/out
mkdir inst; DESTDIR=$W/inst run ninja -C mesa/out install
for f in $(find inst -name '*.so' ! -type l -o -name '*.so.*' ! -type l); do
  n=$(basename "$f" | sed 's/\.so.*/.so/'); "$B/llvm-strip" -o "$O/$n" "$f"
  D=$("$B/llvm-readelf" -d "$O/$n"); echo "$n: $(grep -oE '\((SONAME|NEEDED)\).*' <<< "$D" | grep -oE '\[.*\]' | tr '\n' ' ')"
  # Android gives an app no other libraries than these and its own.
  for l in $(sed -n 's/.*(NEEDED).*\[\(.*\)\].*/\1/p' <<< "$D"); do case $l in libc.so|libm.so|libdl.so|liblog.so|libz.so|libandroid.so|libnativewindow.so|libEGL_turnip.so|libGLESv2_turnip.so|libgallium*.so|libvulkan_freedreno.so) ;; *) echo "not for apps: $l"; exit 1;; esac; done
done
"$B/llvm-readelf" --dyn-syms "$O/libvulkan_freedreno.so" | grep -q vk_icdGetInstanceProcAddr
"$B/llvm-readelf" --dyn-syms "$O/libGLESv2_turnip.so" | grep -q glDrawArrays
{ echo "== Mesa $MESA, https://mesa3d.org: Turnip and Zink"; cat mesa/licenses/{MIT,SGI-B-2.0,BSL-1.0} 2> /dev/null || cat mesa/licenses/MIT; echo "== libdrm 2.4.125"; sed -n '1,/\*\//p' drm/xf86drm.c; } > "$O/turnip-licenses.txt"
ls -la "$O"
