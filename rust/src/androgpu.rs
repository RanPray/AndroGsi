//! androgpu: the graphics card of the AndroGsi computer, a virtio GPU with one screen. With virgl the system's OpenGL runs on the
//! phone's GPU; without it the system draws with the CPU. Its finished pictures come into `SCREEN`, which the app shows.
use crate::speed;
use crate::vhost::{Device, Memory};
use crate::virgl::{Iov, Virgl};
use std::collections::HashMap;
use std::io;
use std::sync::Mutex;

/// Whether the card that started last draws with the phone's GPU.
pub static ACCELERATED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Default)]
pub struct Screen {
    pub w: u32,
    pub h: u32,
    /// BGRA.
    pub px: Vec<u8>,
    /// Rows that changed since the last look.
    dirty: Option<(u32, u32)>,
    /// Where the pointer stood in the last picture.
    shown_at: i32,
    /// The pointer: its picture (BGRA, 64 x 64), its place, and whether it is shown.
    pub cursor: Vec<u8>,
    pub cursor_at: (i32, i32),
    pub cursor_new: bool,
}

pub static SCREEN: Mutex<Screen> = Mutex::new(Screen { w: 0, h: 0, px: Vec::new(), dirty: None, shown_at: 0, cursor: Vec::new(), cursor_at: (0, 0), cursor_new: false });

impl Screen {
    pub fn all(&mut self) { self.dirty = Some((0, self.h)); }
    /// The rows that look different since the last call, the pointer drawn in: the first one, and their pixels.
    pub fn changed(&mut self) -> Option<(u32, Vec<u8>)> {
        let rows = self.dirty.take();
        if self.w == 0 || rows.is_none() && !self.cursor_new { return None; }
        let (mut a, mut b) = rows.map_or((i32::MAX, 0), |(a, b)| (a as i32, b as i32));
        if self.cursor_new { for y in [self.shown_at, self.cursor_at.1] { a = a.min(y); b = b.max(y + 64); } }
        (self.cursor_new, self.shown_at) = (false, self.cursor_at.1);
        let (a, b) = (a.clamp(0, self.h as i32), b.clamp(0, self.h as i32));
        if a >= b { return None; }
        let row = self.w as usize * 4;
        let mut px = self.px[a as usize * row..b as usize * row].to_vec();
        for p in px.chunks_exact_mut(4) { p[3] = 255; } // formats without alpha leave anything there
        if self.cursor.len() == 64 * 64 * 4 {
            for y in 0..64 {
                let sy = self.cursor_at.1 + y;
                if sy < a || sy >= b { continue; }
                for x in 0..64 {
                    let sx = self.cursor_at.0 + x;
                    if sx < 0 || sx >= self.w as i32 { continue; }
                    let c = &self.cursor[(y * 64 + x) as usize * 4..][..4];
                    let at = (sy - a) as usize * row + sx as usize * 4;
                    // Its colours are multiplied by its alpha already.
                    for k in 0..3 { px[at + k] = c[k].saturating_add((px[at + k] as u32 * (255 - c[3] as u32) / 255) as u8); }
                }
            }
        }
        Some((a as u32, px))
    }
}

/// `px` only without virgl, which keeps pictures on the GPU; `iov` only with it: where `backing` lies in this process.
/// `red`: red comes first, as Android has it. The screen has blue first.
#[derive(Default)]
struct Resource { w: u32, h: u32, red: bool, px: Vec<u8>, backing: Vec<(u64, u32)>, iov: Box<[Iov]> }

/// The formats R8G8B8A8, R8G8B8X8 and the first as sRGB.
/// TEMPORARY: uploads of nothing but zeros, and how often each command came.
#[cfg(not(target_os = "android"))]
static NOTHING: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
#[cfg(not(target_os = "android"))]
fn count(w: &[u32]) {
    static N: std::sync::Mutex<(u32, [u32; 256])> = std::sync::Mutex::new((0, [0; 256]));
    let mut n = N.lock().unwrap();
    let mut i = 0;
    while i < w.len() { n.1[(w[i] & 255) as usize] += 1; i += (w[i] >> 16) as usize + 1; }
    n.0 += 1;
    if [100, 300, 900, 2700].contains(&n.0) {
        let t: Vec<String> = n.1.iter().enumerate().filter(|(_, c)| **c > 0).map(|(o, c)| format!("{o}:{c}")).collect();
        log::info!("blank: after {} commands, {} uploads of zeros: {}", n.0, NOTHING.load(std::sync::atomic::Ordering::Relaxed), t.join(" "));
    }
}

