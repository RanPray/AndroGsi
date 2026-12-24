B=17174557; T=aosp_cf_arm64_only_phone-userdebug; F=aosp_cf_arm64_only_phone-img-$B.zip
curl -sSfL -o cf.zip "https://ci.android.com/builds/submitted/$B/$T/latest/raw/$F"; ls -la cf.zip; mkdir cf; unzip -l cf.zip; unzip -o -q cf.zip -d cf; rm cf.zip
sudo apt-get install -y -q erofs-utils android-sdk-libsparse-utils lz4 > /dev/null 2>&1
cd cf; file super.img; simg2img super.img s.raw && rm super.img
cat > /tmp/lp.py <<'P'
# Splits a raw super image into its logical partitions.
import struct,sys
f=open(sys.argv[1],'rb'); f.seek(4096); g=f.read(4096)
assert struct.unpack_from('<I',g)[0]==0x616c4467
msize,slots=struct.unpack_from('<II',g,40)
f.seek(4096*3); h=f.read(msize)
assert struct.unpack_from('<I',h)[0]==0x414C5030
hs=struct.unpack_from('<I',h,8)[0]; tab=[struct.unpack_from('<III',h,80+i*12) for i in range(4)]
ext=[struct.unpack_from('<QIQI',h,hs+tab[1][0]+i*tab[1][2]) for i in range(tab[1][1])]
for i in range(tab[0][1]):
    n,a,first,num,gr=struct.unpack_from('<36sIIII',h,hs+tab[0][0]+i*tab[0][2]); n=n.rstrip(b'\0').decode()
    if not num: continue
    with open(n.removesuffix('_a')+'.img','wb') as o:
        for s,t,d,_ in ext[first:first+num]:
            f.seek(d*512); left=s*512
            while left: b=f.read(min(left,1<<22)); o.write(b); left-=len(b)
    print(n,sum(e[0] for e in ext[first:first+num])*512)
P
python3 /tmp/lp.py s.raw; rm s.raw
for i in vendor odm vendor_dlkm odm_dlkm system_dlkm; do
 [ -f $i.img ] || continue; file $i.img | grep -q sparse && simg2img $i.img r && mv r $i.img; echo "== $i"; file $i.img
 mkdir m_$i; sudo mount -o ro,loop $i.img m_$i && (cd m_$i; sudo find . -type f -printf '%s %p\n' | sort -k2 | grep -v -E '\.ko$')
done
echo "== props"; cat m_vendor/build.prop m_odm/etc/build.prop; echo "== manifest"; cat m_vendor/etc/vintf/manifest.xml m_vendor/etc/selinux/plat_sepolicy_vers.txt
echo "== fstab"; cat m_vendor/etc/fstab.cf.*; echo "== rc"; cat m_vendor/etc/init/hw/*.rc
