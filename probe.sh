sudo apt-get install -y -q erofs-utils android-sdk-libsparse-utils > /dev/null 2>&1
git fetch -q --depth 1 origin boot; git show FETCH_HEAD:vendor/lpunpack.py > /tmp/lpunpack.py
get() { mkdir -p $1; cd $1; curl -sSfL -o cf.zip "https://ci.android.com/builds/submitted/$1/$2/latest/raw/${2%-*}-img-$1.zip" || { curl -sSfL -o cf.zip "https://ci.android.com/builds/submitted/$1/$2/latest/raw/$3-img-$1.zip"; }; unzip -o -q cf.zip super.img; rm cf.zip; simg2img super.img s.raw; rm super.img; python3 /tmp/lpunpack.py s.raw . vendor; rm s.raw; mkdir m; sudo mount -o ro,loop vendor.img m; cd ..; }
get 17174556 aosp_cf_arm64_phone-userdebug aosp_cf_arm64_phone
get 13282034 aosp_cf_arm64_only_phone-trunk_staging-userdebug aosp_cf_arm64_only_phone
sudo chmod -R a+rX . 2>/dev/null; O=$PWD/17174556/m N=$PWD/13282034/m
for f in $O/lib64/hw/android.hardware.audio@7.1-impl.ranchu.so $O/bin/hw/android.hardware.graphics.composer3-service.ranchu $O/lib64/libminigbm_gralloc.so; do echo "== strings $f"; sudo strings $f | grep -E "^(ro|vendor|persist|debug)\.|/dev/|/vendor"; done
sudo cat $O/etc/primary_audio_policy_configuration.xml | head -60
ls $N/apex
for a in com.android.hardware.keymint.rust_nonsecure com.android.hardware.gatekeeper.nonsecure; do echo "== $a"; mkdir x; (cd x; sudo unzip -q $N/apex/$a.apex; file apex_payload.img; mkdir p; sudo mount -o ro,loop apex_payload.img p; sudo find p -type f | grep -v lost; sudo cat p/etc/*.rc p/etc/vintf/*.xml
 for b in $(sudo find p/bin p/lib64 -type f); do echo "-- $b"; sudo readelf -dW $b | grep -E "NEEDED|RUNPATH" | awk '{print $NF}' | tr '\n' ' '; echo; sudo readelf -VW $b | grep -oE "Name: [A-Z_0-9]+" | sort -u | tr '\n' ' '; done; sudo umount p); sudo rm -rf x; done
echo "== vndk"; sudo readelf -dW $O/lib64/egl/libGLES_mesa.so | grep NEEDED | head; ls $O/lib64 | tr '\n' ' '
