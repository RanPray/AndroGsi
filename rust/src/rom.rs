//! A ROM file as it comes: a system image (a GSI) inside a zip, packed with xz, or alone. Android's sparse images are laid out in full. What is
//! written is counted and checked against the zip's own checksum.
use crate::msg;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Error, Read};
use std::os::unix::fs::FileExt;

/// `name`: the image's in the zip, or "". `size`: what comes out of it, `crc`: the zip's checksum of that.
/// `parts`: the partitions of a maker's own firmware, and none of a GSI, which is one image.
#[derive(Clone, Debug, PartialEq)]
pub struct Rom { pub name: String, pub size: u64, pub parts: Vec<crate::payload::Part>, start: u64, packed: u64, how: Packed, crc: Option<u32> }

#[derive(Clone, Copy, Debug, PartialEq)]
enum Packed { No, Deflate, Xz }

fn bad(m: &str) -> Error { Error::other(m.to_string()) }
fn u16_at(b: &[u8], i: usize) -> u64 { u16::from_le_bytes([b[i], b[i + 1]]) as u64 }
fn u32_at(b: &[u8], i: usize) -> u64 { u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as u64 }
fn u64_at(b: &[u8], i: usize) -> u64 { u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) }

/// The image in `f`: `system.img`, or else the largest one.
pub fn read(f: &File) -> io::Result<Rom> {
    let len = f.metadata()?.len();
    let mut head = [0; 4];
    f.read_exact_at(&mut head, 0).map_err(|_| bad(msg!("This file holds no GSI")))?;
    if &head[..2] != b"PK" {
        let xz = head == *b"\xFD7zX";
        let r = Rom { name: String::new(), parts: vec![], size: if xz { xz_size(f, len)? } else { len }, start: 0, packed: len, how: if xz { Packed::Xz } else { Packed::No }, crc: None };
        return kind(&r.sample(f)?).map(|_| r);
    }
    let mut all = entries(f, len)?;
    if let Some(mut r) = all.iter().find(|r| r.name == "payload.bin" && r.how == Packed::No).cloned() {
        r.parts = crate::payload::read(f, r.start)?;
        r.size = r.parts.iter().map(|p| p.size).sum();
        return Ok(r);
    }
    all.retain(|r| r.name.ends_with(".img"));
    all.sort_by_key(|r| (r.name.rsplit('/').next() != Some("system.img"), u64::MAX - r.size));
    for r in all { if kind(&r.sample(f)?).is_ok() { return Ok(r); } }
    Err(bad(msg!("This file holds no GSI")))
}

/// What an xz file unpacks to: the sum of its index, which stands before its last 12 bytes.
fn xz_size(f: &File, len: u64) -> io::Result<u64> {
    let broken = || bad(msg!("The file is incomplete. Download it again."));
    let mut foot = [0; 12];
    f.read_exact_at(&mut foot, len.checked_sub(12).ok_or_else(broken)?)?;
    let n = (u32_at(&foot, 4) + 1) * 4;
    if &foot[10..] != b"YZ" || n + 24 > len || n > 64 << 20 { return Err(broken()); }
    let mut b = vec![0; n as usize];
    f.read_exact_at(&mut b, len - 12 - n)?;
    let mut b = b.into_iter();
    let mut number = || -> Option<u64> {
        let mut v = 0;
        for i in 0..9 { let c = b.next()?; v |= ((c & 127) as u64) << (7 * i); if c < 128 { return Some(v); } }
        None
    };
    let mut sum = || { number().filter(|z| *z == 0)?; (0..number()?).try_fold(0u64, |s, _| { number()?; s.checked_add(number()?) }) };
    // shortcut: of several xz files joined into one only the last counts, and the import says incomplete. No GSI comes so.
    sum().ok_or_else(broken)
}

