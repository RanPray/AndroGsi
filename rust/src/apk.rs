//! Puts APKs into the running system: its helper (guest/src/agent.rs) connects over the virtual network, and takes one at a time.
use crate::msg;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Mutex;

/// The port of the router that the helper calls.
pub const PORT: u16 = 5037;

#[derive(Clone, PartialEq, Debug)]
pub enum State { Idle, Sending { name: String, done: u64, total: u64 }, Installing(String), Done(String), Failed(String) }
pub static STATE: Mutex<State> = Mutex::new(State::Idle);
static HAP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static HELPER: Mutex<Option<(BufReader<TcpStream>, TcpStream)>> = Mutex::new(None);
/// The same connection, for whoever cannot wait: HELPER stays locked for as long as an install takes.
static LINE: Mutex<Option<TcpStream>> = Mutex::new(None);

pub fn state() -> State { STATE.lock().unwrap().clone() }
pub fn set(s: State) { *STATE.lock().unwrap() = s; crate::wake(); }
pub fn busy() -> bool { matches!(state(), State::Sending { .. } | State::Installing(_)) }
/// HarmonyOS has a format of its own for apps.
pub fn kind() -> &'static str {
    if HAP.load(std::sync::atomic::Ordering::Relaxed) || crate::system::name().to_lowercase().contains("harmony") { "HAP" } else { "APK" }
}
/// The system has come far enough to take one. The screen asks this for each picture.
pub fn ready() -> bool { LINE.lock().unwrap().is_some() }
/// Ends an install that is still going, too.
fn hang_up() { if let Some(l) = LINE.lock().unwrap().take() { let _ = l.shutdown(std::net::Shutdown::Both); } }
pub fn forget() { hang_up(); *HELPER.lock().unwrap() = None; SETUP.store(false, std::sync::atomic::Ordering::Relaxed); if busy() { set(State::Failed(msg!("The system is off.").into())); } }

/// The router's side of the helper's connection. Both ends are ours: no other app gets in between.
pub fn answer() -> io::Result<TcpStream> {
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let near = TcpStream::connect(l.local_addr()?)?;
    let far = loop { let (s, from) = l.accept()?; if from == near.local_addr()? { break s; } };
    near.set_nonblocking(true)?;
    near.set_nodelay(true)?;
    std::thread::spawn(move || {
        let Ok(copy) = far.try_clone() else { return };
        let mut r = BufReader::new(far);
        let mut l = String::new();
        if r.read_line(&mut l).is_ok() && l.starts_with("ready") {
            HAP.store(l.trim() == "ready hap", std::sync::atomic::Ordering::Relaxed);
            log::info!("the system takes {}s now", kind());
            // Android's helper comes with the home screen; that of HarmonyOS is there before.
            if kind() == "APK" { crate::machine::home(); }
            let line = copy.try_clone().ok(); *HELPER.lock().unwrap() = Some((r, copy)); *LINE.lock().unwrap() = line; crate::wake(); }
    });
    Ok(near)
}

/// The phone's battery for the ROM, once each time that it changes: `57 3 0 312`, percent, status, charger, tenths of a degree.
pub fn battery(now: &str) {
    static TOLD: Mutex<String> = Mutex::new(String::new());
    if now.is_empty() || busy() || kind() == "HAP" { return; }
    let mut h = HELPER.lock().unwrap();
    let mut told = TOLD.lock().unwrap();
    let Some((r, w)) = h.as_mut() else { return told.clear() };
    if *told == now { return; }
    let mut l = String::new();
    if writeln!(w, "battery {now}").is_err() || !matches!(r.read_line(&mut l), Ok(1..)) { *h = None; hang_up(); return; }
    *told = now.into();
}

