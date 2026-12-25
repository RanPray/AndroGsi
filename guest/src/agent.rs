//! AndroGsi's helper inside the system: it connects to the app through the system's own network card, waits for an APK and gives it
//! to the package manager. A request is a line `install <bytes> <name>` and the bytes; the answer is one line.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::time::Duration;

fn serve(s: TcpStream) -> std::io::Result<()> {
    let (mut r, mut w) = (BufReader::new(s.try_clone()?), s);
    writeln!(w, "ready")?;
    loop {
        let mut l = String::new();
        if r.read_line(&mut l)? == 0 { return Ok(()); }
        let mut p = l.trim_end().splitn(3, ' ');
        match (p.next(), p.next().and_then(|n| n.parse::<u64>().ok())) {
            (Some("install"), Some(n)) => {
                let mut c = Command::new("/system/bin/cmd").args(["package", "install", "-r", "-g", "-S", &n.to_string()]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
                let sent = std::io::copy(&mut (&mut r).take(n), &mut c.stdin.take().unwrap());
                let o = c.wait_with_output()?;
                // What the package manager did not read is still on the way.
                if let Err(e) = sent { writeln!(w, "failed {e}")?; return Ok(()); }
                let t = [o.stdout, o.stderr].concat();
                writeln!(w, "{} {}", if o.status.success() { "done" } else { "failed" }, String::from_utf8_lossy(&t).replace('\n', " ").trim())?;
            }
            _ => writeln!(w, "failed unknown request")?,
        }
    }
}

// TEMPORARY: what the kernel answers about SELinux.
fn ask() {
    use std::io::{Read, Write};
    let say = |m: String| { let _ = std::fs::write("/dev/kmsg", format!("<2>ask: {m}\n")); };
    let r = |p: &str| std::fs::read_to_string(p).map_err(|e| e.to_string());
    say(format!("enforce {:?} deny_unknown {:?} class {:?} me {:?}", r("/sys/fs/selinux/enforce"), r("/sys/fs/selinux/deny_unknown"), r("/sys/fs/selinux/class/property_service/index"), r("/proc/self/attr/current")));
    say(format!("perms {:?}", std::fs::read_dir("/sys/fs/selinux/class/property_service/perms").map(|d| d.flatten().map(|e| (e.file_name(), std::fs::read_to_string(e.path()).ok())).collect::<Vec<_>>())));
    let class = r("/sys/fs/selinux/class/property_service/index").unwrap_or_default();
    for t in ["init_mnt_ns_prop", "use_memfd_prop", "exported_default_prop", "default_prop", "debug_prop", "cold_boot_done_prop", "nonsense_prop"] {
        let f = std::fs::File::options().read(true).write(true).open("/sys/fs/selinux/access");
        let Ok(mut f) = f else { say(format!("{t}: open {:?}", f.err())); continue };
        let w = f.write(format!("u:r:init:s0 u:object_r:{t}:s0 {} ffffffff", class.trim()).as_bytes());
        let mut b = [0; 200];
        let n = f.read(&mut b);
        say(format!("{t}: write {w:?} read {:?}", n.map(|n| String::from_utf8_lossy(&b[..n]).into_owned())));
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("ask") { return ask(); }
    // The router of the virtual network is the app; it answers this port itself.
    loop {
        if let Ok(s) = TcpStream::connect(("10.0.2.2", 5037)) { let _ = serve(s); }
        std::thread::sleep(Duration::from_secs(2));
    }
}
