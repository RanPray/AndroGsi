#!/bin/bash
# modules.sh <build folder> <out.cpio>: the list of what is built into the kernel, as an initramfs. The starters of most systems
# load a driver with `modprobe` and stop when it fails; with this list it says that the driver is there.
set -euo pipefail
B=$(cd "$1" && pwd) R=$(cat "$1/include/config/kernel.release") D=$(mktemp -d)
M=$D/lib/modules/$R; mkdir -p "$M"
cp "$B/modules.builtin" "$B/modules.builtin.modinfo" "$M/"; touch "$M/modules.order"
PATH=$PATH:/sbin:/usr/sbin depmod -b "$D" "$R"
mkdir -p "$(dirname "$2")"; O=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
# It goes on top of the system's own first files, where `lib` is a folder or a link: naming it here would replace the link.
(cd "$D" && find lib/modules | LC_ALL=C sort | cpio -o -H newc -R 0:0 --quiet) > "$O"
rm -rf "$D"
