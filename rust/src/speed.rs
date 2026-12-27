//! How fast the ROM runs, measured while it does: a line every 10 seconds in the app's log, which Share the log takes along.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::{Relaxed, SeqCst}};
use std::sync::Mutex;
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

/// The ROM's pictures that reached its screen, for the line over it.
pub static SHOWN: AtomicU32 = AtomicU32::new(0);
pub static LINE: Mutex<String> = Mutex::new(String::new());
/// Called once a second while a ROM runs.
pub fn tell() {
    static BEFORE: Mutex<Option<Instant>> = Mutex::new(None);
    let n = SHOWN.swap(0, Relaxed);
    let s = BEFORE.lock().unwrap().replace(Instant::now()).map_or(1., |t| t.elapsed().as_secs_f32());
    if crate::settings::get("fps").is_none() { return; }
    // "virgl (Adreno (TM) 825)" is the phone's own.
    let by = crate::machine::renderer().unwrap_or_default();
    let by = by.strip_prefix("virgl (").map_or("CPU".into(), short);
    *LINE.lock().unwrap() = meter(n, s, &by);
    crate::wake();
}
/// "zink Vulkan 1.4(Turnip Adreno (TM) 825 (MESA_TURNIP))" is Mesa's word for its own driver on the same GPU.
pub fn short(gpu: &str) -> String {
    let g = gpu.replace(" (TM)", "");
    match g.find("Turnip ") { Some(i) => g[i..].split(" (").next().unwrap_or("Turnip").trim_end_matches(')').into(), None => g.trim_end_matches(')').into() }
}
/// That line for `n` pictures in `s` seconds. The ROM draws only what changes: a still screen has no rate. As Androi's.
pub fn meter(n: u32, s: f32, driver: &str) -> String {
    if n == 0 { format!("{} · {driver}", crate::tr!("Still")) } else { format!("{} FPS · {driver}", (n as f32 / s).round()) }
}

/// Processor time so far, in ticks: the parent, id and time of a line of /proc/*/stat, with that of its ended children.
fn ticks(stat: &str) -> Option<(i32, i32, u64)> {
    // The name between the brackets may hold anything.
    let id = stat.split(' ').next()?.parse().ok()?;
    let f: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    Some((f.get(1)?.parse().ok()?, id, f.get(11..15)?.iter().filter_map(|v| v.parse::<u64>().ok()).sum()))
}

/// The ROM's kernel and its programs.
pub fn programs(kernel: i32) -> Vec<i32> {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().filter(|e| e.file_name().as_encoded_bytes()[0].is_ascii_digit())
        .filter_map(|e| ticks(&std::fs::read_to_string(e.path().join("stat")).ok()?)).filter(|(parent, id, _)| *id == kernel || *parent == kernel).map(|t| t.1).collect()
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

/// What the phone itself takes for the parts of one system call in the ROM: a signal to the program, and two turns between it and the
/// kernel (arch/um/os-Linux/skas/process.c). Beside the ROM's own "costs:" it tells which part is worth work. About 50 ms.
pub fn phone() -> String {
    fn each(times: u32, mut f: impl FnMut()) -> f64 { let began = Instant::now(); for _ in 0..times { f(); } began.elapsed().as_secs_f64() * 1e6 / times as f64 }
    fn pin(cpu: usize) { unsafe { let mut set: libc::cpu_set_t = std::mem::zeroed(); libc::CPU_SET(cpu, &mut set); libc::sched_setaffinity(0, size_of_val(&set), &set); } }
    static TURN: AtomicU32 = AtomicU32::new(0);
    fn turn(mine: u32) {
        let futex = |op: i32, v: u32| unsafe { libc::syscall(libc::SYS_futex, TURN.as_ptr(), op, v, std::ptr::null::<libc::timespec>()); };
        while TURN.load(SeqCst) != mine { futex(libc::FUTEX_WAIT, 1 - mine); }
        TURN.store(1 - mine, SeqCst);
        futex(libc::FUTEX_WAKE, 1);
    }
    extern "C" fn nothing(_: i32) {}
    let turns = |a, b| {
        TURN.store(0, SeqCst);
        std::thread::scope(|s| { s.spawn(move || { pin(b); for _ in 0..1000 { turn(1); } }); s.spawn(move || { pin(a); each(1000, || turn(0)) }).join().unwrap_or(0.) })
    };
    let allowed: Vec<usize> = unsafe { let mut set: libc::cpu_set_t = std::mem::zeroed(); libc::sched_getaffinity(0, size_of_val(&set), &mut set); (0..64).filter(|&i| libc::CPU_ISSET(i, &set)).collect() };
    let (first, last) = (allowed.first().copied().unwrap_or(0), allowed.last().copied().unwrap_or(0));
    let call = each(5000, || unsafe { libc::syscall(libc::SYS_getppid); });
    let signal = unsafe {
        let before = libc::signal(libc::SIGURG, nothing as extern "C" fn(i32) as libc::sighandler_t);
        let t = each(2000, || { libc::raise(libc::SIGURG); });
        libc::signal(libc::SIGURG, before);
        t
    };
    format!("costs of the phone: a system call {call:.2} us, a signal {signal:.1} us, there and back on CPU {first} {:.1} us, on CPU {last} {:.1} us, between them {:.1} us; CPUs {allowed:?}", turns(first, first), turns(last, last), turns(first, last))
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_of_a_gpu() {
        for (long, short) in [("Adreno (TM) 825)", "Adreno 825"), ("zink Vulkan 1.4(Turnip Adreno (TM) 825 (MESA_TURNIP)))", "Turnip Adreno 825"), ("Mali-G720-Immortalis MC12)", "Mali-G720-Immortalis MC12")] { assert_eq!(super::short(long), short); }
    }
    #[test]
    fn the_phones_costs() { let t = super::phone(); assert!(t.contains("CPUs [") && !t.contains("NaN"), "{t}"); println!("{t}"); }
    #[test]
    fn a_line_of_proc() {
        assert_eq!(super::ticks("12 (a) b c) S 1 7 7 0 -1 0 0 0 0 0 10 20 3 4 20 0 5"), Some((1, 12, 37)));
        assert!(super::processors(-1)[0] < u64::MAX);
    }
}
