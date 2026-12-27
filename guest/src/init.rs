//! The first program of the system, in place of the first stage in a phone's boot.img: it mounts the GSI as the root, AndroGsi's
//! vendor side beside it, and hands over to the GSI's own init, which goes on as on any phone.
use std::ffi::CString;
use std::fs;
use std::os::unix::fs::PermissionsExt;

fn c(s: &str) -> CString { CString::new(s).unwrap() }

/// The last words; the kernel then ends the machine because its first program ended.
fn die(what: &str) -> ! {
    say(&format!("cannot go on: {what}: {}", std::io::Error::last_os_error()));
    std::process::exit(1)
}
fn say(m: &str) { let _ = fs::write("/dev/kmsg", format!("androgsi-init: {m}\n")); }

fn mount(from: &str, to: &str, kind: &str, flags: u64, data: &str) -> bool {
    unsafe { libc::mount(c(from).as_ptr(), c(to).as_ptr(), c(kind).as_ptr(), flags as _, c(data).as_ptr().cast()) == 0 }
}
fn must(from: &str, to: &str, kind: &str, flags: u64, data: &str) { if !mount(from, to, kind, flags, data) { die(&format!("mount {from} on {to}")) } }
fn dir(path: &str, mode: u32) { let _ = fs::create_dir(path); let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode)); }
fn node(path: &str, mode: u32, major: u32, minor: u32) { unsafe { libc::mknod(c(path).as_ptr(), libc::S_IFCHR | mode, libc::makedev(major, minor)); } }

/// The device file of a disk, which only init's own ueventd would make later.
fn disk(name: &str) -> String {
    let path = format!("/dev/{name}");
    let Some((a, b)) = fs::read_to_string(format!("/sys/block/{name}/dev")).ok().and_then(|t| { let (a, b) = t.trim().split_once(':')?; Some((a.parse().ok()?, b.parse().ok()?)) }) else { die(&format!("no disk {name}")) };
    unsafe { libc::mknod(c(&path).as_ptr(), libc::S_IFBLK | 0o600, libc::makedev(a, b)); }
    path
}

/// An image is EROFS or ext4, whichever its maker chose.
fn image(name: &str, to: &str) {
    let from = disk(name);
    if ["erofs", "ext4", "f2fs"].iter().any(|k| mount(&from, to, k, libc::MS_RDONLY, "")) { return; }
    die(&format!("mount {from} on {to}"))
}

/// For the test on a computer: what a just-in-time compiler does to its fresh code. Many computers' CPUs need none of it, so their
/// compilers skip it, while most phones' need it: a page that is there for reading and running only, not touched before, is flushed.
fn fresh_code() {
    let how = unsafe {
        let child = libc::fork();
        if child == 0 {
            let f = libc::memfd_create(c"code".as_ptr(), 0);
            let ret = 0xd65f03c0u32;
            if libc::write(f, (&raw const ret).cast(), 4) != 4 { libc::_exit(1); }
            let p = libc::mmap(std::ptr::null_mut(), 4096, libc::PROT_READ | libc::PROT_EXEC, libc::MAP_SHARED, f, 0);
            if p == libc::MAP_FAILED { libc::_exit(2); }
            #[cfg(target_arch = "aarch64")]
            std::arch::asm!("dc cvau, {0}", "dsb ish", "ic ivau, {0}", "dsb ish", "isb", in(reg) p);
            std::mem::transmute::<*mut libc::c_void, extern "C" fn()>(p)();
            libc::_exit(0);
        }
        let mut s = 0;
        libc::waitpid(child, &mut s, 0);
        s
    };
    say(&if how == 0 { "fresh code: right".to_string() } else { format!("fresh code: FAILED, {how:#x}") });
}

