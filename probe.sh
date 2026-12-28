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
git fetch -q --depth 1 origin boot; git worktree add -q ../b FETCH_HEAD; (cd ../b/rust; sed -i 's/PARTS: \[&str; 4\] = \[/PARTS: [\&str; 6] = ["vendor", "odm", /' src/payload.rs; grep -n 'PARTS:' src/payload.rs; sudo apt-get install -y -q libasound2-dev > /dev/null 2>&1; cargo build --release 2>&1 | tail -2); wait $D
python3 /tmp/p.py rom.zip
mkdir data; ANDROGSI_DATA=$PWD/data ../b/rust/target/release/androgsi-cli import rom.zip 2>/dev/null | tail -4; rm rom.zip; ls -la data/os/1; mkdir m
T=$(ls -d $ANDROID_HOME/build-tools/* | tail -1); n=0
for i in data/os/1/*.img; do file -s $i | cut -c1-150; mkdir -p m/$n; sudo mount -o ro,loop $i m/$n && { echo "== $n $i"; sudo ls m/$n; }; n=$((n+1)); done


for d in m/*; do echo "$d: $(sudo ls $d | tr '\n' ' ' | cut -c1-200)"; done
S=$(sudo find m -maxdepth 4 -name framework.jar -path '*system/framework*' | head -1); mkdir fj; (cd fj; sudo unzip -q -o ../$S '*.dex'); sudo chmod -R a+r fj
cat > /tmp/q.py <<'P'
import sys,re
cur=[]; on=False
for l in open(sys.argv[1],errors='replace'):
    if re.match(r'^[0-9a-f]{6}:.*\|\[[0-9a-f]+\]',l): on=any(l.rstrip().find(x)>0 for x in sys.argv[2:])
    if on: print(re.sub(r'^[0-9a-f]+: [0-9a-f .]+\|','|',l.strip())[:200])
    if on and l.startswith('      catches'): on=False
P
for d in fj/*.dex; do $T/dexdump -d $d 2>/dev/null > d.txt; echo "=== $d"; python3 -I /tmp/q.py d.txt "android.mifavor.MFVUtils.<clinit>" "ZteFeature.<clinit>" "MFVFeature.<clinit>"; done | head -400
for p in $(sudo find m -name '*.prop' -not -path '*/apex/*'); do echo "-- $p"; sudo grep -v '^#' $p | grep -iE "zte|mfv|mifavor|nubia|redmagic|feature|respkg" | head -60; done
sudo ls -R $(for d in m/*; do echo $d/etc; done) 2>/dev/null | grep -iE "zte|mifavor|nubia|feature" | head -60
