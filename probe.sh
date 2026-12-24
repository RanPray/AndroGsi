API=https://androidbuildinternal.googleapis.com/android/internal/build/v3
B=17174557; T=aosp_cf_arm64_only_phone-userdebug
curl -sS "https://ci.android.com/builds/branches/aosp-android-latest-release/status.json" | python3 -c "
import json,sys
for t in json.load(sys.stdin)['targets']: print(t['name'],t['last_known_good_build'])"
curl -sS "$API/builds/$B/$T/attempts/latest/artifacts?maxResults=1000" | python3 -c "
import json,sys
d=json.load(sys.stdin)
for a in d.get('artifacts',[]): print(a['name'],a.get('size'))
print(str(d)[:300])" | grep -v -E 'test|\.txt|symbols' | head -60
F=aosp_cf_arm64_only_phone-img-$B.zip
curl -sSfL -o cf.zip "$API/builds/$B/$T/attempts/latest/artifacts/$F/url?redirect=true"; ls -la cf.zip; mkdir cf; unzip -o -q cf.zip -d cf; ls -la cf; file cf/*.img
sudo apt-get install -y -q erofs-utils android-sdk-libsparse-utils f2fs-tools > /dev/null 2>&1
cd cf; for i in vendor odm vendor_dlkm odm_dlkm system_dlkm; do
 [ -f $i.img ] || continue; file $i.img | grep -q sparse && simg2img $i.img r && mv r $i.img; echo "== $i"; file $i.img
 mkdir m_$i; sudo mount -o ro,loop $i.img m_$i && (cd m_$i; sudo find . -type f -printf '%s %p\n' | sort -k2 | grep -v -E '\.ko$')
done
