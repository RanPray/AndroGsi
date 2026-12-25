# Which older builds of Cuttlefish carry keys in software, and in which version.
sudo apt-get install -y -q erofs-utils android-sdk-libsparse-utils unzip > /dev/null 2>&1
for b in aosp-android15-gsi aosp-android15-qpr1-gsi aosp-android15-qpr2-gsi aosp-android16-gsi aosp-android16-qpr1-gsi aosp-android16-qpr2-gsi android15-gsi android16-gsi aosp-android-latest-release aosp-main; do for T in aosp_cf_arm64_only_phone aosp_cf_arm64_phone; do for v in userdebug trunk_staging-userdebug; do
  r=$(curl -s -m 30 -o /dev/null -w '%{http_code} %{redirect_url}' "https://ci.android.com/builds/latest/branches/$b/targets/$T-$v/view/BUILD_INFO"); case "$r" in 30*) echo "$b $T-$v $r"; 
  B=$(echo "$r" | grep -oE 'submitted/[0-9]+' | cut -d/ -f2); case $b in *1[56]*) [ -e got-$b ] && continue; touch got-$b
   curl -sSfL --retry 2 -o cf.zip "https://ci.android.com/builds/submitted/$B/$T-$v/latest/raw/$T-img-$B.zip" || { echo "no images"; rm -f got-$b; continue; }
   unzip -q -o cf.zip super.img; rm cf.zip; simg2img super.img super.raw; rm super.img; python3 vendor/lpunpack.py super.raw . vendor; rm super.raw; mkdir -p m; sudo mount -o ro,loop vendor.img m
   ls m/apex m/bin/hw | grep -iE "keym|gatek" | tr '\n' ' '; echo; for a in m/apex/com.android.hardware.keymint*; do unzip -q -o "$a" apex_payload.img; mkdir -p p; sudo mount -o ro,loop apex_payload.img p; ls p/bin/hw; cat p/etc/vintf/*.xml | grep -E "name|version"; sudo umount p; done; sudo umount m; rm vendor.img;; esac;; esac; done; done; done
