B=17174557; T=aosp_cf_arm64_only_phone-userdebug; F=aosp_cf_arm64_only_phone-img-$B.zip
curl -sSfL -o cf.zip "https://ci.android.com/builds/submitted/$B/$T/latest/raw/$F"; ls -la cf.zip; mkdir cf; unzip -l cf.zip; unzip -o -q cf.zip -d cf; rm cf.zip
sudo apt-get install -y -q erofs-utils android-sdk-libsparse-utils lz4 > /dev/null 2>&1
cd cf; for i in vendor odm vendor_dlkm odm_dlkm system_dlkm; do
 [ -f $i.img ] || continue; file $i.img | grep -q sparse && simg2img $i.img r && mv r $i.img; echo "== $i"; file $i.img
 mkdir m_$i; sudo mount -o ro,loop $i.img m_$i && (cd m_$i; sudo find . -type f -printf '%s %p\n' | sort -k2 | grep -v -E '\.ko$')
done
echo "== props"; cat m_vendor/build.prop m_odm/etc/build.prop; echo "== manifest"; cat m_vendor/etc/vintf/manifest.xml m_vendor/etc/selinux/plat_sepolicy_vers.txt
echo "== fstab"; cat m_vendor/etc/fstab.cf.*; echo "== rc"; cat m_vendor/etc/init/hw/*.rc