/// The zip's list of files.
fn entries(f: &File, len: u64) -> io::Result<Vec<Rom>> {
    let broken = || bad(msg!("The file is incomplete. Download it again."));
    // The list's place is written behind it, before a comment of at most 64 KB.
    let n = len.min(66_000);
    let mut tail = vec![0; n as usize];
    f.read_exact_at(&mut tail, len - n)?;
    let end = tail.windows(4).rposition(|w| w == b"PK\x05\x06").filter(|e| e + 22 <= tail.len()).ok_or_else(broken)?;
    let (mut count, mut size, mut at) = (u16_at(&tail, end + 10), u32_at(&tail, end + 12), u32_at(&tail, end + 16));
    if at == 0xFFFF_FFFF || size == 0xFFFF_FFFF || count == 0xFFFF {
        // Numbers that need 64 bits stand in a record of their own, which this one points to.
        if end < 20 || &tail[end - 20..end - 16] != b"PK\x06\x07" { return Err(broken()); }
        let mut b = [0; 56];
        f.read_exact_at(&mut b, u64_at(&tail, end - 12)).map_err(|_| broken())?;
        (count, size, at) = (u64_at(&b, 32), u64_at(&b, 40), u64_at(&b, 48));
    }
    if at.checked_add(size).is_none_or(|e| e > len) || size > 64 << 20 { return Err(broken()); }
    let mut b = vec![0; size as usize];
    f.read_exact_at(&mut b, at)?;
    let (mut i, mut out) = (0, vec![]);
    for _ in 0..count {
        if i + 46 > b.len() || &b[i..i + 4] != b"PK\x01\x02" { return Err(broken()); }
        let (method, crc) = (u16_at(&b, i + 10), u32_at(&b, i + 16) as u32);
        let mut v = [u32_at(&b, i + 24), u32_at(&b, i + 20), u32_at(&b, i + 42)]; // size, packed, place
        let (n, x, c) = (u16_at(&b, i + 28) as usize, u16_at(&b, i + 30) as usize, u16_at(&b, i + 32) as usize);
        if i + 46 + n + x + c > b.len() { return Err(broken()); }
        let name = String::from_utf8_lossy(&b[i + 46..i + 46 + n]).into_owned();
        let mut e = &b[i + 46 + n..i + 46 + n + x];
        while e.len() >= 4 {
            let l = (u16_at(e, 2) as usize).min(e.len() - 4);
            if u16_at(e, 0) == 1 {
                let mut big = e[4..4 + l].chunks_exact(8).map(|c| u64_at(c, 0));
                for v in v.iter_mut().filter(|v| **v == 0xFFFF_FFFF) { *v = big.next().ok_or_else(broken)?; }
            }
            e = &e[4 + l..];
        }
        i += 46 + n + x + c;
        if method != 0 && method != 8 { continue; }
        let mut h = [0; 30];
        if f.read_exact_at(&mut h, v[2]).is_err() || &h[..4] != b"PK\x03\x04" { return Err(broken()); }
        let start = v[2] + 30 + u16_at(&h, 26) + u16_at(&h, 28);
        if start.checked_add(v[1]).is_none_or(|e| e > len) { return Err(broken()); }
        out.push(Rom { name, parts: vec![], size: v[0], start, packed: v[1], how: if method == 8 { Packed::Deflate } else { Packed::No }, crc: Some(crc) });
    }
    Ok(out)
}

/// A part of a file as a stream of its own.
struct Part<'a> { f: &'a File, at: u64, end: u64 }
impl Read for Part<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let n = b.len().min((self.end - self.at) as usize);
        let n = self.f.read_at(&mut b[..n], self.at)?;
        self.at += n as u64;
        Ok(n)
    }
}

