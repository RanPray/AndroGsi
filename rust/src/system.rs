//! The systems on the phone, and the import of an ISO. Every number the import shows is a count of bytes that were read and written.
use crate::{iso, msg};
use std::fs::File;
use std::io::{self, Error, Write};
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;

#[derive(Clone, PartialEq, Debug)]
pub enum Phase {
    Idle,
    /// `file`: the one inside the ISO that is being copied now.
    Copying { done: u64, total: u64, file: String },
    /// Read back from the storage and compared with the ISO.
    Verifying { done: u64, total: u64 },
    /// The folder's name under `os/`.
    Imported(String),
    Failed(String),
}

/// What the import did, line by line, with the seconds since it began.
pub static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static BEGAN: Mutex<Option<std::time::Instant>> = Mutex::new(None);
pub fn say(line: String) {
    log::info!("{line}");
    let t = BEGAN.lock().unwrap().map_or(0.0, |b| b.elapsed().as_secs_f32());
    LINES.lock().unwrap().push(format!("[{t:9.3}] {line}"));
}

pub static STATE: Mutex<(Phase, String)> = Mutex::new((Phase::Idle, String::new()));
static CANCEL: AtomicBool = AtomicBool::new(false);

pub fn phase() -> Phase { STATE.lock().unwrap().0.clone() }
pub fn name() -> String { STATE.lock().unwrap().1.clone() }
pub fn set(p: Phase) {
    #[cfg(target_os = "android")]
    if !matches!((&p, phase()), (Phase::Copying { .. }, Phase::Copying { .. }) | (Phase::Verifying { .. }, _)) { crate::android::keep(if matches!(p, Phase::Copying { .. }) { crate::tr!("Importing the ISO") } else { "" }); }
    STATE.lock().unwrap().0 = p;
    crate::wake();
}
pub fn busy() -> bool { matches!(phase(), Phase::Copying { .. } | Phase::Verifying { .. }) }
pub fn cancel() { CANCEL.store(true, SeqCst); }

/// `size`: what it takes of the storage.
pub struct Os { pub dir: String, pub name: String, pub size: u64 }

fn oses() -> PathBuf { crate::data_dir().join("os") }

/// The systems that are imported, the oldest first. The name is written last, so a folder without one is unfinished.
pub fn installed() -> Vec<Os> {
    let mut v: Vec<Os> = std::fs::read_dir(oses()).into_iter().flatten().flatten().filter_map(|e| {
        let p = e.path();
        Some(Os { name: std::fs::read_to_string(p.join("name")).ok()?, size: { use std::os::unix::fs::MetadataExt; p.join("system.iso").metadata().ok()?.blocks() * 512 }, dir: e.file_name().into_string().ok()? })
    }).collect();
    v.sort_by_key(|o| o.dir.parse::<u32>().unwrap_or(u32::MAX));
    v
}

pub fn remove(dir: &str) { if let Err(e) = std::fs::remove_dir_all(oses().join(dir)) { log::error!("{dir}: {e}"); } }

/// Deletes what an import left behind that the app did not live to finish.
pub fn clean() {
    for e in std::fs::read_dir(oses()).into_iter().flatten().flatten() {
        if !e.path().join("name").exists() { if let Some(d) = e.file_name().to_str() { remove(d); } }
    }
}

pub fn free_space() -> u64 {
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    let p = std::ffi::CString::new(crate::data_dir().to_string_lossy().as_bytes()).unwrap();
    if unsafe { libc::statvfs(p.as_ptr(), &mut s) } == 0 { s.f_bavail as u64 * s.f_frsize as u64 } else { 0 }
}

/// The ISO of `f`, or why it cannot run on this phone. The log of the import begins here.
pub fn check(f: &File, arch: &str) -> Result<iso::Iso, String> {
    LINES.lock().unwrap().clear();
    *BEGAN.lock().unwrap() = Some(std::time::Instant::now());
    let r = judge(f, arch);
    if let Err(e) = &r { say(format!("stopped: {e}")); }
    r
}

fn judge(f: &File, arch: &str) -> Result<iso::Iso, String> {
    let i = iso::read(f).map_err(|e| e.to_string())?;
    let (iso, total) = (&i, f.metadata().map_or(0, |m| m.len()));
    say(format!("iso9660: volume \"{}\"", iso.label));
    say(format!("iso9660: {} files and folders, {total} bytes", iso.files.len()));
    say(format!("boot: EFI for {}", iso.arch));
    if let iso::Kind::Linux(starts) = &iso.kind {
        for s in starts {
            say(format!("grub.cfg: menuentry \"{}\"", s.title));
            say(format!("grub.cfg:   initrd /{}", s.initrd.join(" /")));
        }
    }
    match i.kind {
        iso::Kind::Windows => Err(msg!("This is Windows. AndroGsi cannot start Windows yet, only Linux.").into()),
        _ if !i.arch.is_empty() && i.arch != arch => Err(msg!("This ISO is for Intel and AMD PCs (x86). Pick the ARM64 one: its name says arm64 or aarch64.").into()),
        iso::Kind::Linux(_) => Ok(i),
        iso::Kind::Unknown => Err(msg!("This ISO holds no system that AndroGsi knows").into()),
    }
}

