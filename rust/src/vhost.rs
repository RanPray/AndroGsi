//! The hardware of the AndroGsi computer, as its kernel sees it: virtio devices that the app answers over Unix sockets, in the
//! vhost-user protocol. The kernel sends its memory as a file descriptor; the queues of requests lie in that memory.
use std::io::{self, Error, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{fence, AtomicU16, Ordering};

const F_VERSION_1: u64 = 1 << 32;
const F_PROTOCOL: u64 = 1 << 30;
const PROTOCOL_CONFIG: u64 = 1 << 9;

fn bad(m: &str) -> Error { Error::new(io::ErrorKind::InvalidData, format!("vhost: {m}")) }

/// The kernel's memory, mapped into this process.
#[derive(Default)]
pub struct Memory(Vec<Region>);
struct Region { at: u64, len: u64, base: *mut u8, map: (*mut libc::c_void, usize) }
impl Drop for Region { fn drop(&mut self) { unsafe { libc::munmap(self.map.0, self.map.1); } } }

impl Memory {
    pub fn ptr(&self, at: u64, len: u64) -> io::Result<*mut u8> {
        let end = at.checked_add(len).ok_or_else(|| bad("address"))?;
        self.0.iter().find(|r| at >= r.at && end <= r.at + r.len).map(|r| unsafe { r.base.add((at - r.at) as usize) }).ok_or_else(|| bad("address outside the memory"))
    }
    /// Copies out: the other side may write at any time, so nothing here borrows its memory.
    pub fn read(&self, at: u64, b: &mut [u8]) -> io::Result<()> { let p = self.ptr(at, b.len() as u64)?; unsafe { std::ptr::copy_nonoverlapping(p, b.as_mut_ptr(), b.len()) }; Ok(()) }
    pub fn write(&self, at: u64, b: &[u8]) -> io::Result<()> { let p = self.ptr(at, b.len() as u64)?; unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len()) }; Ok(()) }
    fn index(&self, at: u64) -> io::Result<&AtomicU16> {
        if at % 2 != 0 { return Err(bad("address")); }
        Ok(unsafe { &*(self.ptr(at, 2)? as *const AtomicU16) })
    }
}

#[derive(Default)]
struct Queue { size: u16, desc: u64, avail: u64, used: u64, seen: u16, kick: Option<OwnedFd>, call: Option<OwnedFd> }

/// One request: what the kernel wrote for the device, and where the answer goes.
pub struct Request { pub input: Vec<u8>, head: u16, out: Vec<(u64, u32)> }

impl Queue {
    fn pop(&mut self, m: &Memory) -> io::Result<Option<Request>> {
        if self.size == 0 { return Ok(None); }
        let idx = m.index(self.avail + 2)?.load(Ordering::Acquire);
        if idx == self.seen { return Ok(None); }
        let mut b = [0; 2];
        m.read(self.avail + 4 + 2 * (self.seen % self.size) as u64, &mut b)?;
        self.seen = self.seen.wrapping_add(1);
        let head = u16::from_le_bytes(b);
        let mut r = Request { input: vec![], head, out: vec![] };
        let (mut table, mut len, mut i) = (self.desc, self.size as u32, head as u32);
        // A chain is no longer than its table; more is a loop.
        for _ in 0..=1024 {
            if i >= len { return Err(bad("descriptor")); }
            let mut d = [0; 16];
            m.read(table + 16 * i as u64, &mut d)?;
            let (at, n, flags, next) = (u64::from_le_bytes(d[..8].try_into().unwrap()), u32::from_le_bytes(d[8..12].try_into().unwrap()), u16::from_le_bytes([d[12], d[13]]), u16::from_le_bytes([d[14], d[15]]));
            if flags & 4 != 0 { (table, len, i) = (at, n / 16, 0); continue; } // the chain is in a table of its own
            if flags & 2 != 0 { r.out.push((at, n)); } else {
                if r.input.len() + n as usize > 64 << 20 { return Err(bad("request too long")); }
                let from = r.input.len();
                r.input.resize(from + n as usize, 0);
                m.read(at, &mut r.input[from..])?;
            }
            if flags & 1 == 0 { return Ok(Some(r)); }
            i = next as u32;
        }
        Err(bad("descriptor loop"))
    }