impl Rom {
    fn open<'a>(&self, f: &'a File) -> Box<dyn Read + 'a> {
        let p = Part { f, at: self.start, end: self.start + self.packed };
        match self.how {
            Packed::No => Box::new(p),
            Packed::Deflate => Box::new(flate2::read::DeflateDecoder::new_with_buf(p, vec![0; 1 << 20])),
            // It checks the file's own checksums as it goes.
            Packed::Xz => Box::new(lzma_rust2::XzReader::new(io::BufReader::with_capacity(1 << 20, p), true)),
        }
    }
    /// The first 4 KB of the image itself, out of a sparse one too.
    fn sample(&self, f: &File) -> io::Result<Vec<u8>> {
        let mut b = Vec::new();
        self.open(f).take(1 << 20).read_to_end(&mut b)?;
        if b.len() > 28 && u32_at(&b, 0) == SPARSE { let at = (u16_at(&b, 8) + u16_at(&b, 10)) as usize; b.drain(..at.min(b.len())); }
        b.truncate(4096);
        Ok(b)
    }

    /// Unpacks the image into `out`, which is new. `at` hears how many bytes of `size` are through and can stop it. Returns the
    /// size of the image, and the checksum of what `out` has to hold.
    pub fn unpack(&self, f: &File, out: &File, props: &mut Props, mut at: impl FnMut(u64) -> io::Result<()>) -> io::Result<(u64, u32)> {
        let mut r = self.open(f);
        let (mut b, mut done, mut crc) = (vec![0; 4 << 20], 0, flate2::Crc::new());
        let mut w = Writer { out, at: 0, crc: flate2::Crc::new(), props, sparse: None };
        while done < self.size {
            let mut n = 0;
            while n < b.len() { match r.read(&mut b[n..]).map_err(|e| if self.how == Packed::No { e } else { bad(msg!("The file is damaged. Download it again.")) })? { 0 => break, k => n += k } }
            if n == 0 { return Err(bad(msg!("The file is incomplete. Download it again."))); }
            crc.update(&b[..n]);
            if done == 0 && n > 28 && u32_at(&b, 0) == SPARSE { w.sparse = Some(Sparse::default()); }
            w.take(&b[..n])?;
            done += n as u64;
            at(done)?;
        }
        if self.crc.is_some_and(|c| c != crc.sum()) { return Err(bad(msg!("The file is damaged. Download it again."))); }
        w.end()
    }
}

/// The checksum of what a file holds. `at` hears how far it is and can stop it.
pub fn checksum(f: &File, size: u64, at: &mut dyn FnMut(u64) -> io::Result<()>) -> io::Result<u32> {
    let (mut b, mut done, mut c) = (vec![0u8; 4 << 20], 0, flate2::Crc::new());
    while done < size {
        let n = b.len().min((size - done) as usize);
        f.read_exact_at(&mut b[..n], done)?;
        c.update(&b[..n]);
        done += n as u64;
        at(done)?;
    }
    Ok(c.sum())
}

/// The kind of file system at the start of an image, or why it is none that a system comes in.
pub fn kind(b: &[u8]) -> io::Result<&'static str> {
    match b {
        b if b.len() < 2048 => Err(bad(msg!("This file holds no GSI"))),
        b if b[1080..1082] == [0x53, 0xEF] => Ok("ext4"),
        b if u32_at(b, 1024) == 0xE0F5_E1E2 => Ok("erofs"),
        b if u32_at(b, 1024) == 0xF2F5_2010 => Ok("f2fs"),
        _ => Err(bad(msg!("This file holds no GSI"))),
    }
}

const SPARSE: u64 = 0xED26_FF3A;

/// Where a sparse image's reader is: its headers' sizes, and the chunk that is being laid out.
#[derive(Default)]
struct Sparse { held: Vec<u8>, header: usize, chunk: usize, block: u64, left: u64 }

struct Writer<'a> { out: &'a File, at: u64, crc: flate2::Crc, props: &'a mut Props, sparse: Option<Sparse> }

