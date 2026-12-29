//! AndroGsi's helper inside the system: it connects to the app through the system's own network card, waits for an APK and gives it
//! to the package manager. A request is a line `install <bytes> <name>` and the bytes; the answer is one line.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

fn serve(s: TcpStream, hap: bool) -> std::io::Result<()> {
    let (mut r, mut w) = (BufReader::new(s.try_clone()?), s);
    writeln!(w, "ready{}", if hap { " hap" } else { "" })?;
    loop {
        let mut l = String::new();
        if r.read_line(&mut l)? == 0 { return Ok(()); }
        let mut p = l.trim_end().splitn(3, ' ');
        match (p.next(), p.next().and_then(|n| n.parse::<u64>().ok())) {
            // HarmonyOS's package manager takes a file, and only from there.
            (Some("install"), Some(n)) if hap => {
                let f = "/data/local/tmp/androgsi.hap";
                std::io::copy(&mut (&mut r).take(n), &mut std::fs::File::create(f)?)?;
                // It asks who calls: the user of a computer's debug shell may install, root is nobody to it.
                let t = Command::new("/system/bin/bm").args(["install", "-r", "-p", f]).uid(2000).gid(2000).output().map_or_else(|e| e.to_string(), |o| String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).replace('\n', " ").trim().to_string());
                let _ = std::fs::remove_file(f);
                // Its answer is a number; the reason is in the system's log.
                if !t.contains("success") {
                    if let Ok(o) = Command::new("/system/bin/hilog").arg("-x").output() {
                        let text = String::from_utf8_lossy(&o.stdout).to_string();
                        let of: Vec<&str> = text.lines().filter(|l| ["/foundation/", "/accesstoken_ser", "/installs/", "/bm/", "/key_enable", "/local_code_sig"].iter().any(|n| l.contains(n)) && ["BMS", "Bundle", "ermission", "oken", "nstall", "ign"].iter().any(|n| l.contains(n))).collect();
                        for l in &of[of.len().saturating_sub(70)..] { say(&format!("hap: {l}")); }
                    }
                }
                writeln!(w, "{} {t}", if t.contains("success") { "done" } else { "failed" })?;
            }
            (Some("install"), Some(n)) => {
                let mut c = Command::new("/system/bin/cmd").args(["package", "install", "-r", "-g", "-S", &n.to_string()]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
                let sent = std::io::copy(&mut (&mut r).take(n), &mut c.stdin.take().unwrap());
                let o = c.wait_with_output()?;
                // What the package manager did not read is still on the way.
                if let Err(e) = sent { writeln!(w, "failed {e}")?; return Ok(()); }
                let t = [o.stdout, o.stderr].concat();
                writeln!(w, "{} {}", if o.status.success() { "done" } else { "failed" }, String::from_utf8_lossy(&t).replace('\n', " ").trim())?;
            }
            // Percent, status, charger (a bit for each kind) and tenths of a degree, as Android numbers them.
            (Some("battery"), Some(level)) => {
                let rest: Vec<u32> = p.next().unwrap_or("").split(' ').filter_map(|v| v.parse().ok()).collect();
                if let [status, charger, warm] = rest[..] {
                    for (name, bit) in [("ac", 1), ("usb", 2), ("wireless", 4), ("dock", 8)] { cmd(&format!("battery set {name} {}", u32::from(charger & bit != 0))); }
                    cmd(&format!("battery set status {status}"));
                    cmd(&format!("battery set temp {warm}"));
                    cmd(&format!("battery set level {level}"));
                }
                writeln!(w, "done")?;
            }
            // 1 leaves the ROM's first setup out; the answer says whether it still waits.
            (Some("setup"), Some(n)) => {
                if n == 1 { skip_setup("asked for"); }
                writeln!(w, "done {}", if !hap && in_setup() { "waits" } else { "over" })?;
            }
            // What the ROM wrote about programs that ended: the bytes that follow, and they.
            (Some("crashes"), _) => {
                let t = crashes(hap);
                writeln!(w, "done {}", t.len())?;
                w.write_all(&t)?;
            }
            _ => writeln!(w, "failed unknown request")?,
        }
    }
}

