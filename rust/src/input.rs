//! What the system is touched and typed with: a touchscreen and a keyboard, two virtio input devices. Keys are Linux event
//! codes, which Android gives for real keyboards too.
use crate::vhost::{Device, Memory};
use std::collections::VecDeque;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::{Arc, Mutex};

const SLOT: u16 = 0x2F;
const X: u16 = 0x35;
const Y: u16 = 0x36;
const FINGER: u16 = 0x39;
const FINGERS: usize = 10;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Touch, Keyboard }
use Kind::*;

struct Pipe { events: Mutex<VecDeque<[u8; 8]>>, wake: OwnedFd }
/// `size`: the screen's, for a touchscreen.
pub struct Input { kind: Kind, size: (u32, u32), pipe: Arc<Pipe>, select: (u8, u8) }

static TO: [Mutex<Option<Arc<Pipe>>>; 2] = [const { Mutex::new(None) }; 2];
/// The fingers on the touchscreen by their place in its table, and how many came down so far.
static DOWN: Mutex<([Option<u64>; FINGERS], i32)> = Mutex::new(([None; FINGERS], 0));

impl Input {
    pub fn new(kind: Kind, size: (u32, u32)) -> io::Result<Input> {
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 { return Err(io::Error::last_os_error()); }
        let pipe = Arc::new(Pipe { events: Mutex::default(), wake: unsafe { OwnedFd::from_raw_fd(fd) } });
        *TO[kind as usize].lock().unwrap() = Some(pipe.clone());
        if kind == Touch { *DOWN.lock().unwrap() = ([None; FINGERS], 0); }
        Ok(Input { kind, size, pipe, select: (0, 0) })
    }
}

fn send(to: Kind, events: &[(u16, u16, i32)]) {
    let Some(p) = TO[to as usize].lock().unwrap().clone() else { return };
    let mut q = p.events.lock().unwrap();
    if q.len() > 4096 { return; } // nobody reads: the system has not come so far, or hangs
    for &(t, c, v) in events.iter().chain(&[(0, 0, 0)]) {
        let mut e = [0; 8];
        e[..2].copy_from_slice(&t.to_le_bytes());
        e[2..4].copy_from_slice(&c.to_le_bytes());
        e[4..].copy_from_slice(&v.to_le_bytes());
        q.push_back(e);
    }
    unsafe { libc::write(p.wake.as_raw_fd(), 1u64.to_ne_bytes().as_ptr().cast(), 8); }
}

pub fn key(code: u16, down: bool) { send(Keyboard, &[(1, code, down as i32)]); }

/// A finger: `phase` 0 down, 1 move, 2 up, in the pixels of the system's screen. A finger that never came down is not there.
pub fn touch(id: u64, phase: u8, x: i32, y: i32) {
    let mut d = DOWN.lock().unwrap();
    let Some(slot) = d.0.iter().position(|f| *f == if phase == 0 { None } else { Some(id) }) else { return };
    let first = d.0.iter().all(Option::is_none);
    // Off its charger a ROM turns its screen off, and there is no power button here: the first touch after a while wakes it, as the
    // key for that alone (143), which does nothing to a screen that is on.
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let last = LAST.lock().unwrap().replace(std::time::Instant::now());
    if phase == 0 && last.is_none_or(|l| l.elapsed().as_secs() >= 3) { key(143, true); key(143, false); }
    let mut e = vec![(3, SLOT, slot as i32)];
    match phase {
        0 => { d.0[slot] = Some(id); d.1 = (d.1 + 1) & 0xFFFF; e.extend([(3, FINGER, d.1), (3, X, x), (3, Y, y)]); if first { e.push((1, 0x14A, 1)); } }
        1 => e.extend([(3, X, x), (3, Y, y)]),
        _ => { d.0[slot] = None; e.push((3, FINGER, -1)); if d.0.iter().all(Option::is_none) { e.push((1, 0x14A, 0)); } }
    }
    send(Touch, &e);
}

impl Device for Input {
    fn queues(&self) -> usize { 2 }
    fn set_config(&mut self, at: usize, b: &[u8]) {
        for (i, v) in b.iter().enumerate() { match at + i { 0 => self.select.0 = *v, 1 => self.select.1 = *v, _ => {} } }
    }
    fn config(&self) -> Vec<u8> {
        let bits = |codes: &mut dyn Iterator<Item = u16>| { let mut m = vec![0u8; 96]; for c in codes { m[c as usize / 8] |= 1 << (c % 8); } while m.last() == Some(&0) { m.pop(); } m };
        let v = match (self.select, self.kind) {
            ((1, _), k) => ["AndroGsi touchscreen", "AndroGsi keyboard"][k as usize].as_bytes().to_vec(),
            ((0x10, _), Touch) => vec![2], // its touches are where the picture is
            ((0x11, 1), Touch) => bits(&mut [0x14A].into_iter()),
            ((0x11, 3), Touch) => bits(&mut [SLOT, X, Y, FINGER].into_iter()),
            ((0x12, a), Touch) => {
                let max = match a as u16 { SLOT => FINGERS as u32 - 1, X => self.size.0 - 1, Y => self.size.1 - 1, FINGER => 0xFFFF, _ => 0 };
                [0, max, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect()
            }
            ((0x11, 1), Keyboard) => bits(&mut (1..=248)),
            ((0x11, 0x14), Keyboard) => vec![0], // it repeats held keys: the kernel only asks whether this is there
            _ => vec![],
        };
        let mut c = vec![self.select.0, self.select.1, v.len() as u8, 0, 0, 0, 0, 0];
        c.extend_from_slice(&v);
        c
    }
    // Queue 0 has buffers for events; 1 is the lamps of the keyboard, which nobody sees.
    fn handle(&mut self, queue: usize, _b: &[u8], _m: &Memory) -> io::Result<Option<Vec<u8>>> { Ok((queue == 1).then(Vec::new)) }
    fn wake(&self) -> Option<RawFd> { Some(self.pipe.wake.as_raw_fd()) }
    fn offer(&mut self) -> Option<Vec<u8>> {
        let mut n = [0u8; 8];
        unsafe { libc::read(self.pipe.wake.as_raw_fd(), n.as_mut_ptr().cast(), 8); }
        self.pipe.events.lock().unwrap().pop_front().map(|e| e.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_fingers() {
        let mut i = Input::new(Touch, (720, 1600)).unwrap();
        touch(7, 0, 10, 20); touch(9, 0, 30, 40); touch(8, 1, 0, 0); touch(7, 2, 0, 0); touch(9, 2, 0, 0);
        let mut e = vec![];
        while let Some(b) = i.offer() { e.push((b[0], u16::from_le_bytes([b[2], b[3]]), i32::from_le_bytes(b[4..].try_into().unwrap()))); }
        let t = |c, v| (3, c, v);
        assert_eq!(e, [t(SLOT, 0), t(FINGER, 1), t(X, 10), t(Y, 20), (1, 0x14A, 1), (0, 0, 0), t(SLOT, 1), t(FINGER, 2), t(X, 30), t(Y, 40), (0, 0, 0),
            t(SLOT, 0), t(FINGER, -1), (0, 0, 0), t(SLOT, 1), t(FINGER, -1), (1, 0x14A, 0), (0, 0, 0)]);
        i.select = (0x12, Y as u8);
        assert_eq!(i.config()[8..16], [0, 0, 0, 0, 0x3F, 6, 0, 0]);
    }
}
