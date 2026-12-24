//! andronet: the network card of the AndroGsi computer, and the router behind it. The system gets the address 10.0.2.15 by DHCP;
//! its connections end here and go on as ordinary connections of the app, so no VPN and no root are needed. IPv4, TCP and UDP.
use crate::vhost::{Device, Memory};
use smoltcp::iface::{Config, Interface, SocketHandle, SocketSet};
use smoltcp::phy::{self, DeviceCapabilities, Medium};
use smoltcp::socket::tcp;
use smoltcp::time::Instant;
use smoltcp::wire::{EthernetAddress, IpAddress, IpCidr, IpListenEndpoint, Ipv4Address};
use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpStream, UdpSocket};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::{Arc, Mutex};

const MAC: [u8; 6] = [0x02, 0, 0, 0, 0, 0x15];
const ROUTER_MAC: [u8; 6] = [0x02, 0, 0, 0, 0, 0x02];
const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 2);
const PC: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 15);
const MTU: usize = 1500;

struct Line { frames: Mutex<VecDeque<Vec<u8>>>, wake: OwnedFd }
impl Line {
    fn new() -> io::Result<Arc<Line>> {
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 { return Err(io::Error::last_os_error()); }
        Ok(Arc::new(Line { frames: Mutex::default(), wake: unsafe { OwnedFd::from_raw_fd(fd) } }))
    }
    fn put(&self, f: Vec<u8>) {
        let mut q = self.frames.lock().unwrap();
        // A full line loses frames, as a real one does; TCP sends them again.
        if q.len() < 512 { q.push_back(f); }
        unsafe { libc::write(self.wake.as_raw_fd(), 1u64.to_ne_bytes().as_ptr().cast(), 8); }
    }
    fn take(&self) -> Option<Vec<u8>> { self.frames.lock().unwrap().pop_front() }
    fn calm(&self) { let mut n = [0u8; 8]; unsafe { libc::read(self.wake.as_raw_fd(), n.as_mut_ptr().cast(), 8); } }
}

/// The card: frames to and from the router's thread, which ends with it.
pub struct Card { to_pc: Arc<Line>, to_router: Arc<Line> }
impl Card {
    pub fn new() -> io::Result<Card> {
        let c = Card { to_pc: Line::new()?, to_router: Line::new()? };
        let (a, b) = (c.to_pc.clone(), c.to_router.clone());
        std::thread::Builder::new().name("andronet".into()).spawn(move || Router::new(a, b).run())?;
        Ok(c)
    }
}
impl Drop for Card { fn drop(&mut self) { self.to_router.put(vec![]); } }

impl Device for Card {
    fn queues(&self) -> usize { 2 }
    fn features(&self) -> u64 { 1 << 5 } // the address is in the configuration
    fn config(&self) -> Vec<u8> { MAC.to_vec() }
    // Queue 0 has buffers for frames that come in; 1 brings those that go out, each behind a header of 12 bytes.
    fn handle(&mut self, queue: usize, b: &[u8], _m: &Memory) -> io::Result<Option<Vec<u8>>> {
        if queue == 0 { return Ok(None); }
        if b.len() > 12 + 14 { self.to_router.put(b[12..].to_vec()); }
        Ok(Some(vec![]))
    }
    fn wake(&self) -> Option<RawFd> { Some(self.to_pc.wake.as_raw_fd()) }
    fn offer(&mut self) -> Option<Vec<u8>> {
        self.to_pc.calm();
        let f = self.to_pc.take()?;
        let mut b = vec![0; 12];
        b[10] = 1; // one buffer
        b.extend_from_slice(&f);
        Some(b)
    }
}