/// What this kernel costs on this phone, once at each start, for the log: how a phone compares with the computers of the tests.
/// About a tenth of a second.
fn costs() {
    fn each(times: u32, mut f: impl FnMut(u32)) -> f64 {
        let began = std::time::Instant::now();
        for i in 0..times { f(i); }
        began.elapsed().as_nanos() as f64 / 1000. / times as f64
    }
    let mut x = 1u64;
    let work = each(1, |_| for _ in 0..20_000_000 { x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1)); });
    let call = each(5000, |_| unsafe { libc::syscall(libc::SYS_getppid); });
    let clock = each(5000, |_| { std::hint::black_box(std::time::Instant::now()); });
    let map = each(200, |_| unsafe {
        let p = libc::mmap(std::ptr::null_mut(), 4096, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0);
        if p != libc::MAP_FAILED { *p.cast::<u8>() = 1; libc::munmap(p, 4096); }
    });
    let fork = each(20, |_| unsafe {
        let p = libc::fork();
        if p == 0 { libc::_exit(0); }
        libc::waitpid(p, std::ptr::null_mut(), 0);
    });
    let ((there, here), (back, answer)) = (std::sync::mpsc::channel::<()>(), std::sync::mpsc::channel::<()>());
    let other = std::thread::spawn(move || while here.recv().is_ok() { let _ = back.send(()); });
    let wake = each(500, |_| { let _ = there.send(()); let _ = answer.recv(); });
    drop(there);
    let _ = other.join();
    say(&format!("costs: 20 million multiplications {:.0} ms; a system call {call:.1} us, the clock {clock:.2} us, a page mapped and unmapped {map:.0} us, a program started {fork:.0} us, a thread woken and back {wake:.0} us", work / 1000.));
}

/// Whether a page that held a program's code before runs the code that is there now. Many phones' CPUs need the kernel's help for
/// that, most computers' do not (CTR_EL0 says which), so the phone itself is the test.
fn code_again() {
    #[cfg(target_arch = "aarch64")]
    unsafe {
        let ctr: u64;
        std::arch::asm!("mrs {0}, ctr_el0", out(reg) ctr);
        let old = (0..64u32).filter(|&i| {
            let f = libc::memfd_create(c"code".as_ptr(), 0);
            let code = [0x5280_0000 | i << 5, 0xd65f_03c0]; // mov w0, #i; ret
            libc::write(f, code.as_ptr().cast(), 8);
            let p = libc::mmap(std::ptr::null_mut(), 4096, libc::PROT_READ | libc::PROT_EXEC, libc::MAP_PRIVATE, f, 0);
            libc::close(f);
            if p == libc::MAP_FAILED { return true; }
            let answer = std::mem::transmute::<*mut libc::c_void, extern "C" fn() -> u32>(p)();
            libc::munmap(p, 4096);
            answer != i
        }).count();
        say(&format!("code in pages used before: {} (CTR_EL0 {ctr:#x})", if old == 0 { "right".to_string() } else { format!("FAILED {old} of 64") }));
    }
}

/// GSIs often come with the first setup switched off, in a file that a later word cannot change: init reads one without that line.
fn setup_shown() {
    for (n, p) in ["/system/build.prop", "/system/system_ext/etc/build.prop", "/system/product/etc/build.prop", "/product/etc/build.prop"].iter().enumerate() {
        let Ok(t) = fs::read(p) else { continue };
        let kept: Vec<&[u8]> = t.split_inclusive(|b| *b == b'\n').filter(|l| !l.starts_with(b"ro.setupwizard.mode=")).collect();
        let ours = format!("/dev/androgsi-props{n}");
        if kept.concat().len() == t.len() { continue; }
        let done = fs::write(&ours, kept.concat()).is_ok() && fs::set_permissions(&ours, fs::Permissions::from_mode(0o644)).is_ok() && mount(&ours, p, "", libc::MS_BIND, "");
        say(&format!("the ROM's first setup, {p}: {}", if done { "shown" } else { "stays as it is" }));
    }
}

/// ColorOS and OxygenOS GSIs come without the update of a library, and their netd crashes while it logs that. In the empty folder it
/// finds the library it already has, which it can open.
fn oplus() {
    let (all, empty) = ("/system/system_ext/lib64", "/system/system_ext/lib64/oplusex/com.oplus.NetworkAssistSys");
    if fs::metadata(empty).is_ok() && fs::metadata(format!("{all}/liboplusNetd.so")).is_ok() && fs::metadata(format!("{empty}/liboplusNetd.so")).is_err() {
        say(if mount(all, empty, "", libc::MS_BIND, "") { "netd gets its library" } else { "netd stays without its library" });
    }
}

