set -x
API=https://androidbuildinternal.googleapis.com/android/internal/build/v3
for b in aosp-android-latest-release aosp-main; do
  curl -sS -m 60 -o s.json "https://ci.android.com/builds/branches/$b/status.json"; head -c 300 s.json; echo
  python3 - <<'P'
import json
try: d=json.load(open('s.json'))
except Exception as e: print('no',e); raise SystemExit
for t in d.get('targets',[]):
    if 'arm64' in json.dumps(t.get('target',t))[:300]: print(json.dumps(t)[:300])
P
done
lscpu; df -h .; getconf PAGESIZE; uname -a; ls /dev/kvm
