#!/bin/bash
# pictures.sh <folder>: the first, middle and last pictures of a start, as text in the log of the run.
cd "$1"; L=(*.png); n=${#L[@]}; [ -f "${L[0]}" ] || exit 0
for i in $(printf '%s\n' 0 $((n / 4)) $((n / 2)) $((n * 3 / 4)) $((n - 1)) | sort -nu); do echo "PICTURE ${L[i]}"; base64 -w 4000 "${L[i]}"; echo "END PICTURE"; done