/// The newest reports of crashes, each its last 256 KB, and Android's list of them. Packed ones are left out.
fn crashes(hap: bool) -> Vec<u8> {
    let folders: &[&str] = if hap { &["/data/log/faultlog/faultlogger"] } else { &["/data/tombstones", "/data/anr", "/data/system/dropbox"] };
    let mut files: Vec<_> = folders.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path())
        .filter(|p| { let n = p.to_string_lossy(); !n.ends_with(".pb") && !n.ends_with(".gz") && (!n.contains("/dropbox/") || ["crash", "anr", "wtf", "watchdog", "tombstone", "restart"].iter().any(|k| n.to_lowercase().contains(k))) })
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p))).collect();
    files.sort();
    let mut out = vec![];
    for (_, p) in files.iter().rev().take(24) {
        let Ok(b) = std::fs::read(p) else { continue };
        out.extend(format!("\n== {} ==\n", p.display()).bytes());
        out.extend(&b[b.len().saturating_sub(256 << 10)..]);
    }
    if !hap { if let Ok(o) = Command::new("/system/bin/logcat").args(["-d", "-b", "crash", "-t", "4000"]).output() { out.extend(b"\n== crash ==\n"); out.extend(o.stdout); } }
    out
}

/// The program that shows the ROM's first setup, if it has one.
/// The app of the ROM's first setup. Some makers' are only the home screen that comes before the real one.
fn setup_app() -> String {
    let app = package("android.intent.category.SETUP_WIZARD");
    if !app.is_empty() { return app; }
    let home = package("android.intent.category.HOME");
    if ["setup", "provision", "oobe"].iter().any(|n| home.contains(n)) { home } else { String::new() }
}
fn package(category: &str) -> String {
    let o = Command::new("/system/bin/cmd").args(["package", "resolve-activity", "--brief", "-a", "android.intent.action.MAIN", "-c", category]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    o.lines().last().and_then(|l| l.split_once('/')).map_or(String::new(), |l| l.0.trim().into())
}
fn setting(table: &str, name: &str) -> String { run("/system/bin/settings", &["get", table, name]) }
fn redmagic() -> bool { std::path::Path::new("/system/framework/framework-zte-res.apk").exists() }
/// Honor's own files set the first before AndroGsi can.
fn without_setup() -> bool { [prop("ro.setupwizard.mode"), prop("ro.boot.androgsi.setup")].iter().any(|p| p == "DISABLED") }
fn in_setup() -> bool { setting("secure", "user_setup_complete") != "1" && !without_setup() && !setup_app().is_empty() }
fn skip_setup(why: &str) {
    let app = setup_app();
    say(&format!("setup: left out, {why}: {app}"));
    cmd("settings put secure user_setup_complete 1");
    cmd("settings put global device_provisioned 1");
    if !app.is_empty() { cmd(&format!("package disable-user --user 0 {app}")); }
    cmd("input keyevent 3");
}
/// A setup that ends again and again never comes to the home screen: after the third time it is left out.
fn setup() {
    let app = setup_app();
    say(&format!("setup: {app}, mode {}, done {}", prop("ro.setupwizard.mode"), setting("secure", "user_setup_complete")));
    // For the test; some makers' setups do not ask for the mode.
    if without_setup() && setting("secure", "user_setup_complete") != "1" { return skip_setup("the start is without it"); }
    while in_setup() {
        std::thread::sleep(Duration::from_secs(10));
        let log = Command::new("/system/bin/logcat").args(["-d", "-b", "crash"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        if log.lines().filter(|l| l.contains(&format!("Process: {app},")) || l.contains(&format!(">>> {app} <<<"))).count() >= 3 { return skip_setup("it ended three times"); }
    }
    say("setup: over");
}

/// A dozen apps start behind the home screen, and Android leaves it to a phone's maker to hold them back: without this they take
/// every processor from what is on the screen. The first processors are the phone's slow ones.
fn screen_first() {
    let n = std::thread::available_parallelism().map_or(1, |n| n.get());
    if n < 4 { return; }
    let first = |k: usize| if k == 1 { "0".into() } else { format!("0-{}", k - 1) };
    for (group, k) in [("background", n / 4), ("restricted", n / 4), ("system-background", n / 2)] {
        if let Err(e) = std::fs::write(format!("/dev/cpuset/{group}/cpus"), first(k)) { say(&format!("cpuset {group}: {e}")); }
    }
    // Of 1024: what the groups get of a processor that both want.
    for (group, w) in [("background", "52"), ("system-background", "256")] { let _ = std::fs::write(format!("/dev/cpuctl/{group}/cpu.shares"), w); }
    let read = |p: &str| std::fs::read_to_string(format!("/dev/{p}")).map_or("-".into(), |t| t.trim().to_string());
    say(&format!("set apart: background {} (weight {}), system-background {}, foreground {}, top-app {} (weight {})", read("cpuset/background/cpus"), read("cpuctl/background/cpu.shares"),
        read("cpuset/system-background/cpus"), read("cpuset/foreground/cpus"), read("cpuset/top-app/cpus"), read("cpuctl/top-app/cpu.shares")));
}

/// Fewer animations and no blur, for a slow phone: as long as the app asks for it. What the ROM's own settings say comes back after.
fn light() {
    let (want, was) = (prop("ro.boot.androgsi.light") == "1", setting("global", "androgsi_light") == "1");
    if want == was { return; }
    let scale = if want { "0.5" } else { "1" };
    for n in ["window_animation_scale", "transition_animation_scale", "animator_duration_scale"] { cmd(&format!("settings put global {n} {scale}")); }
    cmd(&format!("settings put global disable_window_blurs {}", want as u8));
    cmd(&format!("settings put global androgsi_light {}", want as u8));
}

/// Android's count of the memory that programs use on the GPU, empty. A tracing program fills it on a phone, which this kernel cannot
/// load; and the Pixels' Android ends itself where the count is missing.
fn gpu_memory() -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let path = "/sys/fs/bpf/map_gpuMem_gpu_mem_total_map";
    let name = std::ffi::CString::new(path)?;
    let bpf = |command: i64, words: [u64; 16]| match unsafe { libc::syscall(libc::SYS_bpf, command, &words, std::mem::size_of_val(&words)) } { -1 => Err(std::io::Error::last_os_error()), n => Ok(n as u64) };
    let mut map = [0; 16];
    // A hash (1) with keys of 8 bytes; values of 8 bytes, 1024 of them.
    (map[0], map[1]) = (1 | 8 << 32, 8 | 1024 << 32);
    let map = bpf(0, map)?;
    let mut pin = [0; 16];
    (pin[0], pin[1]) = (name.as_ptr() as u64, map);
    bpf(6, pin)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o444))
}

