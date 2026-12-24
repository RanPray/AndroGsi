//! What an ISO holds, read in place: its name, the kind of computer it is for, and how its system starts.
use crate::msg;
use std::fs::File;
use std::io::{self, Error};
use std::os::unix::fs::FileExt;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The entries of its boot menu.
    Linux(Vec<Start>),
    Windows,
    Unknown,
}

/// One line of the ISO's own boot menu: the first files its system needs, and what its kernel is told.
#[derive(Clone, Debug, PartialEq)]
pub struct Start { pub title: String, pub initrd: Vec<String>, pub args: String }

#[derive(Clone, Debug)]
pub struct Iso {
    pub name: String,
    /// The name of the volume, as the disc has it.
    pub label: String,
    pub kind: Kind,
    /// "aarch64", "x86_64" (as `std::env::consts::ARCH` says it), or "" when nothing in the ISO tells.
    pub arch: &'static str,
    /// By where they lie.
    pub files: Vec<Entry>,
}

impl Iso {
    /// The file that byte `at` of the ISO belongs to.
    pub fn file_at(&self, at: u64) -> &str {
        let i = self.files.partition_point(|e| e.start <= at);
        self.files[..i].iter().rev().find(|e| at < e.start + e.size).map_or("", |e| &e.path)
    }
}

#[derive(Clone, Debug)]
pub struct Entry { pub path: String, pub start: u64, pub size: u64 }

const SECTOR: u64 = 2048;
/// More entries than any real ISO has: a damaged one must not fill the memory.
const MAX_ENTRIES: usize = 300_000;

fn le32(b: &[u8], at: usize) -> u32 { u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) }

fn text(b: &[u8]) -> String { String::from_utf8_lossy(b).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string() }

pub fn read(f: &File) -> io::Result<Iso> {
    let bad = |m: &str| Error::new(io::ErrorKind::InvalidData, m.to_string());
    let (mut root, mut udf) = (None, false);
    for i in 16..64 {
        let mut s = [0u8; SECTOR as usize];
        if f.read_exact_at(&mut s, i * SECTOR).is_err() { break; }
        match &s[1..6] {
            b"CD001" if s[0] == 1 && root.is_none() => root = Some((text(&s[40..72]), le32(&s, 158) as u64 * SECTOR, le32(&s, 166) as u64)),
            b"NSR02" | b"NSR03" => udf = true,
            b"CD001" | b"BEA01" | b"BOOT2" | b"TEA01" => {}
            _ => break,
        }
    }
    let (label, at, len) = root.ok_or_else(|| bad(msg!("This file is not an ISO")))?;
    let mut files = walk(f, at, len)?;
    files.sort_by_key(|e| e.start);
    let has = |p: &str| files.iter().any(|e| e.path.eq_ignore_ascii_case(p));
    let arch = if has("efi/boot/bootaa64.efi") { "aarch64" } else if has("efi/boot/bootx64.efi") || has("i386") || has("isolinux/isolinux.bin") { "x86_64" } else { by_name(&label) };

    // A Windows ISO keeps its files in UDF, which older readers cannot see, so all they get is this one note.
    let windows = udf && files.iter().filter(|e| e.size > 0).all(|e| e.path.eq_ignore_ascii_case("readme.txt"))
        || has("sources/install.wim") || has("sources/install.esd") || has("i386/ntldr");
    let starts = starts(f, &files);
    let kind = if windows { Kind::Windows } else if starts.is_empty() { Kind::Unknown } else { Kind::Linux(starts) };
    // Ubuntu and Debian say who they are in full: `Ubuntu 26.04 LTS "Resolute Raccoon" - Release arm64 (20260421)`.
    let info = files.iter().find(|e| e.path == ".disk/info").and_then(|e| {
        let mut b = vec![0; e.size.min(200) as usize];
        f.read_exact_at(&mut b, e.start).ok()?;
        Some(text(text(&b).split(['"', '(']).next()?.split(" - ").next()?.as_bytes()))
    });
    let name = info.filter(|n| !n.is_empty()).unwrap_or_else(|| if windows { "Windows".into() } else { label.replace('_', " ") });
    // Windows does not say its CPU outside UDF; its label does: CCCOMA_A64FRE_EN-US_DV9.
    let arch = if windows { by_name(&label) } else { arch };
    Ok(Iso { name, label, kind, arch, files })
}

