B=17174556; T=aosp_cf_arm64_phone-userdebug; F=aosp_cf_arm64_phone-img-$B.zip
curl -sSfL -o cf.zip "https://ci.android.com/builds/submitted/$B/$T/latest/raw/$F"; ls -la cf.zip; mkdir cf; unzip -l cf.zip; unzip -o -q cf.zip super.img -d cf; rm cf.zip
sudo apt-get install -y -q erofs-utils android-sdk-libsparse-utils lz4 > /dev/null 2>&1
git fetch -q --depth 1 origin boot; git show FETCH_HEAD:vendor/lpunpack.py > /tmp/lpunpack.py
cd cf; simg2img super.img s.raw && rm super.img; python3 /tmp/lpunpack.py s.raw . vendor odm; rm s.raw; file *.img
for i in vendor odm; do mkdir m_$i; sudo mount -o ro,loop $i.img m_$i; echo "== files $i"; (cd m_$i; sudo find . \( -type f -o -type l \) -printf '%s %p %l\n' | sort -k2 | grep -v -E '\.ko$|/lib/|toybox|notice|usr/keylayout|toolbox'); done
sudo bash -c 'for f in m_vendor/build.prop m_odm/etc/build.prop m_vendor/etc/init/*.rc m_vendor/etc/init/hw/*.rc m_vendor/ueventd.rc m_vendor/etc/ueventd.rc m_vendor/etc/fstab.cf.f2fs.hctr2 m_vendor/etc/vintf/manifest.xml m_vendor/etc/selinux/plat_sepolicy_vers.txt; do echo "=== $f"; cat $f; done; ls m_vendor/etc/vintf/manifest m_vendor/etc/fstab*'
