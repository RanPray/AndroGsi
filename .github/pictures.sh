#!/bin/bash
# pictures.sh <folder>: two pictures from the way and the last three of a start, as text in the log of the run.
cd "$1"; L=(*.png); n=${#L[@]}; [ -f "${L[0]}" ] || exit 0
for i in $(printf '%s\n' $((n / 4)) $((n / 2)) $((n > 14 ? n - 14 : 0)) $((n > 8 ? n - 8 : 0)) $((n - 1)) | sort -nu); do echo "PICTURE ${L[i]}"; base64 -w 4000 "${L[i]}"; echo "END PICTURE"; done