/// The ROM's own first setup waits for its answers.
pub static SETUP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Asks the helper `what`, and gives the word after "done" and what `more` reads after it.
fn ask<T>(what: &str, more: impl FnOnce(&str, &mut BufReader<TcpStream>) -> io::Result<T>) -> Option<T> {
    if busy() { return None; }
    let mut h = HELPER.lock().unwrap();
    let (r, w) = h.as_mut()?;
    let mut l = String::new();
    let a = writeln!(w, "{what}").and_then(|_| r.read_line(&mut l)).and_then(|_| more(l.trim().strip_prefix("done ").ok_or(io::ErrorKind::InvalidData)?, r));
    if let Err(e) = &a { log::warn!("the ROM's helper, {what}: {e}"); *h = None; hang_up(); }
    a.ok()
}
/// Whether the ROM's first setup still waits; `skip` leaves it out.
pub fn setup(skip: bool) {
    if let Some(waits) = ask(if skip { "setup 1" } else { "setup 0" }, |a, _| Ok(a == "waits")) { if SETUP.swap(waits, std::sync::atomic::Ordering::Relaxed) != waits { crate::wake(); } }
}
/// The ROM's crash reports, kept in `crashes.txt` for Share the log: its /data cannot be read from outside.
pub fn crashes() {
    let t = ask("crashes 0", |a, r| {
        let n: usize = a.parse().map_err(|_| io::ErrorKind::InvalidData)?;
        if n > 16 << 20 { return Err(io::ErrorKind::InvalidData.into()); }
        let mut t = vec![0; n];
        r.read_exact(&mut t)?;
        Ok(t)
    });
    if let Some(t) = t { let _ = std::fs::write(crate::data_dir().join("crashes.txt"), t); }
}
/// Called once a second while a ROM runs.
pub fn look() {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if n % 10 == 0 { setup(false); }
    if n % 120 == 60 { crashes(); }
}

pub fn install(mut f: File, name: String) {
    if busy() { return; }
    let total = f.metadata().map_or(0, |m| m.len());
    let mut head = [0; 4];
    if f.read_exact(&mut head).is_err() || head != *b"PK\x03\x04" { return set(State::Failed(msg!("This file is not an APK").into())); }
    set(State::Sending { name: name.clone(), done: 0, total });
    std::thread::spawn(move || {
        let r = send(f, &head, &name, total);
        if let Err(e) = &r { log::error!("{name}: {e}"); }
        set(match r {
            Ok(a) if a.starts_with("done") => State::Done(name),
            Ok(a) => State::Failed(a.trim_start_matches("failed ").to_string()),
            Err(_) => { hang_up(); *HELPER.lock().unwrap() = None; State::Failed(msg!("The system did not take the APK. Try again in a moment.").into()) }
        });
    });
}

fn send(mut f: File, head: &[u8], name: &str, total: u64) -> io::Result<String> {
    let mut h = HELPER.lock().unwrap();
    let (r, w) = h.as_mut().ok_or(io::ErrorKind::NotConnected)?;
    write!(w, "install {total}\n")?;
    w.write_all(head)?;
    let start = std::time::Instant::now();
    log::info!("{name}: {total} bytes go into the ROM");
    let (mut b, mut done) = (vec![0; 256 << 10], head.len() as u64);
    while done < total {
        let n = f.read(&mut b)?;
        if n == 0 { return Err(io::ErrorKind::UnexpectedEof.into()); }
        w.write_all(&b[..n])?;
        done += n as u64;
        set(State::Sending { name: name.into(), done, total });
    }
    log::info!("{name}: sent after {:.1} s", start.elapsed().as_secs_f32());
    set(State::Installing(name.into()));
    let mut l = String::new();
    if r.read_line(&mut l)? == 0 { return Err(io::ErrorKind::UnexpectedEof.into()); }
    log::info!("{name}: {} after {:.1} s", l.trim(), start.elapsed().as_secs_f32());
    Ok(l.trim().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_screen_does_not_wait_for_an_install() {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let near = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        *HELPER.lock().unwrap() = Some((BufReader::new(near.try_clone().unwrap()), near.try_clone().unwrap()));
        *LINE.lock().unwrap() = Some(near);
        let installing = std::thread::spawn(|| { let mut h = HELPER.lock().unwrap(); h.as_mut().unwrap().0.read_line(&mut String::new()).unwrap() });
        while HELPER.try_lock().is_ok() { std::thread::yield_now(); }
        let (t, r) = std::sync::mpsc::channel();
        std::thread::spawn(move || t.send(ready()));
        assert_eq!(r.recv_timeout(std::time::Duration::from_secs(5)), Ok(true));
        // And turning the ROM off ends it.
        forget();
        assert_eq!(installing.join().unwrap(), 0);
        assert!(!ready());
    }
}