fn by_name(label: &str) -> &'static str {
    let l = label.to_lowercase();
    if ["arm64", "aarch64", "a64"].iter().any(|k| l.contains(k)) { "aarch64" } else if ["x86", "x64", "amd64", "i386"].iter().any(|k| l.contains(k)) { "x86_64" } else { "" }
}

/// The boot menus in the ISO: GRUB's, which every ARM64 one has.
fn starts(f: &File, files: &[Entry]) -> Vec<Start> {
    let mut out: Vec<Start> = vec![];
    for e in files.iter().filter(|e| { let p = e.path.to_lowercase(); p.contains("grub") && p.ends_with(".cfg") }) {
        let mut b = vec![0; e.size.min(1 << 20) as usize];
        if f.read_exact_at(&mut b, e.start).is_err() { continue; }
        for s in menu(&String::from_utf8_lossy(&b)) {
            if s.initrd.iter().all(|i| files.iter().any(|e| e.path == *i && e.size > 0)) && !out.contains(&s) { out.push(s); }
        }
    }
    out
}

/// The Linux entries of a grub.cfg. Its variables hold fixes for certain computers, not for this one, so they are left out.
fn menu(t: &str) -> Vec<Start> {
    let (mut title, mut args, mut out) = (String::new(), None, vec![]);
    for l in t.lines().map(str::trim) {
        let mut w = l.split_whitespace();
        match w.next() {
            Some("menuentry") => {
                let q = l[9..].trim_start();
                title = match q.chars().next() { Some(c @ ('"' | '\'')) => q[1..].split(c).next().unwrap_or("").into(), _ => q.split_whitespace().next().unwrap_or("").into() };
                args = None;
            }
            Some("linux" | "linuxefi") => args = Some(w.skip(1).filter(|a| !a.contains('$')).collect::<Vec<_>>().join(" ")),
            Some("initrd" | "initrdefi") => {
                let initrd: Vec<String> = w.map(|p| p.trim_start_matches('/').to_string()).collect();
                if let (Some(args), false) = (args.take(), initrd.is_empty()) { out.push(Start { title: title.clone(), initrd, args }); }
            }
            _ => {}
        }
    }
    out
}

/// Every file of the ISO 9660 tree, with the long names Rock Ridge adds.
fn walk(f: &File, at: u64, len: u64) -> io::Result<Vec<Entry>> {
    let mut out: Vec<Entry> = vec![];
    let mut dirs = vec![(String::new(), at, len)];
    let mut seen = std::collections::HashSet::from([at]);
    while let Some((prefix, at, len)) = dirs.pop() {
        let mut b = vec![0; len.min(16 << 20) as usize];
        f.read_exact_at(&mut b, at)?;
        let (mut i, mut more) = (0, false);
        while i < b.len() {
            let n = b[i] as usize;
            // Records do not cross sectors: a zero length means the next one starts in the next sector.
            if n == 0 { i = (i / SECTOR as usize + 1) * SECTOR as usize; continue; }
            if n < 34 || i + n > b.len() { break; }
            let r = &b[i..i + n];
            i += n;
            let id = r[32] as usize;
            if 33 + id > n || id == 1 && r[33] < 2 { continue; } // damaged, or "." and ".."
            let name = rock_ridge(&r[(33 + id + (id + 1) % 2).min(n)..]).unwrap_or_else(|| text(&r[33..33 + id]).split(';').next().unwrap_or("").trim_end_matches('.').to_string());
            let (start, size, flags) = (le32(r, 2) as u64 * SECTOR, le32(r, 10) as u64, r[25]);
            let path = format!("{prefix}{name}");
            if flags & 2 != 0 {
                if seen.insert(start) { dirs.push((format!("{path}/"), start, size)); }
                out.push(Entry { path, start, size: 0 });
            } else if std::mem::replace(&mut more, flags & 0x80 != 0) && out.last().is_some_and(|e| e.path == path) {
                out.last_mut().unwrap().size += size; // a file over 4 GB comes in several pieces, one after the other
            } else { out.push(Entry { path, start, size }); }
            if out.len() > MAX_ENTRIES { return Ok(out); }
        }
    }
    Ok(out)
}

