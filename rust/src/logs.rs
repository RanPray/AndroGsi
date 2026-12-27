//! Logger: every line goes to logcat (stderr on the desktop) and to `androgsi.log` in the app's data folder.
use std::io::Write;
use std::sync::Mutex;

struct Logger { file: Mutex<Option<std::fs::File>>, #[cfg(target_os = "android")] cat: android_logger::AndroidLogger }

static LOGGER: std::sync::OnceLock<Logger> = std::sync::OnceLock::new();

pub fn path() -> std::path::PathBuf { crate::data_dir().join("androgsi.log") }

pub fn init() {
    let _ = std::fs::create_dir_all(crate::data_dir());
    let _ = std::fs::rename(path(), crate::data_dir().join("androgsi.prev.log"));
    let l = LOGGER.get_or_init(|| Logger {
        file: Mutex::new(std::fs::File::create(path()).ok()),
        #[cfg(target_os = "android")]
        cat: android_logger::AndroidLogger::new(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("AndroGsi")),
    });
    if log::set_logger(l).is_ok() { log::set_max_level(log::LevelFilter::Info); }
}

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool { m.level() <= log::Level::Info }
    fn log(&self, r: &log::Record) {
        // The GPU libraries say a lot at Info.
        if !self.enabled(r.metadata()) || r.level() == log::Level::Info && !r.target().starts_with("androgsi") { return; }
        let line = format!("{} {}\n", r.level(), r.args());
        // The time of day, UTC, as the phone's own logs can be laid beside it.
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let time = format!("{:02}:{:02}:{:02}.{:03} ", t / 3_600_000 % 24, t / 60_000 % 60, t / 1000 % 60, t % 1000);
        if let Ok(mut f) = self.file.lock() { if let Some(f) = f.as_mut() { let _ = f.write_all((time + &line).as_bytes()); } }
        #[cfg(target_os = "android")]
        self.cat.log(r);
        #[cfg(not(target_os = "android"))]
        eprint!("{line}");
    }
    fn flush(&self) {}
}

/// What the phone is, and the lines of the last import: the first text in the ZIP that is shared.
pub fn device(gpu: &str) -> Vec<String> {
    let mut out = vec![format!("AndroGsi {} ({})", crate::VERSION, crate::build())];
    #[cfg(target_os = "android")]
    out.push(crate::android::phone());
    out.extend(crate::androbios::checks(gpu).into_iter().map(|c| format!("{}: {}", c.id, c.value)));
    out.push(format!("Android may pause AndroGsi behind other apps: {}", crate::androbios::paused_behind()));
    let import = crate::system::LINES.lock().unwrap();
    if !import.is_empty() { out.extend([String::new(), "== import ==".into()]); out.extend_from_slice(&import); }
    out
}
