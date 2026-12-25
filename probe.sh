for r in eyzner/LineageOS-GSI Mooments1/LineageOS_Trebledroid TrebleDroid/treble_experimentations; do echo "== $r"; curl -sS "https://api.github.com/repos/$r/releases?per_page=3" | jq -r '.[]|.tag_name,(.assets[]|[.name,.size,.browser_download_url]|@tsv)'; done
API=https://androidbuildinternal.googleapis.com/android/internal/build/v3
for t in aosp_arm64-userdebug aosp_arm64-trunk_staging-userdebug aosp_arm64_only-userdebug aosp_arm64-user gsi_arm64-userdebug; do for b in aosp-android-latest-release aosp-main aosp-main-throttled aosp-gsi; do
 echo "== $b $t"; curl -sS -m 30 "$API/builds?branch=$b&target=$t&buildAttemptStatus=complete&buildType=submitted&maxResults=1&successful=true" | jq -c '.builds[0]|[.buildId,.releaseCandidateName,.creationTimestamp]' 2>/dev/null; done; done
