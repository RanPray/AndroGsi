//! How fast the ROM runs, measured while it does: a line every 10 seconds in the app's log, which Share the log takes along.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// How often something was done, and the microseconds it took.
pub struct Count(AtomicU64, AtomicU64);
impl Count {
    const fn new() -> Self { Count(AtomicU64::new(0), AtomicU64::new(0)) }
    pub fn time<T>(&self, f: impl FnOnce() -> T) -> T {
        let began = Instant::now();
        let r = f();
        self.0.fetch_add(1, Relaxed);
        self.1.fetch_add(began.elapsed().as_micros() as u64, Relaxed);
        r
    }
    fn take(&self) -> (u64, f64) { (self.0.swap(0, Relaxed), self.1.swap(0, Relaxed) as f64 / 1000.) }
}
/// The ROM's drawing commands on the phone's GPU, what it sends there, and its pictures on their way back.
pub static DRAW: Count = Count::new();
pub static SEND: Count = Count::new();
pub static PICTURE: Count = Count::new();
/// The app's own part: pictures handed to its window.
pub static WINDOW: Count = Count::new();

/// Processor time so far, in ticks: the parent, id and time of a line of /proc/*/stat, with that of its ended children.
fn ticks(stat: &str) -> Option<(i32, i32, u64)> {
    // The name between the brackets may hold anything.
    let id = stat.split(' ').next()?.parse().ok()?;
    let f: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    Some((f.get(1)?.parse().ok()?, id, f.get(11..15)?.iter().filter_map(|v| v.parse::<u64>().ok()).sum()))
}

/// The app, the ROM's kernel, and the ROM's programs.
fn processors(kernel: i32) -> [u64; 3] {
    let mut t = [0; 3];
    let me = std::process::id() as i32;
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        if !e.file_name().as_encoded_bytes()[0].is_ascii_digit() { continue; }
        let Some((parent, id, n)) = std::fs::read_to_string(e.path().join("stat")).ok().and_then(|s| ticks(&s)) else { continue };
        if id == me { t[0] += n } else if id == kernel { t[1] += n } else if parent == kernel { t[2] += n }
    }
    t
}

/// How fast each processor goes now, in MHz: a phone holds them back when it is hot, or when it sees little work.
fn clocks() -> String {
    let mhz = |i: usize| std::fs::read_to_string(format!("/sys/devices/system/cpu/cpu{i}/cpufreq/scaling_cur_freq")).ok()?.trim().parse::<u32>().ok().map(|f| f / 1000);
    (0..).map_while(mhz).map(|f| f.to_string()).collect::<Vec<_>>().join(" ")
}

/// A line for the time since the one before.
pub struct Speed { kernel: i32, at: Instant, before: [u64; 3] }
impl Speed {
    pub fn new(kernel: i32) -> Self { for c in [&DRAW, &SEND, &PICTURE, &WINDOW] { c.take(); } Speed { kernel, at: Instant::now(), before: processors(kernel) } }
    pub fn line(&mut self) -> Option<String> {
        let s = self.at.elapsed().as_secs_f64();
        if s < 10. { return None; }
        let now = processors(self.kernel);
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
        let [app, kernel, programs] = std::array::from_fn(|i| now[i].saturating_sub(self.before[i]) as f64 * 100. / hz / s);
        (self.at, self.before) = (Instant::now(), now);
        let [draw, send, picture, window] = [&DRAW, &SEND, &PICTURE, &WINDOW].map(Count::take);
        let each = |(n, ms): (u64, f64)| ms / n.max(1) as f64;
        Some(format!("speed: {:.1} pictures/s, drawing {} commands {:.0} ms, sending {:.0} ms, reading back {:.1} ms each, window {:.1}/s {:.1} ms each; CPU: app {app:.0}%, kernel {kernel:.0}%, programs {programs:.0}%; MHz: {}",
            picture.0 as f64 / s, draw.0, draw.1, send.1, each(picture), window.0 as f64 / s, each(window), clocks()))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_line_of_proc() {
        assert_eq!(super::ticks("12 (a) b c) S 1 7 7 0 -1 0 0 0 0 0 10 20 3 4 20 0 5"), Some((1, 12, 37)));
        assert!(super::processors(-1)[0] < u64::MAX);
    }
}
