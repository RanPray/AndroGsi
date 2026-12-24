//! The running system: its kernel as a program beside the app, with the screen, keyboard and mouse the app gives it.
use crate::{androgpu, andronet, input, iso, msg, vhost};
use std::fs::File;
use std::io::{self, Error, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

#[derive(Clone, PartialEq, Debug)]
pub enum State { Off, On, Ended(String) }

pub static STATE: Mutex<State> = Mutex::new(State::Off);
/// What the kernel and the system wrote on the serial line, without colours. Also in `console.log` of the data folder.
pub static CONSOLE: Mutex<Vec<String>> = Mutex::new(Vec::new());
static GROUP: Mutex<Option<i32>> = Mutex::new(None);

pub fn state() -> State { STATE.lock().unwrap().clone() }

/// The folder of the kernel: libkernel.so, libstub.so and libmodules.so. Android starts programs only from there, and only by such names.
fn programs() -> PathBuf {
    #[cfg(target_os = "android")]
    return crate::android::native_dir().into();
    #[cfg(not(target_os = "android"))]
    std::env::var_os("ANDROGSI_KERNEL").map_or_else(|| "kernel/out".into(), Into::into)
}

/// Starts the system of `image` as its menu entry `start` says. `size` is the screen's.
/// `keep`: the system may write behind the ISO's end, as on a USB stick that is larger than what was put on it.
pub fn start(image: &Path, disc: &iso::Iso, start: &iso::Start, size: (u32, u32), keep: bool) -> Result<(), String> {
    CONSOLE.lock().unwrap().clear();
    run(image, disc, start, size, keep).map_err(|e| { say(format!("androbios: {e}")); e.to_string() })
}

fn say(l: String) { log::info!("{l}"); CONSOLE.lock().unwrap().push(l); }

fn run(image: &Path, disc: &iso::Iso, start: &iso::Start, (w, h): (u32, u32), keep: bool) -> io::Result<()> {
    let kernel = programs();
    if !kernel.join("libkernel.so").exists() { return Err(Error::other(msg!("This version of AndroGsi has no kernel"))); }
    let dir = crate::data_dir().join("run");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    say(format!("androbios: starting \"{}\"", start.title));

    // What the system starts from: the ISO's own first files, then the list of our kernel's drivers.
    let mut initrd = File::create(dir.join("initrd"))?;
    let iso = File::open(image)?;
    for p in &start.initrd {
        let e = disc.files.iter().find(|e| e.path == *p).ok_or_else(|| Error::other(p.clone()))?;
        say(format!("androbios: /{p}  {} bytes", e.size));
        let (mut b, mut at) = (vec![0; 1 << 20], 0);
        while at < e.size {
            let n = b.len().min((e.size - at) as usize);
            iso.read_exact_at(&mut b[..n], e.start + at)?;
            initrd.write_all(&b[..n])?;
            at += n as u64;
        }
        // The next archive begins at a multiple of 4.
        initrd.write_all(&[0; 3][..(e.size.wrapping_neg() % 4) as usize])?;
    }
    initrd.write_all(&std::fs::read(kernel.join("libmodules.so"))?)?;

    // Relative names: the path of a Unix socket has room for 107 letters, and Android's folders are deep.
    vhost::serve(&dir.join("gpu"), Box::new(androgpu::Gpu::new(w, h)))?;
    vhost::serve(&dir.join("keyboard"), Box::new(input::Input::new(false)?))?;
    vhost::serve(&dir.join("mouse"), Box::new(input::Input::new(true)?))?;
    vhost::serve(&dir.join("net"), Box::new(andronet::Card::new()?))?;

    let quiet = |a: &&str| !matches!(*a, "quiet" | "splash") && !a.starts_with("console=");
    // fsck.mode: the import has compared every byte already.
    let mut c = Command::new(std::fs::canonicalize(kernel.join("libkernel.so"))?);
    c.args([format!("mem={}M", crate::settings::ram()), format!("ncpus={}", crate::settings::cpus()), "seccomp=on".into(), format!("stub_exe={}", std::fs::canonicalize(kernel.join("libstub.so"))?.display())])
        .args(["uml_dir=.", "umid=pc", "initrd=initrd"])
        // The name after the commas is the disk's serial number. Without one, reading it in /sys ends this kernel on ARM64.
        .arg(format!("ubd0{}={},,AndroGsi", if keep && room(image)? { "" } else { "r" }, std::fs::canonicalize(image)?.display()))
        .args(["virtio_uml.device=gpu:16", "virtio_uml.device=keyboard:18", "virtio_uml.device=mouse:18", "virtio_uml.device=net:1"])
        .args(["con=null", "ssl=null", "ssl0=fd:0,fd:1", "console=ttyS0", "console=tty0", "noreboot", "fsck.mode=skip"])
        // Empty, or this kernel puts root=98:0 there, and Alpine takes that for an installed system. The ISO's own comes after it.
        .arg("root=")
        .args(start.args.split_whitespace().filter(quiet))
        // Casper, which starts many live systems, makes a partition for the user's files by itself, but uses it only when told.
        .args(disc.files.iter().any(|f| f.path.starts_with("casper/")).then_some("persistent").filter(|_| keep))
        .args(std::env::var("ANDROGSI_ARGS").unwrap_or_default().split_whitespace())
        .current_dir(&dir).env_clear().env("HOME", ".").env("PATH", "/usr/bin:/bin:/system/bin");
    log::info!("{c:?}");

    let (mut a, mut b) = (0, 0);
    if unsafe { libc::openpty(&mut a, &mut b, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) } != 0 { return Err(Error::last_os_error()); }
    let (ours, theirs) = unsafe { (File::from_raw_fd(a), OwnedFd::from_raw_fd(b)) };
    unsafe { libc::fcntl(ours.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC); }
    c.stdin(Stdio::from(theirs.try_clone()?)).stdout(Stdio::from(theirs.try_clone()?)).stderr(Stdio::from(theirs));
    unsafe { c.pre_exec(|| { libc::setsid(); libc::ioctl(0, libc::TIOCSCTTY as _, 0); Ok(()) }); }
    let mut child = c.spawn()?;
    drop(c); // it holds the other end of the line
    *GROUP.lock().unwrap() = Some(child.id() as i32);
    *STATE.lock().unwrap() = State::On;
    #[cfg(target_os = "android")]
    crate::android::keep(&format!("{} · AndroGsi", disc.name));

    std::thread::spawn(|| {
        // A phone can stop an app behind others, and the whole system with it. The log says so, or it looks like a fault of the system.
        let mut last = std::time::Instant::now();
        while state() == State::On {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if last.elapsed().as_secs() >= 5 { say(format!("androbios: Android paused AndroGsi for {} s", last.elapsed().as_secs())); }
            last = std::time::Instant::now();
        }
    });
    std::thread::spawn(move || {
        listen(ours);
        let how = child.wait();
        // The programs of the system are processes of their own.
        kill();
        *GROUP.lock().unwrap() = None;
        say(format!("androbios: the kernel ended, {}", how.map_or_else(|e| e.to_string(), |s| s.to_string())));
        let why = fault(&CONSOLE.lock().unwrap());
        *STATE.lock().unwrap() = State::Ended(why);
        #[cfg(target_os = "android")]
        crate::android::keep("");
        crate::wake();
    });
    Ok(())
}

/// Gives the ISO's file room behind its end, once: it takes storage only as it fills. The file `room` beside it says that it has.
/// false: there is too little storage for it.
fn room(image: &Path) -> io::Result<bool> {
    let mark = image.with_file_name("room");
    if mark.exists() { return Ok(true); }
    let extra = (crate::system::free_space() / 2).min(32 << 30) >> 20 << 20;
    if extra < 1 << 30 { say("androbios: no room for files, too little free storage".into()); return Ok(false); }
    let f = File::options().write(true).open(image)?;
    let len = f.metadata()?.len();
    f.set_len(len + extra)?;
    std::fs::write(mark, len.to_string())?;
    say(format!("androbios: {} MB of room behind the ISO", extra >> 20));
    Ok(true)
}

/// Why the kernel ended, "" for a shutdown. After its last words it takes the devices away, and what fails then is nobody's loss.
fn fault(log: &[String]) -> String {
    log.iter().take_while(|l| !l.contains("reboot: Power down") && !l.contains("reboot: Restarting system") && !l.contains("reboot: System halted"))
        .filter_map(|l| Some(l[l.find("Kernel panic")?..].to_string())).last().unwrap_or_default()
}

/// Reads the serial line until the kernel is gone.
fn listen(mut line: File) {
    let mut log = File::create(crate::data_dir().join("console.log")).ok();
    let (mut b, mut now, began) = ([0u8; 4096], Vec::new(), std::time::Instant::now());
    while let Ok(n @ 1..) = line.read(&mut b) {
        for &c in &b[..n] {
            if c != b'\n' { now.push(c); continue; }
            let l = plain(&String::from_utf8_lossy(&now));
            now.clear();
            if l.is_empty() { continue; }
            let l = format!("[{:7.2}] {l}", began.elapsed().as_secs_f32());
            if let Some(f) = &mut log { let _ = writeln!(f, "{l}"); }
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

/// The console of the last start, of an earlier run of the app too.
pub fn last_log() -> Vec<String> {
    let now = CONSOLE.lock().unwrap().clone();
    if !now.is_empty() { return now; }
    std::fs::read_to_string(crate::data_dir().join("console.log")).map(|t| t.lines().map(String::from).collect()).unwrap_or_default()
}

/// The power button: the system shuts down by itself.
pub fn power() { input::key(116, true); input::key(116, false); }

/// Pulls the plug.
pub fn kill() { if let Some(g) = *GROUP.lock().unwrap() { unsafe { libc::kill(-g, libc::SIGKILL); } } }

#[cfg(test)]
mod tests {
    #[test]
    fn shutdown_is_no_fault() {
        let l = |t: &[&str]| t.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(super::fault(&l(&["[  9.10] reboot: Power down", "[  9.20] Kernel panic - not syncing: x"])), "");
        assert_eq!(super::fault(&l(&["[  9.10] Kernel panic - not syncing: x", "more"])), "Kernel panic - not syncing: x");
    }
    #[test]
    fn plain() {
        assert_eq!(super::plain("\x1b[0;32m  OK  \x1b[0m] Started\x1b]3008;start=1\x1b\\ it\r"), "  OK  ] Started it");
    }
}