    fn push(&mut self, m: &Memory, r: Request, answer: &[u8]) -> io::Result<()> {
        let mut done = 0;
        for (at, n) in r.out {
            let n = (n as usize).min(answer.len() - done);
            m.write(at, &answer[done..done + n])?;
            done += n;
        }
        let idx = m.index(self.used + 2)?;
        let k = idx.load(Ordering::Relaxed);
        let mut e = [0; 8];
        e[..4].copy_from_slice(&(r.head as u32).to_le_bytes());
        e[4..].copy_from_slice(&(done as u32).to_le_bytes());
        m.write(self.used + 4 + 8 * (k % self.size) as u64, &e)?;
        idx.store(k.wrapping_add(1), Ordering::Release);
        fence(Ordering::SeqCst);
        // Flag 1: the driver looks by itself and wants no interrupt.
        if m.index(self.avail)?.load(Ordering::Relaxed) & 1 == 0 {
            if let Some(c) = &self.call { unsafe { libc::write(c.as_raw_fd(), 1u64.to_ne_bytes().as_ptr().cast(), 8); } }
        }
        Ok(())
    }
}

pub trait Device: Send {
    /// Once, on the thread that makes all the other calls.
    fn start(&mut self) {}
    fn queues(&self) -> usize;
    /// What the device can do beyond the least, as its kind's bits.
    fn features(&self) -> u64 { 0 }
    /// The configuration space as it reads now.
    fn config(&self) -> Vec<u8>;
    fn set_config(&mut self, _at: usize, _b: &[u8]) {}
    /// A request, and its answer; None leaves it for `offer`.
    fn handle(&mut self, queue: usize, input: &[u8], m: &Memory) -> io::Result<Option<Vec<u8>>>;
    /// Becomes readable when `offer` has something.
    fn wake(&self) -> Option<RawFd> { None }
    /// The next thing the device tells the driver, in one of the buffers of queue 0 that `handle` left.
    fn offer(&mut self) -> Option<Vec<u8>> { None }
}

/// Serves `dev` at `path` until the kernel goes away. The socket exists when this returns.
pub fn serve(path: &Path, dev: Box<dyn Device>) -> io::Result<()> {
    let _ = std::fs::remove_file(path);
    let l = UnixListener::bind(path)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (ready, started) = std::sync::mpsc::channel();
    std::thread::Builder::new().name(name.clone()).spawn(move || {
        let mut dev = dev;
        dev.start();
        let _ = ready.send(());
        let Ok((s, _)) = l.accept() else { return };
        if let Err(e) = session(s, dev) { log::info!("{name}: {e}"); }
    })?;
    let _ = started.recv();
    Ok(())
}

