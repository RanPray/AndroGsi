"""unused.py <vendor folder>: deletes the libraries that nothing left in it asks for. What is opened by name while it runs lies in
folders of its own (hw, egl, soundfx, mediadrm, androgsi) and counts as asked for."""
import os, re, subprocess, sys
top = sys.argv[1]
def needs(p): return re.findall(r'\(NEEDED\).*\[(.+)\]', subprocess.run(['readelf', '-dW', p], capture_output=True, text=True).stdout)
libs = {f: f'{top}/lib64/{f}' for f in os.listdir(f'{top}/lib64') if f.endswith('.so') and os.path.isfile(f'{top}/lib64/{f}')}
todo = [os.path.join(d, f) for d, _, files in os.walk(top) for f in files if d != f'{top}/lib64' and not os.path.islink(os.path.join(d, f))]
seen = set()
while todo:
    with open(p := todo.pop(), 'rb') as f:
        if f.read(4) != b'\x7fELF': continue
    for n in needs(p):
        if n in libs and n not in seen: seen.add(n); todo.append(libs[n])
size = 0
for n, p in libs.items():
    if n not in seen: size += os.path.getsize(p); os.remove(p)
print(f'{len(libs) - len(seen)} of {len(libs)} libraries deleted, {size >> 20} MB')
