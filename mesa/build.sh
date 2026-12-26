#!/bin/bash
# build.sh <out folder>: the ROM's OpenGL ES driver, for its vendor side: Mesa's virgl, which hands the ROM's OpenGL to the app
# through the virtio graphics card. NDK: the Android NDK. Needs meson, ninja, bison, flex, pkg-config, python3 with mako and pyyaml.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"; O=$(cd "$1" && pwd); W=${WORK:-$(mktemp -d)}; cd "$W"
B=$(echo "$NDK"/toolchains/llvm/prebuilt/*/bin)
U=https://archive.ubuntu.com/ubuntu/pool/main
get() { curl -sSfL --retry 3 -o "$1" "$2"; echo "$3  $1" | sha256sum -c -; mkdir -p "$4"; tar xf "$1" -C "$4" --strip-components=1; }
get mesa.tar.xz $U/m/mesa/mesa_25.2.8.orig.tar.xz 097842f3e49d996868b38688db87b006f7d4541e93ce86d2f341d8b3e7be7c93 mesa
patch -s -d mesa -p1 < "$HERE/androgsi.patch"
get drm.tar.xz $U/libd/libdrm/libdrm_2.4.125.orig.tar.xz d4bae92797a50f81a93524762e0410a49cd84cfa0f997795bc0172ac8fb1d96a drm

cat > cross.txt <<C
[binaries]
ar = '$B/llvm-ar'
c = '$B/aarch64-linux-android35-clang'
cpp = '$B/aarch64-linux-android35-clang++'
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
run meson setup mesa/out mesa --cross-file cross.txt --libdir lib -Dbuildtype=release -Db_ndebug=true -Dplatforms=android -Dplatform-sdk-version=35 \
  -Dandroid-stub=true -Dandroid-libbacktrace=disabled -Dgallium-drivers=virgl -Dvulkan-drivers= -Dglx=disabled -Dgbm=disabled -Degl=enabled \
  -Dgles1=enabled -Dgles2=enabled -Dllvm=disabled -Dexpat=disabled -Dxmlconfig=disabled -Dzstd=disabled -Dzlib=disabled -Dshader-cache=disabled \
  -Degl-lib-suffix=_mesa -Dgles-lib-suffix=_mesa -Dbuild-tests=false
run ninja -C mesa/out
mkdir -p "$O/egl" "$W/inst"; DESTDIR=$W/inst run ninja -C mesa/out install
find inst -name '*.so*' | sort
# Android looks for EGL's three in egl/, and for what they need one folder above.
for f in $(find inst -name '*.so' ! -type l -o -name '*.so.*' ! -type l); do
  n=$(basename "$f" | sed 's/\.so.*/.so/'); case $n in libEGL_*|libGLES*) t=$O/egl/$n;; *) t=$O/$n;; esac
  "$B/llvm-strip" -o "$t" "$f"; echo "$n: $("$B/llvm-readelf" -d "$t" | grep -oE '\(SONAME\).*|\(NEEDED\).*' | grep -oE '\[.*\]' | tr '\n' ' ')"
done
{ echo "== Mesa 25.2.8, https://mesa3d.org"; cat mesa/licenses/{MIT,SGI-B-2.0,BSL-1.0}; echo "== libdrm 2.4.125"; sed -n '1,/\*\//p' drm/xf86drm.c; } > "$O/mesa-licenses.txt"
