sudo apt-get install -y -q erofs-utils android-sdk-libsparse-utils > /dev/null 2>&1
git fetch -q --depth 1 origin boot; git show FETCH_HEAD:vendor/lpunpack.py > /tmp/lpunpack.py
get() { mkdir -p $1; cd $1; curl -sSfL -o cf.zip "https://ci.android.com/builds/submitted/$1/$2/latest/raw/${2%-*}-img-$1.zip" || { curl -sSfL -o cf.zip "https://ci.android.com/builds/submitted/$1/$2/latest/raw/$3-img-$1.zip"; }; unzip -o -q cf.zip super.img; rm cf.zip; simg2img super.img s.raw; rm super.img; python3 /tmp/lpunpack.py s.raw . vendor; rm s.raw; mkdir m; sudo mount -o ro,loop vendor.img m; cd ..; }
for t in 13282034/aosp_cf_arm64_only_phone-trunk_staging-userdebug 10449138/aosp_cf_arm64_phone-trunk_staging-userdebug 10313682/aosp_cf_arm64_phone-userdebug; do for z in aosp_cf_arm64_only_phone-img-${t%%/*}.zip aosp_cf_arm64_phone-img-${t%%/*}.zip BUILD_INFO; do echo "$t $z $(curl -s -o /dev/null -L -r 0-10 -w '%{http_code}' https://ci.android.com/builds/submitted/$t/latest/raw/$z)"; done; done
get 17174557 aosp_cf_arm64_only_phone-userdebug aosp_cf_arm64_only_phone
sudo chmod -R a+rX . 2>/dev/null; N=$PWD/17174557/m
ls $N/apex
for a in com.android.hardware.keymint.rust_nonsecure com.android.hardware.gatekeeper.nonsecure; do echo "== $a"; mkdir x; (cd x; sudo unzip -q $N/apex/$a.apex; file apex_payload.img; mkdir p; sudo mount -o ro,loop apex_payload.img p; sudo find p -type f | grep -v lost; sudo cat p/etc/*.rc p/etc/vintf/*.xml
 for b in $(sudo find p/bin p/lib64 -type f); do echo "-- $b"; sudo readelf -dW $b | grep -E "NEEDED|RUNPATH" | awk '{print $NF}' | tr '\n' ' '; echo; sudo readelf -VW $b | grep -oE "Name: [A-Z_0-9]+" | sort -u | tr '\n' ' '; done; sudo umount p); sudo rm -rf x; done
