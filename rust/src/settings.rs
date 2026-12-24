//! What the user chose, in the file `settings` of the data folder: a line each, `name=value`. What is not in it is as it comes.
use std::collections::BTreeMap;
use std::sync::Mutex;

static NOW: Mutex<Option<BTreeMap<String, String>>> = Mutex::new(None);

fn path() -> std::path::PathBuf { crate::data_dir().join("settings") }
fn read(t: &str) -> BTreeMap<String, String> { t.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect() }

pub fn get(name: &str) -> Option<String> {
    NOW.lock().unwrap().get_or_insert_with(|| read(&std::fs::read_to_string(path()).unwrap_or_default())).get(name).cloned()
}
pub fn number(name: &str) -> Option<u64> { get(name)?.parse().ok() }

/// `""` puts it back to how it comes.
pub fn set(name: &str, value: &str) {
    get(name);
    let mut now = NOW.lock().unwrap();
    let m = now.as_mut().unwrap();
    if value.is_empty() { m.remove(name); } else { m.insert(name.into(), value.into()); }
    let t: String = m.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    if let Err(e) = std::fs::write(path(), t) { log::error!("settings: {e}"); }
}

/// The value after the present one, of those that `name` can have.
pub fn next(name: &str, all: &[&str]) {
    let now = get(name).unwrap_or_default();
    let i = all.iter().position(|v| *v == now).unwrap_or(0);
    set(name, all[(i + 1) % all.len()]);
}

/// The memory a system gets, in MB. Android needs the rest for itself and for the apps behind this one.
pub fn ram() -> u64 {
    let all = crate::androbios::memory() >> 20;
    number("ram").map_or((all / 2).clamp(1024, 8192), |gb| gb * 1024).min(all * 3 / 4)
}
pub fn cpus() -> u64 {
    let all = std::thread::available_parallelism().map_or(4, |n| n.get() as u64).min(8);
    number("cpus").unwrap_or(all).clamp(1, all)
}
/// How far the pointer goes for a finger's way.
pub fn speed() -> f32 { match get("speed").as_deref() { Some("slow") => 0.6, Some("fast") => 1.7, _ => 1.0 } }
/// Whether the system's OpenGL may run on the phone's GPU.
pub fn accelerated() -> bool { get("gpu").is_none() }
pub fn keys() -> bool { get("keys").is_none() }

#[cfg(test)]
mod tests {
    #[test]
    fn lines() { assert_eq!(super::read("ram=4\nbroken\nlanguage=pt-BR\n").into_iter().collect::<Vec<_>>(), [("language".into(), "pt-BR".into()), ("ram".into(), "4".into())]); }
}