fn red_first(format: u32) -> bool { matches!(format, 67 | 134 | 104) }

pub struct Gpu {
    w: u32,
    h: u32,
    resources: HashMap<u32, Resource>,
    shown: u32,
    /// The part of it that is on the screen: a picture can be larger.
    part: [u32; 4],
    hz: u32,
    gpu: bool,
    virgl: Option<Virgl>,
}
// Safety: the pointers in `iov` and in virgl are used on the device's thread alone, which `start` runs on.
unsafe impl Send for Gpu {}

impl Drop for Gpu { fn drop(&mut self) { if let Some(v) = &self.virgl { for id in self.resources.keys() { v.free(*id); } } } }

impl Gpu {
    /// `gpu`: whether the ROM may draw with the phone's.
    pub fn new(w: u32, h: u32, hz: u32, gpu: bool) -> Self { *SCREEN.lock().unwrap() = Screen::default(); Gpu { w, h, resources: HashMap::new(), shown: 0, part: [0; 4], hz, gpu, virgl: None } }

    /// The number of the answer, and what follows its header.
    fn command(&mut self, b: &[u8], m: &Memory) -> (u32, Vec<u8>) {
        const OK: (u32, Vec<u8>) = (0x1100, vec![]);
        const PARAMETER: (u32, Vec<u8>) = (0x1205, vec![]);
        const RESOURCE: (u32, Vec<u8>) = (0x1203, vec![]);
        let n = |i: usize| b.get(24 + i * 4..28 + i * 4).map_or(0, |v| u32::from_le_bytes(v.try_into().unwrap()));
        let (x, y, w, h) = (n(0), n(1), n(2), n(3));
        let inside = |r: &Resource| x.checked_add(w).is_some_and(|e| e <= r.w) && y.checked_add(h).is_some_and(|e| e <= r.h);
        match n_type(b) {
            0x100 => {
                let mut a = vec![0; 16 * 24];
                for (i, v) in [0, 0, self.w, self.h, 1].iter().enumerate() { a[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes()); }
                (0x1101, a)
            }
            0x101 => {
                let (w, h) = (n(2), n(3));
                // Formats 1 to 4 are the 32-bit ones Linux uses; others would show wrong colours, not fail.
                if w == 0 || h == 0 || w > 8192 || h > 8192 { return PARAMETER; }
                let mut r = Resource { w, h, red: red_first(n(1)), ..Default::default() };
                // Target 2 is a flat picture, bind 2 something to draw on, flag 1 has the first row on top.
                if let Some(v) = &self.virgl { if !v.create([n(0), 2, n(1), 2, w, h, 1, 1, 0, 0, 1]) { return PARAMETER; } } else { r.px = vec![0; (w * h * 4) as usize]; }
                self.resources.insert(n(0), r);
                OK
            }
            0x102 => {
                if let (Some(_), Some(v)) = (self.resources.remove(&n(0)), &self.virgl) { v.free(n(0)); }
                OK
            }
            0x103 => {
                if n(5) == 0 { self.shown = 0; return OK; }
                let Some(r) = self.resources.get(&n(5)) else { return RESOURCE };
                if !inside(r) || w == 0 || h == 0 { return PARAMETER; }
                (self.shown, self.part) = (n(5), [x, y, w, h]);
                let mut s = SCREEN.lock().unwrap();
                if (s.w, s.h) != (w, h) { (s.w, s.h) = (w, h); s.px = vec![0; (w * h * 4) as usize]; }
                OK
            }
            0x104 => {
                let Some(r) = self.resources.get(&n(4)) else { return RESOURCE };
                if !inside(r) { return PARAMETER; }
                if n(4) != self.shown { return OK; }
                let [px, py, pw, ph] = self.part;
                let (x0, x1, y0, y1) = (x.max(px), (x + w).min(px + pw), y.max(py), (y + h).min(py + ph));
                if x0 >= x1 || y0 >= y1 { return OK; }
                // From the GPU only the part comes that changed; the lock waits until it is here.
                let part = match &self.virgl { Some(v) => match speed::PICTURE.time(|| v.read(n(4), [x0, y0, x1 - x0, y1 - y0])) { Some(p) => p, None => return PARAMETER }, None => vec![] };
                let (all, wide, left, top) = if self.virgl.is_some() { (&part, x1 - x0, x0, y0) } else { (&r.px, r.w, 0, 0) };
                let mut s = SCREEN.lock().unwrap();
                if (s.w, s.h) != (pw, ph) { return OK; }
                for row in y0..y1 {
                    let from = (((row - top) * wide + x0 - left) * 4) as usize..(((row - top) * wide + x1 - left) * 4) as usize;
                    let to = (((row - py) * pw + x0 - px) * 4) as usize;
                    let to = to..to + from.len();
                    s.px[to.clone()].copy_from_slice(&all[from]);
                    if r.red { for p in s.px[to].chunks_exact_mut(4) { p.swap(0, 2); } }
                }
                let (a, b) = (y0 - py, y1 - py);
                s.dirty = Some(s.dirty.map_or((a, b), |(c, d)| (c.min(a), d.max(b))));
                drop(s);
                if let Some(v) = &self.virgl { v.shown(); }
                speed::SHOWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                crate::wake();
                OK
            }
            0x10a => {
                let mut a = [&128u32.to_le_bytes()[..], &[0; 4], &edid(self.w, self.h, self.hz)].concat();
                a.resize(8 + 1024, 0);
                (0x1104, a)
            }
            0x105 => {
                let offset = n(4) as u64 | (n(5) as u64) << 32;
                let Some(r) = self.resources.get_mut(&n(6)) else { return RESOURCE };
                if !inside(r) { return PARAMETER; }
                if let Some(v) = &self.virgl { return if v.transfer(true, n(6), 0, 0, (0, 0), [x, y, 0, w, h, 1], offset) { OK } else { PARAMETER }; }
                for row in 0..h {
                    let at = (((y + row) * r.w + x) * 4) as usize;
                    let len = (w * 4) as usize;
                    if gather(m, &r.backing, offset + row as u64 * r.w as u64 * 4, &mut r.px[at..at + len]).is_err() { return PARAMETER; }
                }
                OK
            }
            0x106 => {
                let Some(r) = self.resources.get_mut(&n(0)) else { return RESOURCE };
                r.backing = b.get(32..).unwrap_or(&[]).chunks_exact(16).take(n(1) as usize)
                    .map(|e| (u64::from_le_bytes(e[..8].try_into().unwrap()), u32::from_le_bytes(e[8..12].try_into().unwrap()))).collect();
                if let Some(v) = &self.virgl {
                    let Some(iov) = r.backing.iter().map(|&(at, len)| Some(Iov { base: m.ptr(at, len as u64).ok()?, len: len as usize })).collect::<Option<Vec<_>>>() else { return PARAMETER };
                    v.detach(n(0));
                    r.iov = iov.into();
                    // Safety: the system's memory stays mapped while its card is there, and `iov` changes only after a detach.
                    if !unsafe { v.attach(n(0), &mut r.iov) } { return PARAMETER; }
                }
                OK
            }
            0x107 => {
                if let Some(r) = self.resources.get_mut(&n(0)) {
                    if let Some(v) = &self.virgl { v.detach(n(0)); }
                    r.backing.clear();
                    r.iov = Box::default();
                }
                OK
            }
            t @ (0x300 | 0x301) => {
                let mut s = SCREEN.lock().unwrap();
                s.cursor_at = (n(1) as i32, n(2) as i32);
                if t == 0x300 {
                    let r = self.resources.get(&n(4)).filter(|r| (r.w, r.h) == (64, 64));
                    s.cursor = match &self.virgl { Some(v) => r.and_then(|_| v.read(n(4), [0, 0, 64, 64])), None => r.map(|r| r.px.clone()) }.unwrap_or_default();
                }
                s.cursor_new = true;
                drop(s);
                crate::wake();
                OK
            }
            t => match &self.virgl {
                Some(_) => self.accelerated(t, b, &n),
                None => { log::info!("androgpu: command {t:#x}"); (0x1200, vec![]) }
            },
        }
    }