/// The router's end of the cable, for smoltcp.
struct End { inbox: VecDeque<Vec<u8>>, out: Arc<Line> }
struct Rx(Vec<u8>);
struct Tx<'a>(&'a Line);
impl phy::RxToken for Rx { fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R { f(&self.0) } }
impl phy::TxToken for Tx<'_> { fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, n: usize, f: F) -> R { let mut b = vec![0; n]; let r = f(&mut b); self.0.put(b); r } }
impl phy::Device for End {
    type RxToken<'a> = Rx;
    type TxToken<'a> = Tx<'a>;
    fn receive(&mut self, _: Instant) -> Option<(Rx, Tx<'_>)> { self.inbox.pop_front().map(|f| (Rx(f), Tx(&self.out))) }
    fn transmit(&mut self, _: Instant) -> Option<Tx<'_>> { (self.out.frames.lock().unwrap().len() < 400).then_some(Tx(&self.out)) }
    fn capabilities(&self) -> DeviceCapabilities { let mut c = DeviceCapabilities::default(); c.medium = Medium::Ethernet; c.max_transmission_unit = MTU + 14; c }
}

struct Flow { host: TcpStream, connected: bool, over: bool, shut: bool }
struct Talk { host: UdpSocket, from: u16, to: SocketAddrV4, last: std::time::Instant }

struct Router {
    end: End,
    from_pc: Arc<Line>,
    face: Interface,
    sockets: SocketSet<'static>,
    flows: HashMap<SocketHandle, Flow>,
    /// Connections by the system's port and where they go.
    known: HashMap<(u16, SocketAddrV4), SocketHandle>,
    talks: Vec<Talk>,
    began: std::time::Instant,
}

impl Router {
    fn new(to_pc: Arc<Line>, from_pc: Arc<Line>) -> Router {
        let mut end = End { inbox: VecDeque::new(), out: to_pc };
        let mut face = Interface::new(Config::new(EthernetAddress(ROUTER_MAC).into()), &mut end, Instant::ZERO);
        face.update_ip_addrs(|a| { let _ = a.push(IpCidr::new(IpAddress::Ipv4(Ipv4Address::from(ROUTER.octets())), 24)); });
        // Every address is answered here, as if the whole internet were this router.
        face.set_any_ip(true);
        let _ = face.routes_mut().add_default_ipv4_route(Ipv4Address::from(ROUTER.octets()));
        Router { end, from_pc, face, sockets: SocketSet::new(vec![]), flows: HashMap::new(), known: HashMap::new(), talks: vec![], began: std::time::Instant::now() }
    }

    fn run(mut self) {
        loop {
            self.from_pc.calm();
            while let Some(f) = self.from_pc.take() {
                if f.is_empty() { return; }
                if self.look(&f) { self.end.inbox.push_back(f); }
            }
            let now = Instant::from_micros(self.began.elapsed().as_micros() as i64);
            self.face.poll(now, &mut self.end, &mut self.sockets);
            self.pump();
            self.face.poll(now, &mut self.end, &mut self.sockets);
            self.hear();
            self.wait(now);
        }
    }

    /// Reads a frame of the system. True when smoltcp should have it: all but UDP.
    fn look(&mut self, f: &[u8]) -> bool {
        if f.len() < 34 || f[12..14] != [8, 0] { return true; }
        let ip = &f[14..];
        let (head, total) = ((ip[0] & 15) as usize * 4, u16::from_be_bytes([ip[2], ip[3]]) as usize);
        if head < 20 || total > ip.len() || total < head + 8 { return true; }
        let (body, dst) = (&ip[head..total], Ipv4Addr::new(ip[16], ip[17], ip[18], ip[19]));
        let (from, port) = (u16::from_be_bytes([body[0], body[1]]), u16::from_be_bytes([body[2], body[3]]));
        let to = SocketAddrV4::new(dst, port);
        match ip[9] {
            6 if body.len() >= 20 => {
                let (syn, ack) = (body[13] & 2 != 0, body[13] & 16 != 0);
                if syn && !ack && dst != PC && !self.known.contains_key(&(from, to)) { if let Err(e) = self.open(from, to) { log::info!("andronet: {to}: {e}"); } }
                true
            }
            17 => { if port == 67 { self.dhcp(&body[8..]); } else if !dst.is_broadcast() && !dst.is_multicast() && dst != Ipv4Addr::new(10, 0, 2, 255) { self.tell(from, to, &body[8..]); } false }
            _ => true,
        }
    }

    fn open(&mut self, from: u16, to: SocketAddrV4) -> io::Result<()> {
        if self.flows.len() >= 512 { return Err(io::Error::other("too many connections")); }
        let host = if *to.ip() == ROUTER && to.port() == crate::apk::PORT { crate::apk::answer()? } else { connect(outside(to))? };
        let buffer = || tcp::SocketBuffer::new(vec![0; 256 << 10]);
        let mut s = tcp::Socket::new(buffer(), buffer());
        s.set_nagle_enabled(false);
        s.set_ack_delay(None);
        s.listen(IpListenEndpoint { addr: Some(IpAddress::Ipv4(Ipv4Address::from(to.ip().octets()))), port: to.port() }).map_err(|e| io::Error::other(e.to_string()))?;
        let h = self.sockets.add(s);
        self.flows.insert(h, Flow { host, connected: false, over: false, shut: false });
        self.known.insert((from, to), h);
        Ok(())
    }

