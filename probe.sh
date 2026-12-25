for t in aosp_arm64-userdebug/latest/raw/aosp_arm64-img-17174557.zip aosp_arm64_only-userdebug/latest/raw/aosp_arm64_only-img-17174557.zip gsi_gms_arm64-userdebug/latest/raw/gsi_gms_arm64-img-17174557.zip; do
  echo "== $t"; curl -sIL -m 40 https://ci.android.com/builds/submitted/17174557/$t | grep -iE "^HTTP|content-length|content-type"; done