    /// The commands of a card with acceleration. The context is a word of the header.
    fn accelerated(&mut self, t: u32, b: &[u8], n: &dyn Fn(usize) -> u32) -> (u32, Vec<u8>) {
        const OK: (u32, Vec<u8>) = (0x1100, vec![]);
        const PARAMETER: (u32, Vec<u8>) = (0x1205, vec![]);
        let v = self.virgl.as_ref().unwrap();
        let context = b.get(16..20).map_or(0, |c| u32::from_le_bytes(c.try_into().unwrap()));
        let done = |ok| if ok { OK } else {
            // A drawing that went wrong fails with every command after it: the first ones say enough.
            static FAILED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if FAILED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 20 { log::warn!("androgpu: command {t:#x} failed"); }
            PARAMETER
        };
        match t {
            0x108 => {
                let set = n(0) + 1; // the first is OpenGL's old set, the second its new one
                let (version, size) = v.abilities(set);
                (0x1102, [set, version, size, 0].iter().flat_map(|v| v.to_le_bytes()).collect())
            }
            0x109 => {
                let f = v.fill(n(0), n(1));
                // TEMPORARY: why some starts show no pictures.
                #[cfg(not(target_os = "android"))]
                log::info!("blank: set {} version {}, {} bytes, sum {:x}: {}", n(0), n(1), f.len(), f.iter().fold(0u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3)), f.chunks(4).map(|c| c.iter().rev().map(|b| format!("{b:02x}")).collect::<String>()).collect::<Vec<_>>().join(" "));
                (0x1103, f)
            }
            0x200 | 0x201 => done(v.context(context, t == 0x200)),
            0x202 | 0x203 => { v.link(context, n(0), t == 0x202); OK }
            0x204 => {
                if self.resources.contains_key(&n(0)) || !v.create(std::array::from_fn(n)) { return done(false); }
                self.resources.insert(n(0), Resource { w: n(4), h: n(5), red: red_first(n(2)), ..Default::default() });
                OK
            }
            #[cfg(not(target_os = "android"))]
            0x205 if { let r = self.resources.get(&n(8)); NOTHING.fetch_add(r.is_some_and(|r| !r.iov.is_empty() && r.iov.iter().all(|i| unsafe { std::slice::from_raw_parts(i.base, i.len) }.iter().all(|b| *b == 0))) as u32, std::sync::atomic::Ordering::Relaxed); false } => OK,
            0x205 | 0x206 => done(self.resources.contains_key(&n(8)) && speed::SEND.time(|| v.transfer(t == 0x205, n(8), context, n(9), (n(10), n(11)), std::array::from_fn(n), n(6) as u64 | (n(7) as u64) << 32))),
            0x207 => {
                let mut words: Vec<u32> = b.get(32..32 + n(0) as usize).unwrap_or(&[]).chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
                #[cfg(not(target_os = "android"))]
                count(&words);
                let ok = speed::DRAW.time(|| v.submit(context, &mut words));
                #[cfg(not(target_os = "android"))]
                v.errors(context);
                done(ok)
            }
            t => { log::info!("androgpu: command {t:#x}"); (0x1200, vec![]) }
        }
    }
}

