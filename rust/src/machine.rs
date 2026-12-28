//! The running system: its kernel as a program beside the app, with the screen, keyboard and mouse the app gives it.
use crate::{androgpu, andronet, input, msg, vhost};
use std::fs::File;
use std::io::{self, Error, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;

#[derive(Clone, PartialEq, Debug)]
pub enum State { Off, On, Ended(String) }

pub static STATE: Mutex<State> = Mutex::new(State::Off);
/// What the kernel and the system wrote on the serial line, without colours. Also in `console.log` of the data folder.
pub static CONSOLE: Mutex<Vec<String>> = Mutex::new(Vec::new());
static GROUP: Mutex<Option<i32>> = Mutex::new(None);
static STAGE: AtomicU8 = AtomicU8::new(0);
/// For the test, which prints each line at once: `CONSOLE` keeps only the last few thousand.
pub static ECHO: AtomicBool = AtomicBool::new(false);
static BEGAN: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// How long the ROM took to its home screen, or ran until it ended.
static TOOK: Mutex<Option<u64>> = Mutex::new(None);
static RENDERER: Mutex<Option<String>> = Mutex::new(None);
/// The user or the test ended it, so nothing starts it again.
static STOPPED: AtomicBool = AtomicBool::new(false);
/// How often the ROM may still start again by itself, before it reaches its home screen.
static RETRIES: AtomicU8 = AtomicU8::new(0);

/// The marks of a start, in the ROM's log: the kernel's first line, our first program's last, then what init.androgsi.rc writes.
const MARKS: [&str; 6] = ["Linux version ", "the GSI's own init takes over", "androgsi: stage data", "androgsi: stage zygote", "androgsi: stage animation", "androgsi: stage home"];
/// The stage in which the ROM shows its home screen.
pub const HOME: u8 = MARKS.len() as u8;
/// How many of the marks were seen.
pub fn stage() -> u8 { STAGE.load(Relaxed) }
/// Seconds of the start, or of the last one.
pub fn seconds() -> Option<u64> { TOOK.lock().unwrap().or_else(|| BEGAN.lock().unwrap().map(|b| b.elapsed().as_secs())) }
/// Why this version of the app does not use the fast engine (inplace=on) on this phone, once it failed there. A new version tries again.
pub fn engine_failed() -> Option<String> { crate::settings::get("engine").and_then(|v| Some(v.strip_prefix(crate::build())?.trim().to_string())) }
/// Whether the kernel answers the ROM's programs in their own processes.
fn fast() -> bool { std::env::var_os("ANDROGSI_ENGINE").is_none_or(|e| e == "fast") && engine_failed().is_none() }
/// The kernel's word that one of its CPUs does not come back.
const STUCK: &str = "detected stalls on CPUs";
/// What the ROM's SurfaceFlinger says it draws with.
pub fn renderer() -> Option<String> {
    // Without the ROM's own word, which a quiet log leaves out: with this card its OpenGL has nowhere else to go.
    RENDERER.lock().unwrap().clone().or_else(|| androgpu::ACCELERATED.load(std::sync::atomic::Ordering::SeqCst).then(|| format!("virgl ({})", crate::virgl::NAME.lock().unwrap())))
}

/// The ROM shows its home screen, whoever says so.
pub fn home() { look(MARKS[HOME as usize - 1]); }
fn look(l: &str) {
    if let Some(i) = MARKS.iter().rposition(|m| l.contains(m)).filter(|i| *i as u8 >= stage()) {
        STAGE.store(i as u8 + 1, Relaxed);
        if i as u8 + 1 == HOME { *TOOK.lock().unwrap() = seconds(); }
    }
    // The kernel's own way to start again ends in a crash of its devices, and ours need a new start anyway.
    if l.contains("reboot: Restarting system") { signal(); }
    // Later it may only have been the phone, which paused us.
    if l.contains(STUCK) && stage() != HOME && fast() { signal(); }
    if l.contains("RenderEngine") { if let Some((_, r)) = l.split_once("renderer").and_then(|(_, r)| r.split_once(": ")) { *RENDERER.lock().unwrap() = Some(r.trim().into()); } }
}

pub fn state() -> State { STATE.lock().unwrap().clone() }

/// The folder of the kernel (libkernel.so, libstub.so), the first program (libinitrd.so) and the vendor side (libvendor.so,
/// libmetadata.so). Android unpacks and starts programs only there, and only by such names.
fn programs() -> PathBuf {
    #[cfg(target_os = "android")]
    return crate::android::native_dir().into();
    #[cfg(not(target_os = "android"))]
    std::env::var_os("ANDROGSI_KERNEL").map_or_else(|| "kernel/out".into(), Into::into)
}

/// The phone's, like Asia/Jakarta.
fn timezone() -> String {
    #[cfg(target_os = "android")]
    return crate::android::timezone();
    #[cfg(not(target_os = "android"))]
    std::env::var("TZ").unwrap_or_default()
}

/// Starts the ROM in the folder `os`. `size` is the screen's in pixels, `density` how many of them Android takes for an inch.
pub fn start(os: &Path, name: &str, size: (u32, u32), density: u32) -> Result<(), String> {
    if state() == State::On { return Err(msg!("A ROM is running already").into()); }
    STOPPED.store(false, Relaxed);
    RETRIES.store(3, Relaxed);
    CONSOLE.lock().unwrap().clear();
    begin(os, name, size, density)
}

fn begin(os: &Path, name: &str, size: (u32, u32), density: u32) -> Result<(), String> {
    STAGE.store(0, Relaxed);
    *BEGAN.lock().unwrap() = Some(std::time::Instant::now());
    (*TOOK.lock().unwrap(), *RENDERER.lock().unwrap()) = (None, None);
    run(os, name, size, density).map_err(|e| { say(format!("androgsi: {e}")); e.to_string() })
}

fn say(l: String) { log::info!("{l}"); echo(&l); CONSOLE.lock().unwrap().push(l); }
fn echo(l: &str) { if ECHO.load(Relaxed) { println!("{l}"); } }

/// The disks that keep what the system writes, made at its first start: /metadata comes with the app, /data is formatted by the
/// system itself.
fn disks(os: &Path, programs: &Path) -> io::Result<()> {
    let m = os.join("metadata.img");
    if !m.exists() {
        let new = os.join("metadata.new");
        io::copy(&mut flate2::read::GzDecoder::new(File::open(programs.join("libmetadata.so"))?), &mut File::create(&new)?)?;
        std::fs::rename(new, m)?;
    }
    let d = os.join("data.img");
    if !d.exists() {
        // It takes storage only as it fills.
        let size = (crate::system::free_space() / 2).min(64 << 30) >> 20 << 20;
        if size < 2 << 30 { return Err(Error::other(msg!("Not enough free storage"))); }
        File::create(&d)?.set_len(size)?;
        say(format!("androgsi: {} MB of room for /data", size >> 20));
    }
    Ok(())
}

/// A line to the system: our end, and the kernel's.
fn line() -> io::Result<(File, OwnedFd)> {
    let (mut a, mut b) = (0, 0);
    if unsafe { libc::openpty(&mut a, &mut b, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) } != 0 { return Err(Error::last_os_error()); }
    let (ours, theirs) = unsafe { (File::from_raw_fd(a), OwnedFd::from_raw_fd(b)) };
    unsafe { libc::fcntl(ours.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC); }
    Ok((ours, theirs))
}

fn run(os: &Path, name: &str, (w, h): (u32, u32), density: u32) -> io::Result<()> {
    let programs = programs();
    for f in ["libkernel.so", "libinitrd.so", "libvendor.so", "libmetadata.so"] {
        if !programs.join(f).exists() { log::error!("no {f}"); return Err(Error::other(msg!("This version of AndroGsi has no kernel"))); }
    }
    // Its pages are pieces of the phone's memory, and cannot be smaller than the phone's own.
    if unsafe { libc::sysconf(libc::_SC_PAGESIZE) } > 4096 { return Err(Error::other(msg!("This phone uses memory pages of 16 KB. A GSI needs a phone with 4 KB pages."))); }
    crate::virgl::settle();
    let dir = crate::data_dir().join("run");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    say(format!("androgsi: starting {name}"));
    disks(os, &programs)?;
    log::info!("{}", crate::speed::phone());

    // Relative names: the path of a Unix socket has room for 107 letters, and Android's folders are deep.
    vhost::serve(&dir.join("gpu"), Box::new(androgpu::Gpu::new(w, h, crate::settings::hz(), crate::virgl::usable())))?;
    // Known before the ROM is told which driver to use: with the wrong one it shows nothing at all.
    let gpu = androgpu::ACCELERATED.load(std::sync::atomic::Ordering::SeqCst);
    vhost::serve(&dir.join("touch"), Box::new(input::Input::new(input::Kind::Touch, (w, h))?))?;
    vhost::serve(&dir.join("keyboard"), Box::new(input::Input::new(input::Kind::Keyboard, (w, h))?))?;
    vhost::serve(&dir.join("net"), Box::new(andronet::Card::new()?))?;

    let fast = fast();
    say(format!("androgsi: the {} engine{}", if fast { "fast" } else { "usual" }, engine_failed().map_or(String::new(), |e| format!(", because the fast one failed: {e}"))));
    say(format!("androgsi: the ROM draws with {}", if gpu { "the phone's GPU (virgl)" } else { "the CPU (SwiftShader)" }));
    let ((ours, theirs), (log, logs)) = (line()?, line()?);
    let real = |p: PathBuf| std::fs::canonicalize(p).map(|p| p.display().to_string());
    let mut c = Command::new(real(programs.join("libkernel.so"))?);
    c.args([format!("mem={}M", crate::settings::ram()), format!("ncpus={}", crate::settings::cpus()), "seccomp=on".into(), "pin=on".into(), format!("stub_exe={}", real(programs.join("libstub.so"))?)])
        .args(["uml_dir=.".into(), "umid=gsi".into(), format!("initrd={}", real(programs.join("libinitrd.so"))?)]);
    // The name after the commas is the disk's serial number. Without one, reading it in /sys ends this kernel on ARM64.
    for (n, file) in [("0r", os.join("system.img")), ("1r", programs.join("libvendor.so")), ("2", os.join("metadata.img")), ("3", os.join("data.img"))] {
        c.arg(format!("ubd{n}={},,AndroGsi", real(file)?));
    }
    // The other partitions of a maker's own firmware, which init.rs mounts by their names.
    let parts: Vec<&str> = crate::payload::PARTS[1..].iter().copied().filter(|p| os.join(format!("{p}.img")).exists()).collect();
    for (n, p) in parts.iter().enumerate() { c.arg(format!("ubd{}r={},,AndroGsi", n + 4, real(os.join(format!("{p}.img")))?)); }
    if !parts.is_empty() { c.arg(format!("androgsi.parts={}", parts.join(","))); }
    c.args(["virtio_uml.device=gpu:16", "virtio_uml.device=touch:18", "virtio_uml.device=keyboard:18", "virtio_uml.device=net:1"])
        .args(["con=null", "ssl=null", "ssl0=fd:0,fd:1", &format!("ssl1=fd:{0},fd:{0}", logs.as_raw_fd()), "console=ttyS0", "noreboot"])
        .args(["root=", "loop.max_part=7", "printk.devkmsg=on", "log_buf_len=2M", "audit=0", "firmware_class.path=/vendor/firmware"])
        .args(["androidboot.hardware=androgsi", "androidboot.force_normal_boot=1", "androidboot.selinux=permissive", "androidboot.verifiedbootstate=orange"])
        .args([&format!("androidboot.androgsi.timezone={}", timezone()), "androidboot.serialno=ANDROGSI", "androidboot.slot_suffix=",
            // No sound card yet: the audio service plays into nothing instead of looking for one.
            "androidboot.audio.tinyalsa.ignore_output=true", "androidboot.audio.tinyalsa.simulate_input=true", &format!("androidboot.lcd_density={density}"),
            &format!("androidboot.androgsi.light={}", crate::settings::get("light").is_some() as u8)])
        .args(if gpu { ["androidboot.hardware.egl=mesa", "androidboot.opengles.version=196610"] } else { ["androidboot.hardware.egl=angle", "androidboot.opengles.version=196609"] })
        .args(fast.then_some("inplace=on"))
        .args(std::env::var("ANDROGSI_ARGS").unwrap_or_default().split_whitespace())
        .current_dir(&dir).env_clear().env("HOME", ".").env("PATH", "/usr/bin:/bin:/system/bin");
    log::info!("{c:?}");

    c.stdin(Stdio::from(theirs.try_clone()?)).stdout(Stdio::from(theirs.try_clone()?)).stderr(Stdio::from(theirs));
    unsafe { c.pre_exec(|| { libc::setsid(); libc::ioctl(0, libc::TIOCSCTTY as _, 0); Ok(()) }); }
    let mut child = c.spawn()?;
    drop((c, logs)); // they hold the other ends of the lines
    *GROUP.lock().unwrap() = Some(child.id() as i32);
    *STATE.lock().unwrap() = State::On;
    #[cfg(target_os = "android")]
    crate::android::keep(&format!("{name} · AndroGsi"));

    let kernel = child.id() as i32;
    let again = (os.to_path_buf(), name.to_string(), (w, h), density);
    std::thread::spawn(move || crate::root::keep(kernel));
    let mut speed = crate::speed::Speed::new(kernel);
    std::thread::spawn(move || {
        // A phone can stop an app behind others, and the whole system with it. The log says so, or it looks like a fault of the system.
        let mut last = std::time::Instant::now();
        while runs(kernel) {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if last.elapsed().as_secs() >= 5 { say(format!("androgsi: the phone paused AndroGsi for {} s", last.elapsed().as_secs())); }
            last = std::time::Instant::now();
            #[cfg(target_os = "android")]
            crate::apk::battery(&crate::android::battery());
            crate::apk::look();
            crate::speed::tell();
            if let Some(l) = speed.line() { log::info!("{l}"); }
        }
    });
    // The start before this one stays: it is often the one that went wrong.
    for f in ["console", "system"] { let _ = std::fs::rename(crate::data_dir().join(format!("{f}.log")), crate::data_dir().join(format!("{f}.prev.log"))); }
    std::thread::spawn(move || listen(log, "system.log", "· "));
    std::thread::spawn(move || {
        listen(ours, "console.log", "");
        let how = child.wait();
        // The programs of the system are processes of their own.
        signal();
        *GROUP.lock().unwrap() = None;
        // A device that the kernel never came to still waits for it.
        for f in ["gpu", "touch", "keyboard", "net"] { let _ = std::os::unix::net::UnixStream::connect(dir.join(f)); }
        crate::apk::forget();
        say(format!("androgsi: the kernel ended, {}", how.map_or_else(|e| e.to_string(), |s| s.to_string())));
        let why = fault(&CONSOLE.lock().unwrap());
        let reboot = CONSOLE.lock().unwrap().iter().any(|l| l.contains("reboot: Restarting system"));
        let off = CONSOLE.lock().unwrap().iter().any(|l| l.contains("reboot: Power down"));
        let home = stage() == HOME;
        if !STOPPED.load(Relaxed) && !off && (fast || reboot) && RETRIES.fetch_update(Relaxed, Relaxed, |n| if home { Some(3) } else { n.checked_sub(1) }).is_ok() {
            // A ROM that starts again on its own word may do so once. Anything else is the engine's fault until the usual one fails too.
            if fast && !(reboot && (home || RETRIES.load(Relaxed) == 2)) {
                let e = if !why.is_empty() { why.clone() } else if reboot { "the ROM restarted twice".into() } else if CONSOLE.lock().unwrap().iter().any(|l| l.contains(STUCK)) { "a CPU stopped during the start".into() } else { "the kernel was killed".into() };
                crate::settings::set("engine", &format!("{} {}", crate::build(), e.chars().take(120).collect::<String>()));
            }
            CONSOLE.lock().unwrap().clear();
            say(format!("androgsi: the ROM starts again{}", if reboot { ", it asked for it" } else { "" }));
            let (os, name, size, density) = again;
            if begin(&os, &name, size, density).is_ok() { return; }
        }
        if stage() != HOME { *TOOK.lock().unwrap() = seconds(); }
        *STATE.lock().unwrap() = State::Ended(why);
        #[cfg(target_os = "android")]
        crate::android::keep("");
        crate::wake();
    });
    Ok(())
}

/// Why the kernel ended, "" for a shutdown. After its last words it takes the devices away, and what fails then is nobody's loss.
fn fault(log: &[String]) -> String {
    log.iter().take_while(|l| !l.contains("reboot: Power down") && !l.contains("reboot: Restarting system") && !l.contains("reboot: System halted"))
        .filter_map(|l| Some(l[l.find("Kernel panic")?..].to_string())).last().unwrap_or_default()
}

/// Reads a line until the kernel is gone, into a file of the data folder and, behind `mark`, into `CONSOLE`.
fn listen(mut line: File, file: &str, mark: &str) {
    let mut log = File::create(crate::data_dir().join(file)).ok();
    let (mut b, mut now, began) = ([0u8; 4096], Vec::new(), std::time::Instant::now());
    while let Ok(n @ 1..) = line.read(&mut b) {
        for &c in &b[..n] {
            if c != b'\n' { now.push(c); continue; }
            let l = plain(&String::from_utf8_lossy(&now));
            now.clear();
            if l.is_empty() { continue; }
            let l = format!("[{:7.2}] {mark}{l}", began.elapsed().as_secs_f32());
            look(&l);
            if let Some(f) = &mut log { let _ = writeln!(f, "{l}"); }
            echo(&l);
            let mut all = CONSOLE.lock().unwrap();
            if all.len() >= 5000 { all.drain(..1000); }
            all.push(l);
        }
        crate::wake();
    }
}

/// Without the escape sequences and other control characters of a terminal.
fn plain(l: &str) -> String {
    let (mut out, mut c) = (String::new(), l.chars().peekable());
    while let Some(x) = c.next() {
        if x != '\x1b' { if !x.is_control() { out.push(x); } continue; }
        match c.next() {
            Some('[') => { while c.next().is_some_and(|x| !('@'..='~').contains(&x)) {} }
            Some(']' | 'P') => { while c.next().is_some_and(|x| x != '\x07' && x != '\x1b') {} if c.peek() == Some(&'\\') { c.next(); } }
            _ => {}
        }
    }
    out.trim_end().to_string()
}

/// Shows a log of an earlier start, for a picture of the app.
pub fn replay(log: &str) { for l in log.lines() { look(l); CONSOLE.lock().unwrap().push(l.into()); } }

/// Pulls the plug.
/// The user's stop. The log otherwise ends as it does when Android ends the system.
pub fn stop() {
    say("androgsi: stopped from the app".into());
    kill();
}

pub fn runs(kernel: i32) -> bool { *GROUP.lock().unwrap() == Some(kernel) }
pub fn kill() { STOPPED.store(true, Relaxed); signal(); }
fn signal() { if let Some(g) = *GROUP.lock().unwrap() { unsafe { libc::kill(-g, libc::SIGKILL); } } }

#[cfg(test)]
mod tests {
    #[test]
    fn shutdown_is_no_fault() {
        let l = |t: &[&str]| t.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(super::fault(&l(&["[  9.10] reboot: Power down", "[  9.20] Kernel panic - not syncing: x"])), "");
        assert_eq!(super::fault(&l(&["[  9.10] Kernel panic - not syncing: x", "more"])), "Kernel panic - not syncing: x");
    }
    #[test]
    fn stages() {
        super::look("[ 9.1] Linux version 7.3"); super::look("[ 20.0] androgsi: stage zygote"); super::look("[ 21.0] androgsi: stage data");
        assert_eq!(super::stage(), 4);
        super::look("· I/RenderEngine(  300): renderer  : virgl (Adreno (TM) 825)");
        assert_eq!(super::renderer().unwrap(), "virgl (Adreno (TM) 825)");
    }
    #[test]
    fn plain() {
        assert_eq!(super::plain("\x1b[0;32m  OK  \x1b[0m] Started\x1b]3008;start=1\x1b\\ it\r"), "  OK  ] Started it");
    }
}
