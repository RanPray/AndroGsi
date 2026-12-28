cat > /tmp/p.py <<'P'
import struct,sys
f=open(sys.argv[1],'rb'); import zipfile
z=zipfile.ZipFile(f); i=z.getinfo('payload.bin'); f.seek(i.header_offset+26); a,b=struct.unpack('<HH',f.read(4)); f.seek(a+b,1)
h=f.read(24); assert h[:4]==b'CrAU'; v,m,s=struct.unpack('>QQI',h[4:]); d=f.read(m)
def fields(b):
    p=0
    def num():
        nonlocal p
        v=k=0
        while True:
            c=b[p]; p+=1; v|=(c&127)<<k; k+=7
            if c<128: return v
    while p<len(b):
        k=num(); t=k&7
        if t==0: yield k>>3,num()
        else:
            n={1:8,5:4}.get(t) or num(); yield k>>3,b[p:p+n]; p+=n
for k,x in fields(d):
    if k==13:
        q=list(fields(x)); n=[y for j,y in q if j==1][0].decode(); sz=[dict(fields(y)).get(1) for j,y in q if j==7]; print('part',n,sz)
P
sudo apt-get install -y -q aria2 erofs-utils e2fsprogs > /dev/null 2>&1
aria2c -q -x8 -s8 -k1M -o rom.zip "https://rom.download.nubia.com/Europe%26Asia/NX809J/REDMAGICOS11.0.19MR2/update.zip" & D=$!
git fetch -q --depth 1 origin boot; git worktree add -q ../b FETCH_HEAD; (cd ../b/rust; sudo apt-get install -y -q libasound2-dev > /dev/null 2>&1; cargo build --release 2>&1 | tail -2); wait $D
python3 /tmp/p.py rom.zip
mkdir data; ANDROGSI_DATA=$PWD/data ../b/rust/target/release/androgsi-cli import rom.zip 2>/dev/null | tail -4; rm rom.zip; ls -la data/os/1; mkdir m
T=$(ls -d $ANDROID_HOME/build-tools/* | tail -1); n=0
for i in data/os/1/*.img; do file -s $i | cut -c1-150; mkdir -p m/$n; sudo mount -o ro,loop $i m/$n && { echo "== $n $i"; sudo ls m/$n; }; n=$((n+1)); done

S=m/1/system; sudo grep -rl "framework-zte-res" $S/framework $S/lib64 $S/bin $S/etc 2>/dev/null
mkdir fj; for j in framework services; do mkdir fj/$j; (cd fj/$j; sudo unzip -q -o ../../$S/framework/$j.jar '*.dex'); done; sudo chmod -R a+r fj
cat > /tmp/q.py <<'P'
import sys,re
w=sys.argv[2:]; cur=[]; name=''
def out():
    t='\n'.join(cur)
    if any(x in t for x in w): print('#### '+name); print('\n'.join(l[:190] for l in [re.sub(r'^[0-9a-f]+: [0-9a-f .]+\|','|',l.strip()) for l in cur][:260]))
for l in open(sys.argv[1],errors='replace'):
    if re.match(r'^[0-9a-f]+: +\|\[',l) or re.match(r'^[0-9a-f]{6}:.*\|\[[0-9a-f]+\]',l): out(); cur=[]; name=l.strip()
    cur.append(l.rstrip())
out()
P
for d in fj/*/*.dex; do $T/dexdump -d $d 2>/dev/null > d.txt; grep -q "framework-zte-res\|framework-res-zpub" d.txt && { echo "=== $d"; python3 -I /tmp/q.py d.txt framework-zte-res framework-res-zpub; }; done | head -900
for l in $S/lib64/libandroidfw.so $S/lib64/libandroid_runtime.so $S/bin/idmap2d; do echo "-- $l"; sudo strings $l | grep -iE "zte|zpub|mifavor|androidzte|framework-res" | head -20; done
sudo cat $S/build.prop m/0/etc/build.prop m/2/etc/build.prop | grep -v "^#" | grep -iE "zte|mfv|mifavor|nubia|redmagic|characteristics|feature" | head -40