/// What a monitor says of itself (EDID 1.4). Linux takes 60 pictures a second from a card without one, so only another rate needs it.
fn edid(w: u32, h: u32, hz: u32) -> [u8; 128] {
    let mut e = [0; 128];
    // Letters AGS, 2026, digital with 8 bits a colour, the colours of sRGB, no standard modes.
    e[..20].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0, 0x04, 0xF3, 1, 0, 0, 0, 0, 0, 1, 36, 1, 4]);
    e[20..35].copy_from_slice(&[0xA0, 7, 15, 120, 6, 0xEE, 0x91, 0xA3, 0x54, 0x4C, 0x99, 0x26, 0x0F, 0x50, 0x54]);
    e[38..54].fill(1);
    let (across, down) = (80, 40); // the pauses beside and between pictures
    let clock = ((w + across) as u64 * (h + down) as u64 * hz as u64 / 10_000) as u16;
    let high = |a: u32, b: u32| ((a >> 8) << 4 | b >> 8) as u8;
    e[54..56].copy_from_slice(&clock.to_le_bytes());
    e[56..72].copy_from_slice(&[w as u8, across as u8, high(w, across), h as u8, down as u8, high(h, down), 8, 32, 3 << 4 | 5, 0, 70, 155, 0, 0, 0, 0x1E]);
    for d in [72, 90, 108] { e[d + 3] = 0x10; }
    e[127] = e.iter().fold(0u8, |s, b| s.wrapping_sub(*b));
    e
}

fn n_type(b: &[u8]) -> u32 { b.get(..4).map_or(0, |v| u32::from_le_bytes(v.try_into().unwrap())) }