    /// Moves bytes between the system's connections and the phone's.
    fn pump(&mut self) {
        let mut b = vec![0; 64 << 10];
        let mut gone = vec![];
        for (h, f) in &mut self.flows {
            let s = self.sockets.get_mut::<tcp::Socket>(*h);
            if s.state() == tcp::State::Closed || s.state() == tcp::State::TimeWait { gone.push(*h); continue; }
            if !f.connected {
                match f.host.take_error() { Ok(None) => {} _ => { s.abort(); continue; } }
                if f.host.peer_addr().is_err() { continue; }
                f.connected = true;
            }
            while s.can_recv() {
                match s.recv(|d| match f.host.write(d) { Ok(n) => (n, Ok(n)), Err(e) => (0, Err(e)) }) {
                    Ok(Ok(n)) if n > 0 => {}
                    Ok(Err(e)) if e.kind() != io::ErrorKind::WouldBlock => { s.abort(); break; }
                    _ => break,
                }
            }
            // The system has said all it has to say.
            if !f.shut && !s.may_recv() && !matches!(s.state(), tcp::State::Listen | tcp::State::SynReceived) { f.shut = true; let _ = f.host.shutdown(Shutdown::Write); }
            while !f.over && s.can_send() {
                let room = (s.send_capacity() - s.send_queue()).min(b.len());
                match f.host.read(&mut b[..room]) {
                    Ok(0) => { f.over = true; s.close(); }
                    Ok(n) => { let _ = s.send_slice(&b[..n]); }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(_) => { s.abort(); break; }
                }
            }
        }
        for h in gone { self.sockets.remove(h); self.flows.remove(&h); self.known.retain(|_, v| *v != h); }
    }

    fn tell(&mut self, from: u16, to: SocketAddrV4, data: &[u8]) {
        let i = match self.talks.iter().position(|t| t.from == from && t.to == to) {
            Some(i) => i,
            None => {
                let Ok(host) = UdpSocket::bind("0.0.0.0:0") else { return };
                // DNS goes to the server the phone uses.
                let real = if *to.ip() == ROUTER && to.port() == 53 { SocketAddrV4::new(dns(), 53) } else { outside(to) };
                if host.set_nonblocking(true).is_err() || host.connect(real).is_err() { return; }
                if self.talks.len() >= 256 { self.talks.remove(0); }
                self.talks.push(Talk { host, from, to, last: std::time::Instant::now() });
                self.talks.len() - 1
            }
        };
        self.talks[i].last = std::time::Instant::now();
        let _ = self.talks[i].host.send(data);
    }

    /// Answers that came for UDP.
    fn hear(&mut self) {
        let mut b = [0; 1472];
        for t in &mut self.talks {
            while let Ok(n) = t.host.recv(&mut b) { t.last = std::time::Instant::now(); self.end.out.put(udp(*t.to.ip(), PC, t.to.port(), t.from, &b[..n], MAC)); }
        }
        self.talks.retain(|t| t.last.elapsed().as_secs() < 120);
    }

