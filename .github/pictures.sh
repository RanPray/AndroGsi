#!/bin/bash
# pictures.sh <folder>: pictures of a start, up to its last one, as text in the log of the run.
cd "$1"; L=(*.png); n=${#L[@]}; [ -f "${L[0]}" ] || exit 0
for i in $(for b in 44 36 28 20 13 7 1; do [ $b -gt $n ] || echo $((n - b)); done | sort -nu); do echo "PICTURE ${L[i]}"; base64 -w 4000 "${L[i]}"; echo "END PICTURE"; done
