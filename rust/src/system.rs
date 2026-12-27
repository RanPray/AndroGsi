//! The ROMs on the phone, and the import of one. Every number the import shows is a count of bytes that were read and written.
use crate::{msg, rom};
use std::fs::File;
use std::io::{self, Error};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;

#[derive(Clone, PartialEq, Debug)]
pub enum Phase {
    Idle,
    Unpacking { done: u64, total: u64 },
    /// Read back from the storage and compared with what was written.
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
    if !matches!((&p, phase()), (Phase::Unpacking { .. }, Phase::Unpacking { .. }) | (Phase::Verifying { .. }, _)) { crate::android::keep(if matches!(p, Phase::Unpacking { .. }) { crate::tr!("Importing the ROM") } else { "" }); }
    STATE.lock().unwrap().0 = p;
    crate::wake();
}
pub fn busy() -> bool { matches!(phase(), Phase::Unpacking { .. } | Phase::Verifying { .. }) }
pub fn cancel() { CANCEL.store(true, SeqCst); }

/// `about`: what the ROM says of itself, as `rom::Props` has it. `size`: what the ROM and its data take of the storage.
pub struct Os { pub dir: String, pub name: String, pub size: u64, about: Vec<(String, String)> }
impl Os {
    pub fn about(&self, k: &str) -> Option<&str> { self.about.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str()) }
    pub fn path(&self) -> PathBuf { oses().join(&self.dir) }
    /// The Android it is, "17"; "" where the image hides it.
    pub fn version(&self) -> &str { self.about("ro.build.version.release").unwrap_or("") }
}

/// Gives a ROM the name that its owner wants. `about` is replaced as a whole, or a full storage would leave the ROM without it.
pub fn rename(dir: &str, name: &str) -> io::Result<()> {
    let p = oses().join(dir);
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() { return Ok(()); }
    let about = std::fs::read_to_string(p.join("about"))?;
    let about: String = about.lines().map(|l| if l.starts_with("name=") { format!("name={name}\n") } else { format!("{l}\n") }).collect();
    std::fs::write(p.join("about.new"), about)?;
    std::fs::rename(p.join("about.new"), p.join("about"))
}

fn oses() -> PathBuf { crate::data_dir().join("os") }

/// The ROMs that are imported, the oldest first. `about` is written last, so a folder without it is unfinished.
pub fn installed() -> Vec<Os> {
    let mut v: Vec<Os> = std::fs::read_dir(oses()).into_iter().flatten().flatten().filter_map(|e| {
        let p = e.path();
        let about: Vec<(String, String)> = std::fs::read_to_string(p.join("about")).ok()?.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect();
        let size = std::fs::read_dir(&p).ok()?.flatten().filter_map(|f| Some(f.metadata().ok()?.blocks() * 512)).sum();
        Some(Os { name: about.iter().find(|(k, _)| k == "name")?.1.clone(), size, about, dir: e.file_name().into_string().ok()? })
    }).collect();
    v.sort_by_key(|o| o.dir.parse::<u32>().unwrap_or(u32::MAX));
    v
}

pub fn remove(dir: &str) { if let Err(e) = std::fs::remove_dir_all(oses().join(dir)) { log::error!("{dir}: {e}"); } }

/// Deletes what an import left behind that the app did not live to finish.
pub fn clean() {
    for e in std::fs::read_dir(oses()).into_iter().flatten().flatten() {
        if !e.path().join("about").exists() { if let Some(d) = e.file_name().to_str() { remove(d); } }
    }
}

pub fn free_space() -> u64 {
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    let p = std::ffi::CString::new(crate::data_dir().to_string_lossy().as_bytes()).unwrap();
    if unsafe { libc::statvfs(p.as_ptr(), &mut s) } == 0 { s.f_bavail as u64 * s.f_frsize as u64 } else { 0 }
}

/// The image in `f`, or why there is none. The log of the import begins here.
pub fn check(f: &File) -> Result<rom::Rom, String> {
    LINES.lock().unwrap().clear();
    *BEGAN.lock().unwrap() = Some(std::time::Instant::now());
    let r = rom::read(f).map_err(|e| e.to_string());
    match &r {
        Ok(r) if r.name.is_empty() => say(format!("image: {} bytes", r.size)),
        Ok(r) => say(format!("zip: {}  {} bytes", r.name, r.size)),
        Err(e) => say(format!("stopped: {e}")),
    }
    r
}

