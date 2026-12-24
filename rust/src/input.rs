//! The keyboard and the mouse of the AndroGsi computer: two virtio input devices. Keys and buttons are Linux event codes, which
//! Android gives for real keyboards and mice too.
use crate::vhost::{Device, Memory};
use std::collections::VecDeque;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::{Arc, Mutex};

pub const LEFT: u16 = 0x110;
pub const RIGHT: u16 = 0x111;
const REL_X: u16 = 0;
const REL_Y: u16 = 1;
const REL_WHEEL: u16 = 8;

struct Pipe { events: Mutex<VecDeque<[u8; 8]>>, wake: OwnedFd }
pub struct Input { name: &'static str, mouse: bool, pipe: Arc<Pipe>, select: (u8, u8) }

static KEYBOARD: Mutex<Option<Arc<Pipe>>> = Mutex::new(None);
static MOUSE: Mutex<Option<Arc<Pipe>>> = Mutex::new(None);

impl Input {
    pub fn new(mouse: bool) -> io::Result<Input> {
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 { return Err(io::Error::last_os_error()); }
        let pipe = Arc::new(Pipe { events: Mutex::default(), wake: unsafe { OwnedFd::from_raw_fd(fd) } });
        *(if mouse { &MOUSE } else { &KEYBOARD }).lock().unwrap() = Some(pipe.clone());
        Ok(Input { name: if mouse { "AndroGsi mouse" } else { "AndroGsi keyboard" }, mouse, pipe, select: (0, 0) })
    }
}

fn send(to: &Mutex<Option<Arc<Pipe>>>, events: &[(u16, u16, i32)]) {
    let Some(p) = to.lock().unwrap().clone() else { return };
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

pub fn key(code: u16, down: bool) { send(&KEYBOARD, &[(1, code, down as i32)]); }
pub fn button(code: u16, down: bool) { send(&MOUSE, &[(1, code, down as i32)]); }
pub fn motion(dx: i32, dy: i32) { if (dx, dy) != (0, 0) { send(&MOUSE, &[(2, REL_X, dx), (2, REL_Y, dy)]); } }
pub fn wheel(steps: i32) { send(&MOUSE, &[(2, REL_WHEEL, steps)]); }

impl Device for Input {
    fn queues(&self) -> usize { 2 }
    fn set_config(&mut self, at: usize, b: &[u8]) {
        for (i, v) in b.iter().enumerate() { match at + i { 0 => self.select.0 = *v, 1 => self.select.1 = *v, _ => {} } }
    }
    fn config(&self) -> Vec<u8> {
        let bits = |codes: &mut dyn Iterator<Item = u16>| { let mut m = vec![0u8; 96]; for c in codes { m[c as usize / 8] |= 1 << (c % 8); } while m.last() == Some(&0) { m.pop(); } m };
        let v = match (self.select, self.mouse) {
            ((1, _), _) => self.name.as_bytes().to_vec(),
            ((0x11, 1), false) => bits(&mut (1..=248)),
            ((0x11, 0x14), false) => vec![0], // it repeats held keys: the kernel only asks whether this is there
            ((0x11, 1), true) => bits(&mut [LEFT, RIGHT, 0x112].into_iter()),
            ((0x11, 2), true) => bits(&mut [REL_X, REL_Y, REL_WHEEL].into_iter()),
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