fn main() {
    // What AOSP's first stage sets up (system/core/init/first_stage_init.cpp), in its order and with its permissions.
    unsafe { libc::umask(0); }
    let quiet = libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC;
    for d in ["/dev", "/proc", "/sys", "/mnt", "/root", "/debug_ramdisk", "/second_stage_resources"] { dir(d, 0o755); }
    must("tmpfs", "/dev", "tmpfs", libc::MS_NOSUID, "mode=0755");
    node("/dev/kmsg", 0o600, 1, 11);
    for d in ["/dev/pts", "/dev/socket", "/dev/dm-user"] { dir(d, 0o755); }
    must("devpts", "/dev/pts", "devpts", 0, "");
    must("proc", "/proc", "proc", 0, "hidepid=2,gid=3009");
    if fs::read_to_string("/proc/cmdline").is_ok_and(|l| l.contains("androgsi.test")) { fresh_code(); }
    let _ = fs::set_permissions("/proc/cmdline", fs::Permissions::from_mode(0o440));
    must("sysfs", "/sys", "sysfs", 0, "");
    if !mount("selinuxfs", "/sys/fs/selinux", "selinuxfs", 0, "") { say("no SELinux in this kernel"); }
    node("/dev/random", 0o666, 1, 8);
    node("/dev/urandom", 0o666, 1, 9);
    node("/dev/ptmx", 0o666, 5, 2);
    node("/dev/null", 0o666, 1, 3);
    must("tmpfs", "/mnt", "tmpfs", quiet, "mode=0755,uid=0,gid=1000");
    dir("/mnt/vendor", 0o755);
    dir("/mnt/product", 0o755);
    must("tmpfs", "/debug_ramdisk", "tmpfs", quiet, "mode=0755,uid=0,gid=0");
    must("tmpfs", "/second_stage_resources", "tmpfs", quiet, "mode=0755,uid=0,gid=0");

    image("ubda", "/root");
    if !std::path::Path::new("/root/system/bin/init").exists() { die("the image has no /system/bin/init") }
    image("ubdb", "/root/vendor");
    // The other partitions of a maker's own firmware. In a GSI they are folders of the system.
    let line = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    for (n, p) in line.split(' ').find_map(|a| a.strip_prefix("androgsi.parts=")).unwrap_or("").trim().split(',').filter(|p| !p.is_empty()).enumerate() {
        dir(&format!("/root/{p}"), 0o755);
        image(&format!("ubd{}", (b'e' + n as u8) as char), &format!("/root/{p}"));
    }
    must(&disk("ubdc"), "/root/metadata", "ext4", libc::MS_NOATIME | libc::MS_NODEV | libc::MS_NOSUID, "");
    for d in ["/dev", "/proc", "/sys", "/mnt", "/debug_ramdisk", "/second_stage_resources"] { must(d, &format!("/root{d}"), "", libc::MS_MOVE, ""); }
    unsafe {
        if libc::chdir(c"/root".as_ptr()) != 0 { die("the root") }
        must("/root", "/", "", libc::MS_MOVE, "");
        if libc::chroot(c".".as_ptr()) != 0 || libc::chdir(c"/".as_ptr()) != 0 { die("the root") }
        let mut t: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t);
        // HarmonyOS, as AxisGSI ports it, keeps its files in a data partition that is there already, or loses them at the end.
        if std::path::Path::new("/system/bin/init.real").exists() {
            let data = disk("ubdd");
            let mounted = || mount(&data, "/data", "ext4", libc::MS_NOATIME | libc::MS_NODEV | libc::MS_NOSUID, "");
            if !mounted() {
                say(&match std::process::Command::new("/system/bin/mke2fs").args(["-q", "-t", "ext4", "-E", "nodiscard,lazy_itable_init=1", &data]).output() {
                    Ok(o) if o.status.success() && mounted() => "made /data".to_string(),
                    Ok(o) => format!("no /data: {}", String::from_utf8_lossy(&o.stderr).trim()),
                    Err(e) => format!("no /data: {e}"),
                });
            }
            // It hides our vendor folder, and with it what puts apps into the system.
            let test = fs::read_to_string("/proc/cmdline").is_ok_and(|l| l.contains("androgsi.test"));
            if let Err(e) = std::process::Command::new("/vendor/bin/androgsi-agent").args(["harmony", if test { "test" } else { "" }]).spawn() { say(&format!("no helper: {e}")); }
        }
        let env = c(&format!("FIRST_STAGE_STARTED_AT={}", t.tv_sec as i64 * 1_000_000_000 + t.tv_nsec as i64));
        if !fs::read_to_string("/proc/cmdline").is_ok_and(|l| l.contains("androgsi.setup=DISABLED")) { setup_shown(); }
        oplus();
        code_again();
        costs();
        say("the GSI's own init takes over");
        let (args, envs) = ([c"/system/bin/init".as_ptr(), c"selinux_setup".as_ptr(), std::ptr::null()], [env.as_ptr(), std::ptr::null()]);
        libc::execve(args[0], args.as_ptr(), envs.as_ptr());
    }
    die("/system/bin/init")
}