impl Writer<'_> {
    fn take(&mut self, mut b: &[u8]) -> io::Result<()> {
        let Some(mut s) = self.sparse.take() else { return self.put(b) };
        while !b.is_empty() {
            if s.left > 0 {
                let n = b.len().min(s.left as usize);
                self.put(&b[..n])?;
                s.left -= n as u64;
                b = &b[n..];
                continue;
            }
            // A header, and the value of a chunk that repeats one, can lie across two parts.
            let need = if s.block == 0 { if s.held.len() < 28 { 28 } else { s.header } } else if s.held.len() < 12 { 12 } else { s.chunk + 4 };
            let n = b.len().min(need.saturating_sub(s.held.len()));
            s.held.extend_from_slice(&b[..n]);
            b = &b[n..];
            if s.held.len() < need { break; }
            let h = &s.held;
            if s.block == 0 {
                (s.header, s.chunk) = (u16_at(h, 8) as usize, u16_at(h, 10) as usize);
                let block = u32_at(h, 12);
                if s.header < 28 || s.chunk < 12 || block == 0 || block > 1 << 20 { return Err(bad(msg!("The file is damaged. Download it again."))); }
                if h.len() < s.header { continue; }
                (s.block, s.held) = (block, vec![]);
                continue;
            }
            let (what, size) = (u16_at(h, 0), u32_at(h, 4) * s.block);
            match what {
                0xCAC1 if h.len() < s.chunk => { s.held.resize(s.chunk, 0); b = b.get(s.chunk - 12..).unwrap_or(&[]); s.left = size; s.held.clear(); }
                0xCAC1 => { s.left = size; s.held.clear(); }
                0xCAC3 => { self.at += size; self.zero(size); s.held.clear(); }
                0xCAC2 | 0xCAC4 if h.len() < s.chunk + 4 => continue,
                0xCAC2 => {
                    let v: Vec<u8> = h[s.chunk..s.chunk + 4].iter().copied().cycle().take(1 << 16).collect();
                    s.held.clear();
                    let mut left = size;
                    while left > 0 { let n = left.min(v.len() as u64); self.put(&v[..n as usize])?; left -= n; }
                }
                0xCAC4 => s.held.clear(),
                _ => return Err(bad(msg!("The file is damaged. Download it again."))),
            }
        }
        self.sparse = Some(s);
        Ok(())
    }

    /// Writes, but leaves out blocks of zeros: they take no storage then.
    fn put(&mut self, b: &[u8]) -> io::Result<()> {
        self.crc.update(b);
        self.props.look(b);
        let mut i = 0;
        while i < b.len() {
            let zero = |c: &[u8]| c.iter().all(|x| *x == 0);
            let block = |i: usize| &b[i..b.len().min(i + 4096)];
            let (from, z) = (i, zero(block(i)));
            while i < b.len() && zero(block(i)) == z { i = b.len().min(i + 4096); }
            if !z { self.out.write_all_at(&b[from..i], self.at + from as u64)?; }
        }
        self.at += b.len() as u64;
        Ok(())
    }

    fn zero(&mut self, mut n: u64) { let z = [0; 1 << 16]; while n > 0 { let k = n.min(z.len() as u64); self.crc.update(&z[..k as usize]); n -= k; } }

    fn end(self) -> io::Result<(u64, u32)> { self.out.set_len(self.at)?; Ok((self.at, self.crc.sum())) }
}

/// What a ROM says about itself: the lines of its build.prop files, as they pass by. An image that packs its files hides them.
#[derive(Default)]
pub struct Props { pub all: BTreeMap<String, String>, tail: Vec<u8> }

const WANTED: [&str; 7] = ["ro.build.version.release", "ro.build.version.sdk", "ro.build.display.id", "ro.build.version.security_patch", "ro.product.cpu.abi", "ro.product.product.model", "ro.build.type"];

impl Props {
    pub fn look(&mut self, b: &[u8]) {
        let mut joint = std::mem::take(&mut self.tail);
        joint.extend_from_slice(&b[..b.len().min(256)]);
        self.lines(&joint);
        self.lines(b);
        self.tail = b[b.len().saturating_sub(255)..].to_vec();
    }
    fn lines(&mut self, b: &[u8]) {
        for i in memchr::memmem::find_iter(b, b"\nro.") {
            let l = &b[i + 1..b.len().min(i + 256)];
            let Some(l) = l.iter().position(|c| *c == b'\n').and_then(|e| std::str::from_utf8(&l[..e]).ok()) else { continue };
            if let Some((k, v)) = l.split_once('=').filter(|(k, v)| WANTED.contains(k) && !v.is_empty()) { self.all.entry(k.into()).or_insert_with(|| v.trim().into()); }
        }
    }
    pub fn get(&self, k: &str) -> Option<&str> { self.all.get(k).map(String::as_str) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn image() -> Vec<u8> {
        let mut b = vec![0u8; 9 << 20];
        b[1080..1082].copy_from_slice(&[0x53, 0xEF]);
        let p = b"\nro.build.version.sdk=37\nro.product.cpu.abi=arm64-v8a\nro.build.version.release=17\n";
        let at = (4 << 20) - 30; // across two reads
        b[at..at + p.len()].copy_from_slice(p);
        for (i, x) in b[6 << 20..7 << 20].iter_mut().enumerate() { *x = (i * 7 >> 3) as u8; }
        b
    }
    fn sparse(raw: &[u8]) -> Vec<u8> {
        let mut o = vec![];
        for v in [SPARSE as u32, 1] { o.extend(v.to_le_bytes()); }
        for v in [28u16, 12] { o.extend(v.to_le_bytes()); }
        let blocks: Vec<&[u8]> = raw.chunks(4096).collect();
        for v in [4096, blocks.len() as u32, blocks.len() as u32, 0] { o.extend(v.to_le_bytes()); }
        for (i, b) in blocks.iter().enumerate() {
            let (kind, data): (u16, &[u8]) = if b.iter().any(|x| *x != 0) { (0xCAC1, b) } else if i % 2 == 0 { (0xCAC3, &[]) } else { (0xCAC2, &[0; 4]) };
            o.extend(kind.to_le_bytes()); o.extend([0, 0]); o.extend(1u32.to_le_bytes()); o.extend((12 + data.len() as u32).to_le_bytes()); o.extend(data);
        }
        o
    }
    fn zip(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let (mut o, mut list) = (vec![], vec![]);
        for (name, data, pack) in files {
            let at = o.len() as u32;
            let mut c = flate2::Crc::new();
            c.update(data);
            let body = if *pack { let mut e = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast()); e.write_all(data).unwrap(); e.finish().unwrap() } else { data.to_vec() };
            let mut common = vec![];
            for v in [0u16, if *pack { 8 } else { 0 }, 0, 0] { common.extend(v.to_le_bytes()); }
            for v in [c.sum(), body.len() as u32, data.len() as u32] { common.extend(v.to_le_bytes()); }
            common.extend((name.len() as u16).to_le_bytes()); common.extend([0, 0]);
            o.extend(b"PK\x03\x04\x14\0"); o.extend(&common); o.extend(name.as_bytes()); o.extend(body);
            list.extend(b"PK\x01\x02\x14\0\x14\0"); list.extend(&common); list.extend([0; 10]); list.extend(at.to_le_bytes()); list.extend(name.as_bytes());
        }
        let at = o.len() as u32;
        o.extend(&list);
        o.extend(b"PK\x05\x06\0\0\0\0");
        for _ in 0..2 { o.extend((files.len() as u16).to_le_bytes()); }
        o.extend((list.len() as u32).to_le_bytes()); o.extend(at.to_le_bytes()); o.extend([0, 0]);
        o
    }