/// Copies the ISO into the app in the background; `phase()` tells how it goes.
pub fn import(f: File, iso: iso::Iso) {
    CANCEL.store(false, SeqCst);
    STATE.lock().unwrap().1 = iso.name.clone();
    set(Phase::Copying { done: 0, total: 1, file: String::new() });
    std::thread::spawn(move || {
        let id = (1..).map(|n: u32| n.to_string()).find(|n| !oses().join(n).exists()).unwrap();
        let r = copy(&f, &iso, &oses().join(&id));
        set(match r {
            Ok(()) => { Phase::Imported(id) }
            Err(e) => {
                remove(&id);
                if CANCEL.load(SeqCst) { Phase::Idle } else { say(format!("stopped: {e}")); Phase::Failed(e.to_string()) }
            }
        });
    });
}

fn copy(f: &File, iso: &iso::Iso, dir: &std::path::Path) -> io::Result<()> {
    let total = f.metadata()?.len();
    // A download that broke off still opens: its last files are missing.
    if iso.files.iter().any(|e| e.start + e.size > total) { return Err(Error::other(msg!("The ISO is incomplete. Download it again."))); }
    if free_space() < total { return Err(Error::other(msg!("Not enough free storage"))); }
    say(format!("storage: {} bytes free", free_space()));
    std::fs::create_dir_all(dir)?;
    let out = File::options().read(true).write(true).create(true).truncate(true).open(dir.join("system.iso"))?;
    let (mut a, mut b) = (vec![0u8; 4 << 20], vec![0u8; 4 << 20]);
    let stop = || if CANCEL.load(SeqCst) { Err(Error::other("cancelled")) } else { Ok(()) };
    let (mut done, mut files) = (0, iso.files.iter().filter(|e| e.size > 0).peekable());
    while done < total {
        stop()?;
        let n = a.len().min((total - done) as usize);
        f.read_exact_at(&mut a[..n], done)?;
        (&out).write_all(&a[..n])?;
        done += n as u64;
        while let Some(e) = files.next_if(|e| e.start + e.size <= done) { say(format!("copy: /{}  {} bytes", e.path, e.size)); }
        set(Phase::Copying { done, total, file: iso.file_at(done - 1).to_string() });
    }
    out.sync_all()?;
    say(format!("copy: {done} bytes written and flushed to the storage"));
    // Out of the memory cache, or the comparison would not see what the storage holds.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    unsafe { libc::posix_fadvise(std::os::fd::AsRawFd::as_raw_fd(&out), 0, 0, libc::POSIX_FADV_DONTNEED); }
    done = 0;
    while done < total {
        stop()?;
        let n = a.len().min((total - done) as usize);
        f.read_exact_at(&mut a[..n], done)?;
        out.read_exact_at(&mut b[..n], done)?;
        if a[..n] != b[..n] { return Err(Error::other(msg!("The copy differs from the ISO. Try again."))); }
        done += n as u64;
        if done / (256 << 20) != (done - n as u64) / (256 << 20) || done == total { say(format!("compare: bytes 0 to {done} are the same")); }
        set(Phase::Verifying { done, total });
    }
    say("ready for androbios".into());
    std::fs::write(dir.join("name"), &iso.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A whole import: what arrives is the ISO, byte for byte, and one that broke off is refused.
    #[test]
    fn import_and_broken() {
        let d = std::env::temp_dir().join(format!("androgsi-import-{}", std::process::id()));
        std::fs::create_dir_all(crate::data_dir()).unwrap();
        std::fs::create_dir_all(d.join("t/casper")).unwrap();
        std::fs::create_dir_all(d.join("t/boot/grub")).unwrap();
        std::fs::write(d.join("t/casper/minimal.squashfs"), vec![7u8; 9 << 20]).unwrap();
        std::fs::write(d.join("t/casper/initrd"), "x").unwrap();
        std::fs::write(d.join("t/boot/grub/grub.cfg"), "menuentry \"Test\" {\nlinux /vmlinuz\ninitrd /casper/initrd\n}").unwrap();
        assert!(std::process::Command::new("genisoimage").args(["-quiet", "-R", "-V", "Test arm64", "-o"]).arg(d.join("x.iso")).arg(d.join("t")).status().unwrap().success());
        let f = File::open(d.join("x.iso")).unwrap();
        let i = check(&f, "aarch64").unwrap();
        copy(&f, &i, &d.join("os")).unwrap();
        assert_eq!(std::fs::read(d.join("x.iso")).unwrap(), std::fs::read(d.join("os/system.iso")).unwrap());
        assert!(matches!(phase(), Phase::Verifying { done, total } if done == total && total > 9 << 20));
        assert_eq!(i.file_at(4 << 20), "casper/minimal.squashfs");
        assert!(LINES.lock().unwrap().iter().any(|l| l.ends_with("copy: /casper/minimal.squashfs  9437184 bytes")));
        let cut = File::options().write(true).read(true).open(d.join("x.iso")).unwrap();
        cut.set_len(5 << 20).unwrap();
        assert!(copy(&cut, &i, &d.join("os2")).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }
}