    fn wait(&mut self, now: Instant) {
        let mut p = vec![libc::pollfd { fd: self.from_pc.wake.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
        for (h, f) in &self.flows {
            let s = self.sockets.get::<tcp::Socket>(*h);
            let mut events = 0;
            if f.connected && !f.over && s.can_send() { events |= libc::POLLIN; }
            if !f.connected || s.can_recv() { events |= libc::POLLOUT; }
            if events != 0 { p.push(libc::pollfd { fd: f.host.as_raw_fd(), events, revents: 0 }); }
        }
        p.extend(self.talks.iter().map(|t| libc::pollfd { fd: t.host.as_raw_fd(), events: libc::POLLIN, revents: 0 }));
        let ms = self.face.poll_delay(now, &self.sockets).map_or(5000, |d| d.total_millis().min(5000)) as i32;
        unsafe { libc::poll(p.as_mut_ptr(), p.len() as _, ms); }
    }

    /// The one lease there is: the address, the router, and the router again for names.
    fn dhcp(&mut self, d: &[u8]) {
        if d.len() < 241 || d[0] != 1 || d[236..240] != [99, 130, 83, 99] { return; }
        let (mut i, mut kind) = (240, 0);
        while i + 2 < d.len() && d[i] != 255 { if d[i] == 0 { i += 1; continue; } if d[i] == 53 { kind = d[i + 2]; } i += 2 + d[i + 1] as usize; }
        let answer = match kind { 1 => 2, 3 => 5, _ => return };
        let mut a = vec![0; 240];
        a[..4].copy_from_slice(&[2, 1, 6, 0]);
        a[4..8].copy_from_slice(&d[4..8]); // the number of the talk
        a[10..12].copy_from_slice(&d[10..12]);
        a[16..20].copy_from_slice(&PC.octets());
        a[20..24].copy_from_slice(&ROUTER.octets());
        a[28..44].copy_from_slice(&d[28..44]); // whose address it is
        a[236..240].copy_from_slice(&[99, 130, 83, 99]);
        a.extend_from_slice(&[53, 1, answer]);
        for (k, v) in [(54, ROUTER.octets()), (51, 86400u32.to_be_bytes()), (1, [255, 255, 255, 0]), (3, ROUTER.octets()), (6, ROUTER.octets())] { a.extend_from_slice(&[k, 4]); a.extend_from_slice(&v); }
        a.push(255);
        self.end.out.put(udp(ROUTER, Ipv4Addr::BROADCAST, 67, 68, &a, [0xFF; 6]));
    }
}

/// Where an address leads: the router's own, in a test on a computer, to that computer.
fn outside(to: SocketAddrV4) -> SocketAddrV4 { if cfg!(not(target_os = "android")) && *to.ip() == ROUTER { SocketAddrV4::new(Ipv4Addr::LOCALHOST, to.port()) } else { to } }

fn dns() -> Ipv4Addr {
    #[cfg(target_os = "android")]
    let t = crate::android::dns();
    #[cfg(not(target_os = "android"))]
    let t = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    t.split_whitespace().find_map(|w| w.parse().ok()).unwrap_or(Ipv4Addr::new(1, 1, 1, 1))
}

/// Begins a connection without waiting for it.
fn connect(to: SocketAddrV4) -> io::Result<TcpStream> {
    unsafe {
        let fd = libc::socket(libc::AF_INET, libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC, 0);
        if fd < 0 { return Err(io::Error::last_os_error()); }
        let s = TcpStream::from_raw_fd(fd);
        let mut a: libc::sockaddr_in = std::mem::zeroed();
        (a.sin_family, a.sin_port, a.sin_addr.s_addr) = (libc::AF_INET as _, to.port().to_be(), u32::from_ne_bytes(to.ip().octets()));
        if libc::connect(fd, (&raw const a).cast(), std::mem::size_of_val(&a) as _) != 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() != Some(libc::EINPROGRESS) { return Err(e); }
        }
        let _ = s.set_nodelay(true);
        Ok(s)
    }
}

/// A frame with a UDP packet in it.
fn udp(src: Ipv4Addr, dst: Ipv4Addr, from: u16, to: u16, data: &[u8], mac: [u8; 6]) -> Vec<u8> {
    let mut f = Vec::with_capacity(42 + data.len());
    f.extend_from_slice(&mac);
    f.extend_from_slice(&ROUTER_MAC);
    f.extend_from_slice(&[8, 0, 0x45, 0]);
    f.extend_from_slice(&(28 + data.len() as u16).to_be_bytes());
    f.extend_from_slice(&[0, 0, 0x40, 0, 64, 17, 0, 0]);
    f.extend_from_slice(&src.octets());
    f.extend_from_slice(&dst.octets());
    let sum = f[14..34].chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]]) as u32).sum::<u32>();
    let sum = !((sum & 0xFFFF) + (sum >> 16)) as u16;
    f[24..26].copy_from_slice(&sum.to_be_bytes());
    for v in [from, to, 8 + data.len() as u16, 0] { f.extend_from_slice(&v.to_be_bytes()); } // no sum of its own: IPv4 allows that
    f.extend_from_slice(data);
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lease() {
        let mut d = vec![0; 240];
        d[0] = 1;
        d[4..8].copy_from_slice(&[1, 2, 3, 4]);
        d[236..240].copy_from_slice(&[99, 130, 83, 99]);
        d.extend_from_slice(&[0, 53, 1, 3, 255, 0]);
        let c = Card::new().unwrap();
        let mut b = vec![0; 12];
        b.extend(udp(Ipv4Addr::UNSPECIFIED, Ipv4Addr::BROADCAST, 68, 67, &d, [0xFF; 6]));
        let mut c = c;
        c.handle(1, &b, &Memory::default()).unwrap();
        let f = (0..100).find_map(|_| { std::thread::sleep(std::time::Duration::from_millis(10)); c.offer() }).expect("no answer");
        let a = &f[12 + 42..];
        assert_eq!((&a[4..8], &a[16..20], a[242]), (&[1u8, 2, 3, 4][..], &[10u8, 0, 2, 15][..], 5));
        let head: u32 = f[26..46].chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]]) as u32).sum();
        assert_eq!((head & 0xFFFF) + (head >> 16), 0xFFFF);
    }
}
