#!/bin/bash
# build.sh <out folder> [here]: virglrenderer, which carries out the system's OpenGL on the phone's own OpenGL ES, for Android arm64.
# NDK: the Android NDK. Needs meson, ninja, pkg-config, curl. Its EGL part is left out: the app makes the contexts (rust/src/virgl.rs).
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"; O=$(cd "$1" && pwd); W=${WORK:-$(mktemp -d)}; cd "$W"
B=$(echo "${NDK:-}"/toolchains/llvm/prebuilt/*/bin); CC=$B/aarch64-linux-android28-clang
U=https://archive.ubuntu.com/ubuntu/pool/main

get() { curl -sSfL --retry 3 -o "$1" "$2"; echo "$3  $1" | sha256sum -c -; mkdir -p "$4"; tar xf "$1" -C "$4" --strip-components=1; }
get epoxy.tar.gz $U/libe/libepoxy/libepoxy_1.5.10.orig.tar.gz a7ced37f4102b745ac86d6a70a9da399cc139ff168ba6b8002b4d8d43c900c15 epoxy
get virgl.tar.bz2 $U/v/virglrenderer/virglrenderer_1.0.0.orig.tar.bz2 b27b9b84c3a9ab62f87152e624914f150c6e582d0798b06d80d91e4a8aab3705 virgl

# Which OpenGL ES the functions come from is the app's choice (rust/src/virgl.rs): the phone's, or Mesa's on Turnip.
sed -i -E 's/^#define (GLX_LIB|GLES2_LIB) "libGLESv2.so"$/#define \1 (getenv("ANDROGSI_GLES") ? getenv("ANDROGSI_GLES") : "libGLESv2.so")/; s/^#define EGL_LIB "libEGL.so"$/#define EGL_LIB (getenv("ANDROGSI_EGL") ? getenv("ANDROGSI_EGL") : "libEGL.so")/' epoxy/src/dispatch_common.c
[ "$(grep -c 'getenv("ANDROGSI_' epoxy/src/dispatch_common.c)" -ge 3 ]
# Planar YUV pictures, as videos are, from the memory of the guest.
patch -s -d virgl -p1 < "$HERE/androgsi.patch"
# Blending with two colours of one shader: Adreno's OpenGL ES says it can, and then refuses the program. Without it Mesa offers it to no one.
sed -i 's/FEAT(dual_src_blend, 33, UNAVAIL,  "GL_ARB_blend_func_extended", "GL_EXT_blend_func_extended" )/FEAT(dual_src_blend, 33, UNAVAIL,  "GL_ARB_blend_func_extended" )/' virgl/src/vrend_renderer.c
grep -q 'FEAT(dual_src_blend, 33, UNAVAIL,  "GL_ARB_blend_func_extended" )' virgl/src/vrend_renderer.c
run() { "$@" > step.log 2>&1 || { tail -n 60 step.log; exit 1; }; }
# For the test on a computer, which has its own libepoxy: the same library with the same settings.
if [ "${2:-}" = here ]; then
  run meson setup virgl/out virgl -Dbuildtype=release -Db_ndebug=true -Ddrm=disabled -Dcheck-gl-errors=false
  run ninja -C virgl/out; cp "$(readlink -f virgl/out/src/libvirglrenderer.so)" "$O/libvirglrenderer.so.1"; exit
fi

cat > cross.txt <<C
[binaries]
ar = '$B/llvm-ar'
c = '$CC'
strip = '$B/llvm-strip'
pkg-config = 'pkg-config'
[properties]
pkg_config_libdir = '$W/root/lib/pkgconfig'
[host_machine]
system = 'android'
cpu_family = 'aarch64'
cpu = 'armv8'
endian = 'little'
C
run meson setup epoxy/out epoxy --cross-file cross.txt --prefix "$W/root" --libdir lib -Dbuildtype=release -Ddefault_library=static \
  -Degl=yes -Dglx=no -Dx11=false -Dtests=false
run ninja -C epoxy/out install
run meson setup virgl/out virgl --cross-file cross.txt -Dbuildtype=release -Db_ndebug=true -Ddrm=disabled -Dcheck-gl-errors=false \
  -Dc_link_args="-Wl,--exclude-libs,ALL -llog"
run ninja -C virgl/out
"$B/llvm-strip" -o "$O/libvirglrenderer.so" "$(readlink -f virgl/out/src/libvirglrenderer.so)"
"$B/llvm-readelf" -d "$O/libvirglrenderer.so" | grep -E "NEEDED|SONAME"

# Goes into the APK: who wrote what is in this library, and their terms.
{ echo "== virglrenderer 1.0.0"; cat virgl/COPYING; echo "== libepoxy 1.5.10"; cat epoxy/COPYING
  grep -rhiE '^[[:space:]/*#;-]*copyright' virgl/src epoxy/src epoxy/include --include=*.[ch] | sed -E 's/^[[:space:]/*#;-]*//; s/[[:space:]]+$//' | sort -u
} > "$O/gpu-licenses.txt"
ls -la "$O"