fn say(l: &str) { let _ = std::fs::write("/dev/kmsg", format!("<2>androgsi: {l}")); }

/// What a program of the system answers, in one line.
fn run(program: &str, args: &[&str]) -> String {
    Command::new(program).args(args).output().map_or_else(|e| format!("{program}: {e}"), |o| String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).split_whitespace().collect::<Vec<_>>().join(" "))
}

/// HarmonyOS lets only a caller with an access token install: ours is the one of its own debugging service, as in `hdc install`.
/// It belongs to this thread and to the programs it starts.
fn shell_token() {
    let all = std::fs::read_to_string("/data/service/el0/access_token/nativetoken.json").unwrap_or_default();
    let Some(id) = token_of(&all, "hdcd") else { return say("no token for installing HAPs") };
    use std::os::fd::AsRawFd;
    // The GSI has an empty file in the device's place, as most kernels lack it, and its own programs do not start with the device there.
    let own = "/dev/.access_token_id";
    if let Some(minor) = std::fs::read_to_string("/proc/misc").unwrap_or_default().lines().find_map(|l| l.trim().strip_suffix(" access_token_id")?.trim().parse().ok()) {
        let n = std::ffi::CString::new(own).unwrap();
        // Safety: a whole name, which the call does not keep.
        unsafe { libc::mknod(n.as_ptr(), libc::S_IFCHR | 0o600, libc::makedev(10, minor)); }
    }
    let set = std::fs::File::open(own).and_then(|f| if unsafe { libc::ioctl(f.as_raw_fd(), 0x4008_4102, &id) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) });
    if let Err(e) = set { say(&format!("token {id}: {e}")); }
}
fn token_of(all: &str, name: &str) -> Option<u64> {
    let one = all.split('}').find(|o| o.contains(&format!("\"processName\":\"{name}\"")))?;
    one.split_once("\"tokenId\":")?.1.trim_start().split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// HarmonyOS: started by our first program, long before the system can answer anything, and it has no init.androgsi.rc.
fn harmony() -> ! {
    let test = std::env::args().nth(2).as_deref() == Some("test");
    let param = |n: &str| run("/system/bin/param", &["get", n]);
    say("stage data");
    for (name, stage) in [("bootevent.appfwk.ready", "zygote"), ("bootevent.lockscreen.ready", "animation"), ("bootevent.boot.completed", "home")] {
        while param(name) != "true" { std::thread::sleep(Duration::from_secs(1)); }
        say(&format!("stage {stage}"));
    }
    // As the switch in its settings: without developer mode no HAP from outside is taken.
    run("/system/bin/param", &["set", "const.security.developermode.state", "true"]);
    // The lock screen turns the screen off by its own clock, and a touch does not bring it back.
    let on = |a: &[&str]| run("/system/bin/power-shell", a);
    say(&format!("screen: {} {}", on(&["timeout", "-o", "2147483647"]), on(&["wakeup"])));
    std::thread::spawn(|| loop { std::thread::sleep(Duration::from_secs(5)); run("/system/bin/power-shell", &["wakeup"]); });
    if test {
        // The log keeps more than a few seconds, and all of it.
        for a in [["-G", "16M"], ["-Q", "pidoff"], ["-Q", "domainoff"]] { say(&format!("log: {}", run("/system/bin/hilog", &a))); }
        std::thread::spawn(|| {
            let sh = |line: &str| if let Ok(o) = Command::new("/system/bin/sh").args(["-c", line]).output() { String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).lines().for_each(|l| say(&format!("test: {l}"))); };
            shell_token();
            // The way of a HAP, with one that has its maker's signature.
            sh("cp $(ls /system/app/Calculator/*.hap | head -1) /data/local/tmp/t.hap; chmod 644 /data/local/tmp/t.hap; ls -l /data/local/tmp/t.hap");
            say(&format!("test: hap: {:?}", Command::new("/system/bin/bm").args(["install", "-r", "-p", "/data/local/tmp/t.hap"]).uid(2000).gid(2000).output().map(|o| String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).to_string())));
            std::thread::sleep(Duration::from_secs(15));
            sh("timeout 20 uitest uiInput swipe 360 1500 360 300 2000");
            std::thread::sleep(Duration::from_secs(100));
            // Its shop: does it open, and if not, why.
            sh("for a in 'com.huawei.hmos.calculator CalculatorAbility' 'com.huawei.hmos.settings com.huawei.hmos.settings.MainAbility'; do set -- $a; aa start -b $1 -a $2; sleep 12; echo \"$1: $(ps -ef | grep -c \"[0-9] $1\")\"; timeout 30 uitest dumpLayout -p /data/local/tmp/g.json; grep -oE '\"(text|bundleName)\":\"[^\"]+\"' /data/local/tmp/g.json | sort -u | head -12; done; snapshot_display -f /data/local/tmp/a.jpeg | tail -1");
            sh("uitest uiInput keyEvent Home; sleep 5; hilog -b D; hilog -r; uitest uiInput click 107 240; sleep 15; timeout 20 hilog -x > /data/local/tmp/s.txt; hilog -b W; echo \"shop: $(ps -ef | grep -c '[0-9] com.huawei.hmsapp.appgallery')\"; cut -d/ -f2 /data/local/tmp/s.txt | sort | uniq -c | sort -rn | head -12; grep -E '/(foundation|com.ohos.sceneboard|appspawn)/' /data/local/tmp/s.txt | grep -iE 'start|launch|intercept|gallery|abilit|spawn|session' | head -160 | cut -c1-260");
        });
    }
    std::thread::spawn(busiest);
    connect(true)
}

