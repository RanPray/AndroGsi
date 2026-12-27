//! A phone maker's own update, as its website has it: a zip with payload.bin, which holds every partition in packed pieces
//! (system/update_engine's update_metadata.proto). Taken are the parts of the system; the vendor side stays AndroGsi's.
use crate::{msg, rom};
use std::fs::File;
use std::io::{self, Error, Read};
use std::os::unix::fs::FileExt;

/// The partitions of the system, in the order of their disks. Not vendor, odm and what belongs to a chip.
pub const PARTS: [&str; 4] = ["system", "system_ext", "product", "mi_ext"];

#[derive(Clone, Debug, PartialEq)]
pub struct Part { pub name: String, pub size: u64, ops: Vec<Op> }
#[derive(Clone, Debug, PartialEq, Default)]
struct Op { kind: u64, at: u64, len: u64, to: Vec<(u64, u64)> }

fn broken() -> Error { Error::other(msg!("The file is damaged. Download it again.")) }

/// The fields of a message: their numbers, and a value or the bytes of one with a length.
struct Fields<'a>(&'a [u8]);
enum Value<'a> { Number(u64), Bytes(&'a [u8]) }
impl Fields<'_> {
    fn number(&mut self) -> Option<u64> {
        let mut v = 0;
        for i in 0..10 { let (c, rest) = self.0.split_first()?; self.0 = rest; v |= ((c & 127) as u64) << (7 * i); if *c < 128 { return Some(v); } }
        None
    }
}
impl<'a> Iterator for Fields<'a> {
    type Item = io::Result<(u64, Value<'a>)>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() { return None; }
        let mut one = || {
            let key = self.number()?;
            let n = match key & 7 { 0 => return Some((key >> 3, Value::Number(self.number()?))), 1 => 8, 2 => self.number()? as usize, 5 => 4, _ => return None };
            let (b, rest) = self.0.split_at_checked(n)?;
            self.0 = rest;
            Some((key >> 3, Value::Bytes(b)))
        };
        let r = one().ok_or_else(broken);
        if r.is_err() { self.0 = &[]; }
        Some(r)
    }
}

/// The system's partitions in the payload.bin that stands at `start` of `f`.
pub fn read(f: &File, start: u64) -> io::Result<Vec<Part>> {
    let mut h = [0; 24];
    f.read_exact_at(&mut h, start)?;
    let be = |i: usize| u64::from_be_bytes(h[i..i + 8].try_into().unwrap());
    let (size, signature) = (be(12), u32::from_be_bytes(h[20..24].try_into().unwrap()) as u64);
    if &h[..4] != b"CrAU" || be(4) != 2 || size > 64 << 20 { return Err(broken()); }
    let mut b = vec![0; size as usize];
    f.read_exact_at(&mut b, start + 24)?;
    let data = start + 24 + size + signature;
    let (mut parts, mut block) = (vec![], 4096);
    for v in Fields(&b) {
        match v? {
            (3, Value::Number(n)) => block = n,
            (13, Value::Bytes(p)) => {
                let mut part = Part { name: String::new(), size: 0, ops: vec![] };
                for v in Fields(p) {
                    match v? {
                        (1, Value::Bytes(n)) => part.name = String::from_utf8_lossy(n).into_owned(),
                        (7, Value::Bytes(i)) => for v in Fields(i) { if let (1, Value::Number(n)) = v? { part.size = n; } },
                        (8, Value::Bytes(o)) => {
                            let mut op = Op::default();
                            for v in Fields(o) {
                                match v? {
                                    (1, Value::Number(n)) => op.kind = n,
                                    (2, Value::Number(n)) => op.at = data.checked_add(n).ok_or_else(broken)?,
                                    (3, Value::Number(n)) => op.len = n,
                                    (6, Value::Bytes(e)) => {
                                        let mut to = (0, 0);
                                        for v in Fields(e) { match v? { (1, Value::Number(n)) => to.0 = n, (2, Value::Number(n)) => to.1 = n, _ => {} } }
                                        op.to.push(to);
                                    }
                                    _ => {}
                                }
                            }
                            part.ops.push(op);
                        }
                        _ => {}
                    }
                }
                if PARTS.contains(&part.name.as_str()) { parts.push(part); }
            }
            _ => {}
        }
    }
    if block != 4096 { return Err(broken()); }
    parts.sort_by_key(|p| PARTS.iter().position(|n| *n == p.name));
    if parts.first().is_none_or(|p| p.name != "system") { return Err(Error::other(msg!("This file holds no GSI"))); }
    Ok(parts)
}

