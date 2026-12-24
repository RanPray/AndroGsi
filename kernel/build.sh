#!/bin/bash
# Builds AndroGsi's kernel for the app: `kernel/build.sh <out folder>`, with NDK set. ARM64, static, against Android's own libc.
# Linux and its User-Mode port to ARM64 are fetched at a fixed commit; patches/ and androgsi.config are ours.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd) OUT=$(mkdir -p "$1" && cd "$1" && pwd)
W=${W:-$HERE/work}
COMMIT=a047b53f92007c87426135625df9f90fb13ec650
if [ ! -d "$W/linux/.git" ]; then
    git init -q "$W/linux"
    git -C "$W/linux" fetch -q --depth 1 https://github.com/ProSteve123GH/linux-um-arm64 $COMMIT
    git -C "$W/linux" checkout -q FETCH_HEAD
    git -C "$W/linux" apply "$HERE"/patches/*.patch
fi
rm -rf "$W/art"
# With ccache, a changed patch or option compiles only what it touches.
command -v ccache > /dev/null && sed -i 's|^exec \$TOOL/clang |exec ccache $TOOL/clang |' "$W/linux/tools/um-arm64/harness/build-bionic.sh"
EXTRA_CONFIG=$HERE/androgsi.config ART=$W/art O=$W/build bash "$W/linux/tools/um-arm64/harness/build-bionic.sh" > "$W/build.log" 2>&1 || { set +e; grep -hE "error|Error" "$W/build.log" "$W"/art/*.log | sort -u | head -n 20; tail -n 30 "$W/build.log" "$W"/art/*.log; exit 1; }
# Options the merge dropped mean a system that fails later, in a way nobody can read.
grep -E '^CONFIG_.*=(y|[0-9]+)$' "$HERE/androgsi.config" | while read -r l; do grep -qxF "$l" "$W/build/.config" || echo "::warning::not in the kernel: $l"; done
cp "$W/art/linux-bionic" "$OUT/libkernel.so"
cp "$W/art/stub_exe_bionic" "$OUT/libstub.so"
"$HERE/modules.sh" "$W/build" "$OUT/libmodules.so"
ls -la "$OUT"
