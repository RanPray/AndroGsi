
cat > /tmp/x.py <<'P'
import struct,sys,zipfile,lzma,bz2,concurrent.futures as cf,os
sys.argv_=sys.argv
src=sys.argv[1]; want=sys.argv[2:]
f=open(src,'rb'); z=zipfile.ZipFile(f); i=z.getinfo('payload.bin'); f.seek(i.header_offset+26); a,b=struct.unpack('<HH',f.read(4)); base=i.header_offset+30+a+b; f.seek(base)
h=f.read(24); v,m,s=struct.unpack('>QQI',h[4:]); d=f.read(m); data=base+24+m+s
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
def one(a):
    out,op=a; o=list(fields(op)); g=dict(o); k=g.get(1,0); at=data+g.get(2,0); n=g.get(3,0)
    r=open(src,'rb'); r.seek(at); x=r.read(n) if n else b''
    if k==8: x=lzma.decompress(x)
    elif k==1: x=bz2.decompress(x)
    elif k in (6,7): return k
    elif k!=0: return k
    w=open(out,'r+b'); p=0
    for j,e in o:
        if j==6:
            e=dict(fields(e)); w.seek(e.get(1,0)*4096); l=e[2]*4096; w.write(x[p:p+l]); p+=l
    return k
jobs=[]
for k,x in fields(d):
    if k==13:
        q=list(fields(x)); n=[y for j,y in q if j==1][0].decode()
        if n in want:
            sz=[dict(fields(y)).get(1) for j,y in q if j==7][0]; o=n+'.img'; open(o,'wb').truncate(sz); jobs+=[(o,y) for j,y in q if j==8]
if __name__=='__main__':
    from collections import Counter
    with cf.ProcessPoolExecutor() as e: print(Counter(e.map(one,jobs,chunksize=8)))
P
sudo apt-get install -y -q aria2 erofs-utils > /dev/null 2>&1
aria2c -q -x8 -s8 -k1M -o rom.zip "https://rom.download.nubia.com/Europe%26Asia/NX809J/REDMAGICOS11.0.19MR2/update.zip"
mkdir m; time python3 /tmp/x.py rom.zip vendor odm system
T=$(ls -d $ANDROID_HOME/build-tools/* | tail -1)
for i in vendor odm system; do mkdir m/$i; file -s $i.img | cut -c1-80; sudo mount -o ro,loop $i.img m/$i; done
for d in m/*; do echo "$d: $(sudo ls $d | tr '\n' ' ' | cut -c1-200)"; done
S=m/system/system/framework/framework.jar; mkdir fj; (cd fj; sudo unzip -q -o ../$S '*.dex'); sudo chmod -R a+r fj
cat > /tmp/q.py <<'P'
import sys,re
cur=[]; on=False
for l in open(sys.argv[1],errors='replace'):
    if re.match(r'^[0-9a-f]{6}:.*\|\[[0-9a-f]+\]',l): on=any(l.rstrip().find(x)>0 for x in sys.argv[2:])
    if on: print(re.sub(r'^[0-9a-f]+: [0-9a-f .]+\|','|',l.strip())[:200])
    if on and l.startswith('      catches'): on=False
P

sed -i "s/if on: print/if on and '|' in l: print/" /tmp/q.py
mkdir ss; for j in $(sudo find m/system/system/framework -name '*.jar') $(sudo find m/system/system/system_ext/framework m/system/system/product/framework -name '*.jar' 2>/dev/null); do sudo unzip -p $j '*.dex' 2>/dev/null | grep -c -a "server/am/PerfLogService" | sed "s|^|$j |"; done | grep -v " 0$"
cat m/system/system/build.prop | grep -iE "type|zte|debug|tags" | head -20
(cd ss; sudo unzip -q -o ../m/system/system/framework/services.jar '*.dex'); sudo chmod -R a+r ss
for d in ss/*.dex; do $T/dexdump -d $d 2>/dev/null > d.txt; echo "=== $d"; grep -c "Class descriptor.*PerfLogService" d.txt; grep "Class descriptor.*server/.*[Vv]endor.*Factory\|Class descriptor.*PerfLog" d.txt; python3 -I /tmp/q.py d.txt "BaseSystemServiceFactory.makeVendorSystemServices"; done > ss.txt; wc ss.txt; head -700 ss.txt