fn rock_ridge(mut b: &[u8]) -> Option<String> {
    let mut name = vec![];
    while b.len() > 4 && b[2] >= 4 && b[2] as usize <= b.len() {
        let n = b[2] as usize;
        if &b[..2] == b"NM" && n > 5 { name.extend_from_slice(&b[5..n]); }
        b = &b[n..];
    }
    (!name.is_empty()).then(|| String::from_utf8_lossy(&name).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(dir: &std::path::Path, label: &str, udf: bool) -> Iso {
        let iso = dir.with_extension("iso");
        let mut c = std::process::Command::new("genisoimage");
        c.args(["-quiet", "-R", "-V", label, "-o"]).arg(&iso);
        if udf { c.arg("-udf"); }
        assert!(c.arg(dir).status().expect("genisoimage").success());
        read(&File::open(&iso).unwrap()).unwrap()
    }
    fn tree(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("androgsi-iso-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (p, t) in files {
            let p = d.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        }
        d
    }

    #[test]
    fn ubuntu() {
        let i = make(&tree("ubuntu", &[(".disk/info", "Ubuntu 26.04 LTS \"Resolute Raccoon\" - Release arm64 (20260421)"), ("casper/initrd", "x"), ("EFI/boot/bootaa64.efi", "x"),
            ("boot/grub/grub.cfg", "set cmdline=\nmenuentry \"Try or Install Ubuntu\" {\n\tlinux  /casper/vmlinuz $cmdline  --- quiet splash\n\tinitrd /casper/initrd\n}\nmenuentry 'Boot from next volume' {\n\texit 1\n}\n")]), "Ubuntu 26.04 LTS arm64", false);
        assert_eq!((&*i.name, i.arch), ("Ubuntu 26.04 LTS", "aarch64"));
        assert_eq!(i.kind, Kind::Linux(vec![Start { title: "Try or Install Ubuntu".into(), initrd: vec!["casper/initrd".into()], args: "--- quiet splash".into() }]));
    }
    #[test]
    fn alpine() {
        let i = make(&tree("alpine", &[("boot/initramfs-virt", "x"), ("efi/boot/bootaa64.efi", "x"),
            ("boot/grub/grub.cfg", "menuentry \"Linux virt\" {\nlinux\t/boot/vmlinuz-virt modules=loop,squashfs quiet \ninitrd\t/boot/initramfs-virt\n}\nmenuentry \"Gone\" {\nlinux /a b\ninitrd /missing\n}")]), "alpine-virt 3.25.1 aarch64", false);
        assert_eq!((&*i.name, i.arch), ("alpine-virt 3.25.1 aarch64", "aarch64"));
        assert_eq!(i.kind, Kind::Linux(vec![Start { title: "Linux virt".into(), initrd: vec!["boot/initramfs-virt".into()], args: "modules=loop,squashfs quiet".into() }]));
    }
    #[test]
    fn windows() {
        let i = make(&tree("win", &[("README.TXT", "This disc contains a \"UDF\" file system")]), "CCCOMA_A64FRE_EN-US_DV9", true);
        assert_eq!((i.kind, i.arch), (Kind::Windows, "aarch64"));
    }
    #[test]
    fn not_an_iso() {
        let p = std::env::temp_dir().join("androgsi-not.iso");
        std::fs::write(&p, vec![0u8; 100_000]).unwrap();
        assert!(read(&File::open(p).unwrap()).is_err());
    }
}