    fn xz(b: &[u8]) -> Vec<u8> {
        let mut o = lzma_rust2::XzOptions::with_preset(1);
        o.set_block_size(std::num::NonZeroU64::new(3 << 20)); // several blocks, as from `xz -T0`
        let mut e = lzma_rust2::XzWriter::new(vec![], o).unwrap();
        e.write_all(b).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn every_way_a_gsi_comes() {
        let d = std::env::temp_dir().join(format!("androgsi-rom-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let raw = image();
        let notes = b"read me".as_slice();
        for (i, file) in [raw.clone(), sparse(&raw), zip(&[("readme.txt", notes, false), ("rom/system.img", &raw, true)]), zip(&[("vbmeta.img", notes, false), ("gsi.img", &sparse(&raw), true)]), zip(&[("system.img", &raw, false)]), xz(&raw)].iter().enumerate() {
            let p = d.join(format!("in{i}"));
            std::fs::write(&p, file).unwrap();
            let (f, out) = (File::open(&p).unwrap(), File::options().read(true).write(true).create(true).truncate(true).open(d.join("out")).unwrap());
            let r = read(&f).unwrap();
            let (mut props, mut last) = (Props::default(), 0);
            let (size, _) = r.unpack(&f, &out, &mut props, |n| { last = n; Ok(()) }).unwrap();
            assert_eq!((size, last), (raw.len() as u64, r.size), "{i}");
            assert!(std::fs::read(d.join("out")).unwrap() == raw, "{i}: another image");
            assert_eq!((props.get("ro.build.version.sdk"), props.get("ro.product.cpu.abi")), (Some("37"), Some("arm64-v8a")), "{i}");
        }
        // One bit wrong, a download that broke off, and a zip with something else in it.
        let whole = zip(&[("system.img", &raw, false)]);
        let mut hurt = whole.clone();
        hurt[5 << 20] ^= 1;
        std::fs::write(d.join("hurt"), &hurt).unwrap();
        let f = File::open(d.join("hurt")).unwrap();
        assert!(read(&f).unwrap().unpack(&f, &File::create(d.join("out")).unwrap(), &mut Props::default(), |_| Ok(())).is_err());
        for bytes in [&whole[..whole.len() / 2], &xz(&raw)[..1500], &zip(&[("a.img", notes, true)])[..], b"PK", b""] {
            std::fs::write(d.join("no"), bytes).unwrap();
            assert!(read(&File::open(d.join("no")).unwrap()).is_err());
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}
