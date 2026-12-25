for b in aosp-android14-release aosp-android14-gsi aosp-android15-release aosp-android15-gsi aosp-android16-release aosp-android16-gsi aosp-android17-gsi aosp-android17-release aosp-android-latest-release aosp-main aosp-main-throttled aosp-android14-tests-release aosp-android15-tests-release; do
 for t in aosp_cf_arm64_only_phone-userdebug aosp_cf_arm64_phone-userdebug aosp_arm64-userdebug; do
  for v in "" -trunk_staging -bp1a -ap3a -ap2a -ap4a; do T=${t%-userdebug}$v-userdebug
  r=$(curl -s -m 30 -o /dev/null -w '%{http_code} %{redirect_url}' "https://ci.android.com/builds/latest/branches/$b/targets/$T/view/BUILD_INFO"); case "$r" in 30*) echo "$b $T $r";; esac; done; done; done