/// Reads `out` from `at` in memory that lies in pieces.
fn gather(m: &Memory, pieces: &[(u64, u32)], mut at: u64, mut out: &mut [u8]) -> io::Result<()> {
    for &(start, len) in pieces {
        if out.is_empty() { return Ok(()); }
        if at >= len as u64 { at -= len as u64; continue; }
        let n = out.len().min((len as u64 - at) as usize);
        let (now, rest) = out.split_at_mut(n);
        m.read(start + at, now)?;
        (out, at) = (rest, 0);
    }
    if out.is_empty() { Ok(()) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
}

impl Device for Gpu {
    fn start(&mut self) { if self.gpu { self.virgl = Virgl::start(); } ACCELERATED.store(self.virgl.is_some(), std::sync::atomic::Ordering::SeqCst); }
    fn queues(&self) -> usize { 2 }
    fn features(&self) -> u64 { self.virgl.is_some() as u64 | ((self.hz != 60) as u64) << 1 }
    fn config(&self) -> Vec<u8> { [0u32, 0, 1, if self.virgl.is_some() { 2 } else { 0 }, 0].iter().flat_map(|v| v.to_le_bytes()).collect() }
    fn handle(&mut self, _queue: usize, b: &[u8], m: &Memory) -> io::Result<Option<Vec<u8>>> {
        let (code, body) = self.command(b, m);
        let mut a = vec![0; 24];
        a[..4].copy_from_slice(&code.to_le_bytes());
        // A fenced command is answered with its fence: by now it is done.
        if b.len() >= 24 && b[4] & 1 != 0 { a[4] = 1; a[8..20].copy_from_slice(&b[8..20]); }
        a.extend_from_slice(&body);
        Ok(Some(a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn part_of_a_picture() {
        let c = |t: u32, n: &[u32]| { let mut b = vec![0u8; 24]; b[..4].copy_from_slice(&t.to_le_bytes()); b.extend(n.iter().flat_map(|v| v.to_le_bytes())); b };
        let (mut g, m) = (Gpu::new(8, 4, 60, false), Memory::default());
        assert_eq!(g.command(&c(0x101, &[7, 1, 8, 6]), &m).0, 0x1100);
        g.resources.get_mut(&7).unwrap().px = (0..8 * 6 * 4).map(|i| (i / 32) as u8).collect(); // each row its number
        assert_eq!(g.command(&c(0x103, &[0, 1, 8, 4, 0, 7]), &m).0, 0x1100);
        assert_eq!(g.command(&c(0x104, &[0, 0, 8, 6, 7]), &m).0, 0x1100);
        let s = SCREEN.lock().unwrap();
        assert_eq!((s.w, s.h, s.px[0], s.px[3 * 32], s.dirty), (8, 4, 1, 4, Some((0, 4))));
        drop(s);
        // Android's order, red first.
        assert_eq!(g.command(&c(0x101, &[8, 67, 8, 4]), &m).0, 0x1100);
        g.resources.get_mut(&8).unwrap().px = [1, 2, 3, 4].repeat(8 * 4);
        g.command(&c(0x103, &[0, 0, 8, 4, 0, 8]), &m);
        g.command(&c(0x104, &[0, 0, 8, 4, 8]), &m);
        assert_eq!(SCREEN.lock().unwrap().px[..4], [3, 2, 1, 4]);
        assert_eq!(g.command(&c(0x103, &[0, 0, 9, 4, 0, 7]), &m).0, 0x1205);
    }
    #[test]
    fn a_monitor_of_90_hz() {
        let e = edid(1088, 2416, 90);
        assert_eq!((e.iter().fold(0u8, |s, b| s.wrapping_add(*b)), e[56] as u32 | (e[58] as u32 >> 4) << 8, e[59] as u32 | (e[61] as u32 >> 4) << 8), (0, 1088, 2416));
        assert_eq!(u16::from_le_bytes([e[54], e[55]]) as u32 * 10_000 / (1168 * 2456), 89); // rounded down
    }
    #[test]
    fn pointer_over_the_edge() {
        let mut s = Screen { w: 80, h: 70, px: vec![100; 80 * 70 * 4], dirty: Some((0, 1)), cursor: vec![255; 64 * 64 * 4], cursor_at: (40, 30), cursor_new: true, ..Default::default() };
        let (a, px) = s.changed().unwrap();
        assert_eq!((a, px.len()), (0, 70 * 80 * 4));
        assert_eq!((px[(29 * 80 + 79) * 4], px[(30 * 80 + 79) * 4], px[(30 * 80 + 39) * 4]), (100, 255, 100));
        assert!(s.changed().is_none());
        (s.cursor_at, s.cursor_new) = ((-10, 68), true);
        assert_eq!(s.changed().unwrap().0, 30); // where it was is drawn anew too
    }
}
