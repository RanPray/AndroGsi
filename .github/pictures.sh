#!/bin/bash
# pictures.sh <folder>: pictures of a start, up to its last one, as text in the log of the run, small enough for the log to hold them.
cd "$1"; L=(*.png); n=${#L[@]}; [ -f "${L[0]}" ] || exit 0
command -v convert > /dev/null || { sudo apt-get update -q; sudo apt-get install -y -q imagemagick; } > /dev/null
for i in $(for b in 44 36 28 20 13 7 1; do [ $b -gt $n ] || echo $((n - b)); done | sort -nu); do echo "PICTURE ${L[i]}"; convert "${L[i]}" -quality 85 jpg:- | base64 -w 4000; echo "END PICTURE"; done
