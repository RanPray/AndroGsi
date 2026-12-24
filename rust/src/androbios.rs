//! androbios: what a PC's BIOS does, on a phone. It checks the hardware, finds the imported systems and starts the one that
//! is picked, or says plainly why it cannot. It is a start-up stage of the app, not firmware: no code of a real BIOS runs.
use crate::{msg, system, tr};

/// `id`: its name in a log, in English always.
#[derive(Clone, PartialEq, Debug)]
pub struct Check { pub id: &'static str, pub name: &'static str, pub value: String, pub ok: bool }

fn prop(name: &str) -> String {
    std::process::Command::new("getprop").arg(name).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

pub fn memory() -> u64 {
    let t = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    t.lines().find_map(|l| l.strip_prefix("MemTotal:")?.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) * 1024
}

/// Android 12 and newer end the programs of an app beyond 32, and each program of the system is one of ours. As Android reads
/// it: the setting, else the property, which the switch in Developer options may write, else on.
fn limited(sdk: i32, flag: Option<String>) -> bool { sdk >= 31 && flag.is_none_or(|v| v.eq_ignore_ascii_case("true")) }

pub fn process_limit() -> bool {
    #[cfg(target_os = "android")]
    return limited(crate::android::sdk(), Some(crate::android::process_monitor()).filter(|v| !v.is_empty())
        .or_else(|| Some(prop("persist.sys.fflag.override.settings_enable_monitor_phantom_procs")).filter(|v| !v.is_empty())));
    #[cfg(not(target_os = "android"))]
    limited(0, None)
}

/// Whether Android may stop the app, and the system with it, while another app is in front.
pub fn paused_behind() -> bool {
    #[cfg(target_os = "android")]
    return crate::android::battery_limited();
    #[cfg(not(target_os = "android"))]
    false
}

/// The phone as it is now. `gpu`: what wgpu calls it.
pub fn checks(gpu: &str) -> Vec<Check> {
    let chip = prop("ro.soc.model");
    let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    let (ram, free) = (memory(), system::free_space());
    let c = |id, name, value, ok| Check { id, name, value, ok };
    vec![
        c("CPU", "CPU", format!("{}{} · {cores} cores", if chip.is_empty() { String::new() } else { format!("{chip} · ") }, std::env::consts::ARCH), cfg!(target_arch = "aarch64")),
        // 6 GB, of which the kernel and the firmware keep a part to themselves.
        c("RAM", "RAM", crate::ui::gb(ram), ram >= 5_000_000_000),
        c("GPU", "GPU", gpu.to_string(), !gpu.is_empty()),
        c("Process limit", tr!("Android's process limit"), if process_limit() { tr!("On") } else { tr!("Off") }.into(), !process_limit()),
        c("Free storage", tr!("Free storage"), crate::ui::gb(free), free >= 2_000_000_000),
    ]
}

/// Starts the system: the entry of its boot menu that the ISO puts first. The error is for the screen.
pub fn boot(os: &system::Os, size: (u32, u32)) -> Result<(), String> {
    if crate::machine::state() == crate::machine::State::On { return Err(msg!("A system is running already").into()); }
    system::STATE.lock().unwrap().1 = os.name.clone();
    let image = crate::data_dir().join("os").join(&os.dir).join("system.iso");
    let disc = std::fs::File::open(&image).and_then(|f| crate::iso::read(&f)).map_err(|e| e.to_string())?;
    match &disc.kind {
        crate::iso::Kind::Linux(s) => crate::machine::start(&image, &disc, &s[0], size, true),
        _ => Err(msg!("This ISO holds no system that AndroGsi knows").into()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn limit() {
        use super::limited;
        assert_eq!([limited(30, None), limited(31, None), limited(36, Some("false".into())), limited(36, Some("true".into()))], [false, true, false, true]);
    }
}
