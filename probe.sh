cat > /tmp/z.py <<'P'
import urllib.request,zipfile,io,sys
class R(io.RawIOBase):
    def __init__(s,u):
        s.u=u; s.p=0; r=urllib.request.urlopen(urllib.request.Request(u,method='HEAD')); s.n=int(r.headers['Content-Length']); print(u, s.n, r.headers['Last-Modified'])
    def seekable(s): return True
    def readable(s): return True
    def seek(s,o,w=0): s.p=o if w==0 else s.p+o if w==1 else s.n+o; return s.p
    def tell(s): return s.p
    def read(s,n=-1):
        if n<0: n=s.n-s.p
        if n==0 or s.p>=s.n: return b''
        b=urllib.request.urlopen(urllib.request.Request(s.u,headers={'Range':f'bytes={s.p}-{min(s.p+n,s.n)-1}'})).read(); s.p+=len(b); return b
z=zipfile.ZipFile(R(sys.argv[1]))
for i in z.infolist(): print('file',i.filename,i.file_size,i.compress_type)
for i in z.infolist():
    if i.file_size<5000 and i.filename.endswith(('.txt','metadata')): print('==',i.filename); print(z.read(i)[:1800].decode(errors='replace'))
P
for u in https://rom.download.nubia.com/Europe/NX809J/REDMAGICOS11.0.19/update.zip https://rom.download.nubia.com/Europe%26Asia/NX809J/REDMAGICOS11.0.19MR2/update.zip; do timeout 60 python3 /tmp/z.py $u; done