/// Unpacks the image into the app in the background; `phase()` tells how it goes. `file`: the name of the picked file.
pub fn import(f: File, r: rom::Rom, file: &str) {
    CANCEL.store(false, SeqCst);
    let file = file.trim_end_matches(".zip").trim_end_matches(".xz").trim_end_matches(".img").to_string();
    STATE.lock().unwrap().1 = file.clone();
    set(Phase::Unpacking { done: 0, total: r.size });
    std::thread::spawn(move || {
        let id = (1..).map(|n: u32| n.to_string()).find(|n| !oses().join(n).exists()).unwrap();
        set(match copy(&f, &r, &file, &oses().join(&id)) {
            Ok(()) => Phase::Imported(id),
            Err(e) => {
                remove(&id);
                if CANCEL.load(SeqCst) { Phase::Idle } else { say(format!("stopped: {e}")); Phase::Failed(e.to_string()) }
            }
        });
    });
}

fn copy(f: &File, r: &rom::Rom, file: &str, dir: &std::path::Path) -> io::Result<()> {
    let free = free_space();
    say(format!("storage: {free} bytes free"));
    if free < r.size { return Err(Error::other(msg!("Not enough free storage"))); }
    std::fs::create_dir_all(dir)?;
    let new = |name: &str| File::options().read(true).write(true).create(true).truncate(true).open(dir.join(format!("{name}.img")));
    let stop = || if CANCEL.load(SeqCst) { Err(Error::other("cancelled")) } else { Ok(()) };
    let mut props = rom::Props::default();
    let mut told = 0;
    let mut at = |done: u64| {
        stop()?;
        if done >> 28 != told || done == r.size { told = done >> 28; say(format!("unpack: {done} of {} bytes", r.size)); }
        set(Phase::Unpacking { done, total: r.size });
        Ok(())
    };
    // Each image with its size and the checksum of what the storage has to hold.
    let mut images = vec![];
    if r.parts.is_empty() {
        let out = new("system")?;
        let (size, sum) = r.unpack(f, &out, &mut props, &mut at)?;
        if !r.name.is_empty() { say("unpack: the zip's checksum is right".into()); }
        images.push((out, size, sum));
    }
    let mut before = 0;
    for p in &r.parts {
        say(format!("firmware: {} {} bytes", p.name, p.size));
        let out = new(&p.name)?;
        let sum = p.unpack(f, &out, &mut props, |done| at(before + done))?;
        before += p.size;
        images.push((out, p.size, sum));
    }
    for (out, size, _) in &images {
        let mut head = [0; 4096];
        out.read_exact_at(&mut head, 0)?;
        say(format!("image: {size} bytes, {}", rom::kind(&head)?));
    }
    for (k, v) in &props.all { say(format!("rom: {k}={v}")); }
    if props.get("ro.product.cpu.abi").is_some_and(|a| a != "arm64-v8a") { return Err(Error::other(msg!("This GSI is not for ARM64 phones. Pick the arm64 one."))); }
    // The vendor side is Android 14's, and a system knows the vendor sides of its own time and before.
    if props.get("ro.build.version.sdk").and_then(|v| v.parse::<u32>().ok()).is_some_and(|v| v < 34) { return Err(Error::other(msg!("This GSI is older than Android 14. AndroGsi starts Android 14 and newer."))); }
    let size: u64 = images.iter().map(|i| i.1).sum();
    let mut before = 0;
    for (out, n, sum) in &images {
        out.sync_all()?;
        // Out of the memory cache, or the comparison would not see what the storage holds.
        #[cfg(any(target_os = "linux", target_os = "android"))]
        unsafe { libc::posix_fadvise(std::os::fd::AsRawFd::as_raw_fd(out), 0, 0, libc::POSIX_FADV_DONTNEED); }
        let now = rom::checksum(out, *n, &mut |done| { stop()?; set(Phase::Verifying { done: before + done, total: size }); Ok(()) })?;
        if now != *sum { return Err(Error::other(msg!("The storage gave back something else than was written. Try again."))); }
        before += n;
    }
    say(format!("compare: {size} bytes on the storage are right"));
    let name = match props.get("ro.build.version.release") { Some(v) => format!("Android {v}"), None => file.to_string() };
    let mut about = format!("name={name}\nfile={file}\nsize={size}\n");
    for (k, v) in &props.all { about.push_str(&format!("{k}={v}\n")); }
    std::fs::write(dir.join("about"), about)?;
    say("ready to start".into());
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_rom_gets_a_name() {
        let d = std::env::temp_dir().join(format!("androgsi-name-{}", std::process::id()));
        let _ = crate::DATA_DIR.set(d.clone());
        let rom = crate::data_dir().join("os/7");
        std::fs::create_dir_all(&rom).unwrap();
        std::fs::write(rom.join("about"), "name=Android 17\nfile=x\nro.build.version.release=17\n").unwrap();
        super::rename("7", "  My\nROM = 1 ").unwrap();
        super::rename("7", " \n ").unwrap();
        let all = super::installed();
        assert_eq!((all[0].name.as_str(), all[0].version()), ("My ROM = 1", "17"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
