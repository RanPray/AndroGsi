API=https://androidbuildinternal.googleapis.com/android/internal/build/v3
B=17174557; T=aosp_cf_arm64_only_phone-userdebug; F=aosp_cf_arm64_only_phone-img-$B.zip
for u in "$API/builds/$B/$T/attempts/latest/artifacts?maxResults=10" "$API/builds/$B/$T/attempts/latest/artifacts/$F/url?redirect=true" "https://ci.android.com/builds/submitted/$B/$T/latest/raw/$F" "https://ci.android.com/builds/submitted/$B/$T/latest"; do
 echo "== $u"; curl -sS -m 60 -o o -w '%{http_code} %{size_download} %{redirect_url}\n' "$u"; head -c 400 o | tr '\n' ' '; echo; grep -o 'artifactUrl[^,]*' o | cut -c1-300; grep -oE '"name":"[^"]*"' o | sort -u | head -80
done
