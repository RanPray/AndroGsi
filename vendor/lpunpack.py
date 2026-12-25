"""lpunpack.py <raw super image> <folder> <name>...: takes logical partitions out of Android's `super`."""
import struct, sys

f = open(sys.argv[1], 'rb')
f.seek(4096 * 3)  # the first copy of the partition table, behind the reserved block and two copies of the geometry
h = f.read(1 << 20)
assert struct.unpack_from('<I', h)[0] == 0x414C5030, 'no partition table'
size = struct.unpack_from('<I', h, 8)[0]
table = [struct.unpack_from('<III', h, 80 + i * 12) for i in range(2)]  # partitions, extents: offset, count, entry size
extents = [struct.unpack_from('<QIQI', h, size + table[1][0] + i * table[1][2]) for i in range(table[1][1])]
for i in range(table[0][1]):
    name, _, first, n, _ = struct.unpack_from('<36sIIII', h, size + table[0][0] + i * table[0][2])
    name = name.rstrip(b'\0').decode().removesuffix('_a')
    if name not in sys.argv[3:]: continue
    with open(f'{sys.argv[2]}/{name}.img', 'wb') as o:
        for sectors, _, start, _ in extents[first:first + n]:
            f.seek(start * 512)
            for left in range(sectors * 512, 0, -(1 << 22)): o.write(f.read(min(left, 1 << 22)))