/// The router of the virtual network is the app; it answers this port itself.
fn connect(hap: bool) -> ! {
    if hap { shell_token(); }
    loop {
        if let Ok(s) = TcpStream::connect(("10.0.2.2", 5037)) { let _ = serve(s, hap); }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// For the test: whether the code that all programs share stays what it is in memory. Where it changes, each of them ends.
fn watch() {
    let folder = |d: &str, end: &str| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(end)).collect::<Vec<_>>();
    let mut files = folder("/system/framework/arm64", ".oat");
    files.extend(folder("/data/misc/apexdata/com.android.art/dalvik-cache/arm64", ".oat"));
    files.extend(["/apex/com.android.art/lib64/libart.so", "/apex/com.android.runtime/lib64/bionic/libc.so", "/system/lib64/libandroid_runtime.so", "/system/lib64/libhwui.so", "/system/lib64/libbinder.so"].map(std::path::PathBuf::from));
    let mut known: Vec<_> = files.into_iter().filter_map(|p| Some((std::fs::read(&p).ok()?, p))).collect();
    say(&format!("watch: {} files, {} MB", known.len(), known.iter().map(|k| k.0.len()).sum::<usize>() >> 20));
    let (mut zygote, mut shown) = (prop("init.svc_debug_pid.zygote"), 0);
    for round in 0.. {
        std::thread::sleep(Duration::from_secs(2));
        // Why Android starts again and again, also where logcat goes quiet after its first answer (vivo's).
        let now = prop("init.svc_debug_pid.zygote");
        if now != zygote && shown < 3 {
            shown += 1;
            let log = Command::new("/system/bin/logcat").args(["-d", "-b", "main,system,crash,events", "-v", "brief", "*:I"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
            // Its last words: what stands before the new one's first line, without those who always complain.
            let all: Vec<_> = log.lines().take_while(|l| !l.contains(&format!("({now:>5})"))).filter(|l| !["SWAP_", "VipSched", "PowerLogWrite", "Missing permission", "Iptables", "auditd"].iter().any(|t| l.contains(t))).collect();
            say(&format!("watch: zygote {zygote} is {now} now; {} lines, {} before it", log.lines().count(), all.len()));
            for l in &all[all.len().saturating_sub(160)..] { say(&format!("log: {}", l.chars().take(200).collect::<String>())); }
        }
        zygote = now;
        // What a start that does not end waits for.
        if round == 60 && prop("sys.boot_completed") != "1" {
            let line = "getprop | grep -iE 'boot(anim|_comp|ed)|user_id|provision'; dumpsys window | grep -iE 'boot|mCurrentFocus|mFocusedApp|drawn|DisplayEnabled|SystemReady|awake|ScreenOn' | head -40; dumpsys activity activities | grep -iE 'ResumedActivity|boot|topActivity=' | head; dumpsys activity broadcasts | grep -iE 'BOOT_COMPLETED' | head -8; dumpsys package com.hihonor.android.launcher | grep -c Activity; P=$(pidof system_server); debuggerd -b $P | grep -A24 '\"main\"\\|\"android.display\"\\|\"ActivityManager\"\\|sysTid='$P | head -80";
            if let Ok(o) = Command::new("/system/bin/sh").args(["-c", line]).output() { String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).lines().for_each(|l| say(&format!("wait: {l}"))); }
        }
        for (was, path) in &mut known {
            let Ok(now) = std::fs::read(&*path) else { continue };
            let bad: Vec<_> = (0..was.len().min(now.len())).step_by(4096).filter(|&at| was[at..(at + 4096).min(was.len())] != now[at..(at + 4096).min(now.len())]).collect();
            if bad.is_empty() && was.len() == now.len() { continue; }
            let at = bad.first().copied().unwrap_or(0);
            say(&format!("watch: CHANGED {} ({} MB, now {}), {} pages, first at {at:#x}: {:x?} was {:x?}; zeros: {}", path.display(), was.len() >> 20, now.len(), bad.len(), &now[at..at + 32], &was[at..at + 32], bad.iter().filter(|&&a| now[a..(a + 4096).min(now.len())].iter().all(|b| *b == 0)).count()));
            *was = now;
        }
        if round % 15 == 0 { let m = std::fs::read_to_string("/proc/meminfo").unwrap_or_default(); say(&format!("watch: {}", m.lines().filter(|l| ["MemFree", "MemAvail", "Cached", "AnonPages", "SwapFree", "Shmem:"].iter().any(|k| l.starts_with(k))).map(|l| l.split_whitespace().take(2).collect::<Vec<_>>().join("")).collect::<Vec<_>>().join(" "))); }
    }
}

/// Turns the apps that draw all the time into machine code. A GSI brings them without it, and Android would do it only on a charger
/// at night. They run it from their next start on.
fn compile() {
    let cmd = |a: &[&str]| Command::new("/system/bin/cmd").args(a).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    std::thread::sleep(Duration::from_secs(60));
    let home = &package("android.intent.category.HOME")[..];
    for app in ["com.android.systemui", home, "com.android.settings"] {
        if app.is_empty() { continue; }
        let began = std::time::Instant::now();
        let r = cmd(&["package", "compile", "-m", "speed", "-p", "PRIORITY_BACKGROUND", app]);
        say(&format!("compiled {app}: {} after {} s", r.lines().last().unwrap_or("no answer"), began.elapsed().as_secs()));
    }
}

/// The programs that kept the processors busy, once a minute in the kernel's log: what makes a ROM slow is seen from inside.
fn busiest() {
    let read = || -> std::collections::HashMap<u32, (String, u64)> {
        std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| {
            let id = e.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(e.path().join("stat")).ok()?;
            let (name, rest) = stat.split_once('(')?.1.rsplit_once(')')?;
            let command = std::fs::read_to_string(e.path().join("cmdline")).unwrap_or_default();
            let name = command.split(['\0', ' ']).next().and_then(|c| c.rsplit('/').next()).filter(|c| !c.is_empty()).unwrap_or(name).into();
            Some((id, (name, rest.split_whitespace().skip(11).take(2).filter_map(|v| v.parse::<u64>().ok()).sum())))
        }).collect()
    };
    let mut before = read();
    // The first minute is the busiest one, and people do not wait for its end.
    let mut first = true;
    loop {
        std::thread::sleep(Duration::from_secs(if first { 20 } else { 60 }));
        let (now, wall) = (read(), if std::mem::take(&mut first) { 20 } else { 60 });
        let mut spent: Vec<(u64, &str, u32)> = now.iter().map(|(id, (name, t))| (t.saturating_sub(before.get(id).map_or(0, |b| b.1)), name.as_str(), *id)).collect();
        spent.sort_by(|a, b| b.cmp(a));
        // A tick is a hundredth of a second, so 100 are one processor for a second.
        let l: Vec<String> = spent.iter().take(8).map(|(t, name, _)| format!("{name} {}%", t / wall)).collect();
        say(&format!("busy {}%: {}", spent.iter().map(|s| s.0).sum::<u64>() / wall, l.join(", ")));
        // Which of its threads, over five seconds: the system's own processes have a hundred.
        for (_, name, id) in spent.iter().filter(|s| s.0 / wall >= 15).take(2) {
            let threads = || -> std::collections::HashMap<std::ffi::OsString, (String, u64)> {
                std::fs::read_dir(format!("/proc/{id}/task")).into_iter().flatten().flatten().filter_map(|e| {
                    let stat = std::fs::read_to_string(e.path().join("stat")).ok()?;
                    let (name, rest) = stat.split_once('(')?.1.rsplit_once(')')?;
                    Some((e.file_name(), (name.into(), rest.split_whitespace().skip(11).take(2).filter_map(|v| v.parse::<u64>().ok()).sum())))
                }).collect()
            };
            let was = threads();
            std::thread::sleep(Duration::from_secs(5));
            let mut t: Vec<(u64, String)> = threads().into_iter().map(|(id, (name, t))| (t.saturating_sub(was.get(&id).map_or(0, |w| w.1)), name)).filter(|t| t.0 > 0).collect();
            t.sort_by(|a, b| b.cmp(a));
            say(&format!("busy {name}: {}", t.iter().take(8).map(|(t, n)| format!("{n} {}%", t / 5)).collect::<Vec<_>>().join(", ")));
        }
        before = now;
    }
}

/// The phone's time zone, until one was chosen in the ROM.
fn prop(name: &str) -> String { Command::new("/system/bin/getprop").arg(name).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default() }

fn timezone() {
    let phone = prop("ro.boot.androgsi.timezone");
    if !phone.is_empty() && matches!(prop("persist.sys.timezone").as_str(), "" | "GMT" | "UTC") {
        let _ = Command::new("/system/bin/cmd").args(["alarm", "set-timezone", &phone]).status();
    }
}

fn cmd(line: &str) -> bool {
    let Ok(o) = Command::new("/system/bin/cmd").args(line.split(' ')).output() else { return false };
    if !o.status.success() { say(&format!("{line}: {}", String::from_utf8_lossy(&[o.stderr, o.stdout].concat()).lines().next().unwrap_or(""))); }
    o.status.success()
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("harmony") { harmony(); }
    if std::env::args().nth(1).as_deref() == Some("watch") { return watch(); }
    if std::env::args().nth(1).as_deref() == Some("late") {
        // Honor's phone program takes a phone without telephony for a mistake: it ended three times a second, and the start never did.
        if std::path::Path::new("/system/framework/vendor.honor.hardware.hwfactoryinterface-V1-java.jar").exists() {
            say(if cmd("package disable-user --user 0 com.android.phone") { "Honor's phone program is off" } else { "Honor's phone program stays on" });
        }
        // RedMagic's end the same way, and Android starts the whole phone again for it, four times over.
        if redmagic() { for app in ["com.android.phone", "com.qti.phone"] { cmd(&format!("package disable-user --user 0 {app}")); } }
        std::thread::sleep(Duration::from_secs(15));
        if prop("init.svc.bootanim") == "running" && prop("service.bootanim.exit") == "1" {
            say("the boot animation does not end by itself");
            let _ = Command::new("/system/bin/setprop").args(["ctl.stop", "bootanim"]).status();
        }
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("gpu-memory") {
        if let Err(e) = gpu_memory() { println!("androgsi: no count of the GPU's memory: {e}"); std::process::exit(1); }
        return;
    }
    // XOS keeps init's own line of this off the console.
    say("stage home");
    screen_first();
    // The phone's own lock turns the screen off; One UI minds only the second line. Bluetooth has no hardware behind it: off, and with a
    // name and an address, for which Android would turn it on at each start.
    for line in ["settings put global stay_on_while_plugged_in 15", "settings put system screen_off_timeout 2147483647",
        "settings put global bluetooth_on 0", "settings put secure bluetooth_name AndroGsi", "settings put secure bluetooth_address 02:00:00:00:00:00",
        // Samsung's warden of heat and battery ends at once without a table of the CPU's clocks, and comes back for ever.
        "package disable-user --user 0 com.sec.android.sdhms"] {
        cmd(line);
    }
    // Honor's first-start pages open all the same when Google's are off.
    if without_setup() && cmd("package disable-user --user 0 com.hihonor.hnstartupguide") {
        cmd("settings put secure user_setup_complete 1");
        cmd("settings put global device_provisioned 1");
    }
    // RedMagic's are followed by those of a shop for apps, with terms of its own to agree to.
    if without_setup() && redmagic() { cmd("package disable-user --user 0 com.zoem.rt"); }
    // Samsung's first-start pages stop halfway, over a black home screen, when Google's are off: leave them out too.
    if without_setup() && cmd("package disable-user --user 0 com.sec.android.app.SecSetupWizard") {
        cmd("settings put secure user_setup_complete 1");
        cmd("settings put global device_provisioned 1");
    }
    // Xiaomi's home screen draws its glass with Vulkan alone and ends without it; on a phone of the lowest class it draws none.
    if !prop("ro.miui.ui.version.code").is_empty() {
        for p in ["persist.sys.background_blur_supported false", "persist.sys.advanced_visual_release 0", "persist.sys.computility.cpulevel 1", "persist.sys.computility.gpulevel 1"] { let (k, v) = p.split_once(' ').unwrap(); let _ = Command::new("/system/bin/setprop").args([k, v]).status(); }
        cmd("activity force-stop com.miui.home");
    }
    // What went dark meanwhile has no button here.
    cmd("input keyevent 224");
    timezone();
    light();
    std::thread::spawn(setup);
    // For the test: videos on the graphics card (vendor/yuv.c), and what is on the screen after its swipe.
    if prop("ro.boot.androgsi.test") == "1" {
        std::thread::spawn(|| {
            let sh = |line: &str| if let Ok(o) = Command::new("/system/bin/sh").args(["-c", line]).output() { String::from_utf8_lossy(&o.stdout).lines().for_each(say); };
            if prop("ro.hardware.egl") == "mesa" { sh("timeout 90 /vendor/bin/androgsi-yuv 2>&1 || echo yuv: WRONG: ended with $?"); }
            std::thread::sleep(Duration::from_secs(170));
            sh("for g in background restricted system-background foreground top-app; do echo \"group $g: cpus $(cat /dev/cpuset/$g/cpus), $(wc -l < /dev/cpuset/$g/tasks) threads, cpuctl $(wc -l < /dev/cpuctl/$g/tasks)\"; done; screencap -p /data/local/tmp/s.png; ls -l /data/local/tmp/s.png; dumpsys SurfaceFlinger | grep -iE 'refresh-rate|vsyncPeriod|fps|GLES|display color|CLIENT|DEVICE|frontend|1088|720x|ExternalTexture|Permanently' | cut -c1-200 | head -30; wm size; wm density; settings get global disable_window_blurs; settings get global window_animation_scale");
            // An APK that is still on its way in after so long: who holds it.
            sh("ps -A -o PID,USER,ARGS | grep '[p]ackage install' && { dumpsys package installs | grep -vi history | head -40; dumpsys window | grep mCurrentFocus; logcat -d -b system,main,events | grep -iE 'install|verif' | grep -v installd: | tail -40; }");
            sh("logcat -d -b system,main | grep -iE ' (Build|vintf|VintfObject) *[:(]|consistent' | head -8; timeout 20 vintf 2>&1 | grep -iE 'compat|error|missing|not ' | head -12");
            sh("dumpsys battery | grep -E 'level|status|powered'; dumpsys activity activities | grep -E 'ResumedActivity|Hist  #'; dumpsys power | grep -E 'mWakefulness='; settings get secure user_setup_complete; pm list packages -d; getprop | grep -iE 'blur|computility|visual|glass|flutter|ro.miui'");
        });
    }
    std::thread::spawn(busiest);
    std::thread::spawn(compile);
    connect(false)
}