fn session(mut s: UnixStream, mut dev: Box<dyn Device>) -> io::Result<()> {
    let mut mem = Memory::default();
    let mut q: Vec<Queue> = (0..dev.queues()).map(|_| Queue::default()).collect();
    let mut waiting: std::collections::VecDeque<Request> = Default::default();
    loop {
        // Without a buffer to put it in, what the device has to say waits.
        let mut fds = vec![s.as_raw_fd(), dev.wake().filter(|_| !waiting.is_empty()).unwrap_or(-1)];
        fds.extend(q.iter().map(|q| q.kick.as_ref().map_or(-1, |k| k.as_raw_fd())));
        let mut p: Vec<libc::pollfd> = fds.iter().map(|&fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
        if unsafe { libc::poll(p.as_mut_ptr(), p.len() as _, -1) } < 0 {
            let e = Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted { continue; }
            return Err(e);
        }
        if p[0].revents != 0 { message(&mut s, &mut dev, &mut mem, &mut q)?; }
        for i in 0..q.len() {
            if p[2 + i].revents == 0 { continue; }
            let mut n = [0u8; 8];
            unsafe { libc::read(p[2 + i].fd, n.as_mut_ptr().cast(), 8); }
            while let Some(r) = q[i].pop(&mem)? {
                match dev.handle(i, &r.input, &mem)? { Some(a) => q[i].push(&mem, r, &a)?, None => waiting.push_back(r) }
            }
        }
        if p[1].revents != 0 || !waiting.is_empty() {
            while !waiting.is_empty() {
                let Some(a) = dev.offer() else { break };
                q[0].push(&mem, waiting.pop_front().unwrap(), &a)?;
            }
        }
    }
}

fn message(s: &mut UnixStream, dev: &mut Box<dyn Device>, mem: &mut Memory, q: &mut [Queue]) -> io::Result<()> {
    let mut h = [0u8; 12];
    let mut fds = receive(s, &mut h)?;
    let word = |b: &[u8], i: usize| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    let (request, size) = (word(&h, 0), word(&h, 2) as usize);
    if size > 4096 { return Err(bad("message too long")); }
    let mut b = vec![0; size];
    s.read_exact(&mut b)?;
    let need = |n: usize| if size < n { Err(bad("short message")) } else { Ok(()) };
    let long = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    let mut reply = |body: &[u8]| -> io::Result<()> {
        let mut m = h.to_vec();
        m[4..8].copy_from_slice(&(1u32 | 4).to_le_bytes());
        m[8..12].copy_from_slice(&(body.len() as u32).to_le_bytes());
        m.extend_from_slice(body);
        s.write_all(&m)
    };
    fn ring(q: &mut [Queue], i: usize) -> io::Result<&mut Queue> { q.get_mut(i & 0xFF).ok_or_else(|| bad("queue")) }
    match request {
        1 => reply(&(F_VERSION_1 | F_PROTOCOL | dev.features()).to_le_bytes()),
        15 => reply(&PROTOCOL_CONFIG.to_le_bytes()),
        2 | 3 | 16 | 18 => Ok(()), // the features it took, the owner, a queue switched on
        5 => {
            need(8)?;
            let n = word(&b, 0) as usize;
            need(8 + n * 32)?;
            if fds.len() < n { return Err(bad("memory without a file")); }
            mem.0.clear();
            for (i, fd) in fds.into_iter().take(n).enumerate() {
                let (at, len, off) = (long(8 + i * 32), long(16 + i * 32), long(32 + i * 32));
                let map = (off + len) as usize;
                let p = unsafe { libc::mmap(std::ptr::null_mut(), map, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd.as_raw_fd(), 0) };
                if p == libc::MAP_FAILED { return Err(Error::last_os_error()); }
                mem.0.push(Region { at, len, base: unsafe { p.cast::<u8>().add(off as usize) }, map: (p, map) });
            }
            Ok(())
        }
        8 => { need(8)?; let n = word(&b, 1); if n == 0 || n > 1024 { return Err(bad("queue size")); } ring(q, word(&b, 0) as usize)?.size = n as u16; Ok(()) }
        9 => { need(40)?; let r = ring(q, word(&b, 0) as usize)?; (r.desc, r.used, r.avail) = (long(8), long(16), long(24)); Ok(()) }
        10 => { need(8)?; ring(q, word(&b, 0) as usize)?.seen = word(&b, 1) as u16; Ok(()) }
        11 => { need(8)?; let i = word(&b, 0); let r = ring(q, i as usize)?; r.kick = None; let mut a = i.to_le_bytes().to_vec(); a.extend_from_slice(&(r.seen as u32).to_le_bytes()); reply(&a) }
        12 | 13 => { need(8)?; let r = ring(q, long(0) as usize)?; let fd = fds.pop(); if request == 12 { r.kick = fd } else { r.call = fd } Ok(()) }
        24 => {
            need(12)?;
            let (at, n) = (word(&b, 0) as usize, word(&b, 1) as usize);
            need(12 + n)?;
            let c = dev.config();
            let mut a = b.clone();
            for (k, v) in a[12..12 + n].iter_mut().enumerate() { *v = c.get(at + k).copied().unwrap_or(0); }
            reply(&a)
        }
        25 => { need(12)?; dev.set_config(word(&b, 0) as usize, &b[12..]); Ok(()) }
        r => Err(bad(&format!("message {r}"))),
    }
}

/// Fills `b`, and returns the descriptors that came with it.
fn receive(s: &UnixStream, b: &mut [u8]) -> io::Result<Vec<OwnedFd>> {
    let (mut fds, mut got) = (vec![], 0);
    while got < b.len() {
        let mut iov = libc::iovec { iov_base: b[got..].as_mut_ptr().cast(), iov_len: b.len() - got };
        let mut space = [0u64; 16];
        let mut m: libc::msghdr = unsafe { std::mem::zeroed() };
        (m.msg_iov, m.msg_iovlen) = (&mut iov, 1);
        (m.msg_control, m.msg_controllen) = (space.as_mut_ptr().cast(), std::mem::size_of_val(&space) as _);
        let n = unsafe { libc::recvmsg(s.as_raw_fd(), &mut m, libc::MSG_CMSG_CLOEXEC) };
        if n < 0 { return Err(Error::last_os_error()); }
        if n == 0 { return Err(Error::new(io::ErrorKind::UnexpectedEof, "the kernel ended")); }
        got += n as usize;
        unsafe {
            let mut c = libc::CMSG_FIRSTHDR(&m);
            while !c.is_null() {
                if (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                    let n = ((*c).cmsg_len as usize - libc::CMSG_LEN(0) as usize) / 4;
                    for i in 0..n { fds.push(OwnedFd::from_raw_fd(std::ptr::read_unaligned(libc::CMSG_DATA(c).cast::<RawFd>().add(i)))); }
                }
                c = libc::CMSG_NXTHDR(&m, c);
            }
        }
    }
    Ok(fds)
}
