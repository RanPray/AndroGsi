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

fn main() {
    // A screen that went dark has no button here to wake it.
    let _ = Command::new("/system/bin/cmd").args(["settings", "put", "global", "stay_on_while_plugged_in", "15"]).status();
    // The router of the virtual network is the app; it answers this port itself.
    loop {
        if let Ok(s) = TcpStream::connect(("10.0.2.2", 5037)) { let _ = serve(s); }
        std::thread::sleep(Duration::from_secs(2));
    }
}
