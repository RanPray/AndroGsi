#!/bin/bash
# stuck.sh <log of a start>: when the kernel in it says that a CPU does not come back, what that CPU does, from the outside.
until grep -q "detected stalls" "$1" 2> /dev/null; do sleep 1; done
sudo apt-get install -y -q gdb strace > /dev/null 2>&1
K=$(pgrep -o -f programs/libkernel.so); echo "====== stuck: the kernel is $K"
sudo gdb -batch -p "$K" -ex 'x/4wx &ipis' -ex 'p sizeof(int)' -ex 'x/28wx &cpus' -ex 'x/40wx *(long*)((char*)&cpus+64)' -ex 'info threads' -ex 'thread apply all bt 6' programs/libkernel.so 2>&1 | grep -v '^\[New\|^warning' | cut -c1-200 | head -120
nm programs/libkernel.so | grep -E ' (cpus|ipis|signals_[a-z_]*|_stext|_etext|__curr_cpu)$'
top -H -b -n 2 -d 1 | awk '/^top/{n++} n==2' | sed -n '7,14p'
L=$(sudo gdb -batch -p "$K" -ex 'x/dw (char*)&cpus+4' programs/libkernel.so 2>/dev/null | awk '/cpus/{print $NF}') # who CPU 0 is lent to
for t in $L $(top -H -b -n 2 -d 1 | awk '/^top/{n++} n==2 && $1 ~ /^[0-9]+$/ && $9 > 30 {print $1}' | head -3); do
  P=$(awk '/^Tgid/{print $2}' /proc/$t/status); echo "== $t of $P"; grep -E "Name|State|Pid|Sig|Shd|ctxt|Cpus_allowed_list" /proc/$P/task/$t/status; sudo cat /proc/$P/task/$t/{syscall,wchan,stack}; echo
  sudo timeout 1 strace -p "$t" 2>&1 | head -30
  for i in 1 2 3; do sudo gdb -batch -p "$t" -ex 'info registers pc sp x30 x8 tpidr' -ex 'x/8i $pc-16' -ex 'bt 8' programs/libkernel.so 2>&1 | grep -v '^\[New\|^warning' | tail -28 | cut -c1-160; done
  for o in /proc/$P/task/*; do echo "$(basename $o) $(awk '{print $3, $14, $15}' $o/stat) $(sudo cat $o/wchan) $(grep SigPnd $o/status)"; done | head -40
done
echo "====== end of stuck"
pkill -f "androgsi-cli boot" # nothing more comes