impl Part {
    /// Unpacks the partition into `out`, which is new, and returns the checksum of what `out` has to hold.
    // shortcut: pieces that are not packed go unchecked (the others carry their own checksums), until a damaged download gets through.
    pub fn unpack(&self, f: &File, out: &File, props: &mut rom::Props, mut at: impl FnMut(u64) -> io::Result<()>) -> io::Result<u32> {
        let (mut done, mut raw, mut b) = (0, vec![], vec![]);
        out.set_len(self.size)?;
        for op in &self.ops {
            let room = op.to.iter().try_fold(0u64, |s, e| s.checked_add(e.1)).filter(|n| *n <= 1 << 18).ok_or_else(broken)? as usize * 4096;
            if matches!(op.kind, 0 | 1 | 8) {
                if op.len > 1 << 30 { return Err(broken()); }
                raw.resize(op.len as usize, 0);
                f.read_exact_at(&mut raw, op.at).map_err(|_| broken())?;
                b.clear();
                match op.kind {
                    0 => b.extend_from_slice(&raw),
                    1 => { bzip2::read::BzDecoder::new(&raw[..]).take(room as u64 + 1).read_to_end(&mut b).map_err(|_| broken())?; }
                    _ => { lzma_rust2::XzReader::new(&raw[..], true).take(room as u64 + 1).read_to_end(&mut b).map_err(|_| broken())?; }
                }
                if b.len() != room { return Err(broken()); }
                props.look(&b);
                let mut rest = &b[..];
                for (block, n) in &op.to {
                    let (now, later) = rest.split_at(*n as usize * 4096);
                    if block.checked_add(*n).is_none_or(|e| e > self.size.div_ceil(4096)) { return Err(broken()); }
                    // Zeros take no storage.
                    for (i, c) in now.chunks(1 << 16).enumerate() { if c.iter().any(|x| *x != 0) { out.write_all_at(c, block * 4096 + ((i as u64) << 16))?; } }
                    rest = later;
                }
            } else if !matches!(op.kind, 6 | 7) {
                // The pieces of an update that changes an older system instead of bringing a whole one.
                return Err(Error::other(msg!("This file only updates an older version. Pick the full firmware.")));
            }
            done += room as u64;
            at(done.min(self.size))?;
        }
        out.set_len(self.size)?;
        rom::checksum(out, self.size, &mut |_| Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn number(o: &mut Vec<u8>, mut v: u64) { while v > 127 { o.push(v as u8 | 128); v >>= 7; } o.push(v as u8); }
    fn field(o: &mut Vec<u8>, n: u64, v: u64) { number(o, n << 3); number(o, v); }
    fn bytes(o: &mut Vec<u8>, n: u64, b: &[u8]) { number(o, n << 3 | 2); number(o, b.len() as u64); o.extend(b); }

    #[test]
    fn a_makers_update() {
        let d = std::env::temp_dir().join(format!("androgsi-payload-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let page = |c: u8| vec![c; 4096];
        let mut bz = bzip2::write::BzEncoder::new(vec![], bzip2::Compression::fast());
        bz.write_all(&page(2)).unwrap();
        let mut xz = lzma_rust2::XzWriter::new(vec![], lzma_rust2::XzOptions::with_preset(1)).unwrap();
        xz.write_all(&[page(3), page(4)].concat()).unwrap();
        let packed = [(0, page(1), vec![(0, 1)]), (1, bz.finish().unwrap(), vec![(1, 1)]), (8, xz.finish().unwrap(), vec![(5, 1), (2, 1)]), (6, vec![], vec![(3, 2)])];
        let (mut ops, mut data) = (vec![], vec![]);
        for (kind, b, to) in &packed {
            let mut o = vec![];
            field(&mut o, 1, *kind); field(&mut o, 2, data.len() as u64); field(&mut o, 3, b.len() as u64);
            for (at, n) in to { let mut e = vec![]; field(&mut e, 1, *at); field(&mut e, 2, *n); bytes(&mut o, 6, &e); }
            bytes(&mut ops, 8, &o);
            data.extend(b);
        }
        let mut manifest = vec![];
        field(&mut manifest, 3, 4096);
        for name in ["product", "vendor", "system"] {
            let (mut p, mut info) = (vec![], vec![]);
            field(&mut info, 1, 6 * 4096);
            bytes(&mut p, 1, name.as_bytes()); bytes(&mut p, 7, &info); p.extend(&ops);
            bytes(&mut manifest, 13, &p);
        }
        let mut file = b"some zip".to_vec();
        file.extend(b"CrAU"); file.extend(2u64.to_be_bytes()); file.extend((manifest.len() as u64).to_be_bytes()); file.extend(3u32.to_be_bytes());
        file.extend(&manifest); file.extend(b"sig"); file.extend(&data);
        std::fs::write(d.join("in"), &file).unwrap();
        let f = File::open(d.join("in")).unwrap();
        let parts = read(&f, 8).unwrap();
        assert_eq!(parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["system", "product"]);
        let out = File::options().read(true).write(true).create(true).truncate(true).open(d.join("out")).unwrap();
        parts[0].unpack(&f, &out, &mut rom::Props::default(), |_| Ok(())).unwrap();
        assert!(std::fs::read(d.join("out")).unwrap() == [page(1), page(2), page(4), page(0), page(0), page(3)].concat());
        // A byte of the packed pieces is wrong.
        let n = file.len() - 40; file[n] ^= 1;
        std::fs::write(d.join("in"), &file).unwrap();
        assert!(parts[0].unpack(&File::open(d.join("in")).unwrap(), &out, &mut rom::Props::default(), |_| Ok(())).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }
}
