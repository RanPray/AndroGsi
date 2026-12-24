//! For development, without a phone: `check x.iso` · `import x.iso [out.png]` · `shot <screen> <out.png> [WxH] [iso]`.
//! `boot x.iso <seconds> <folder>` starts a system and keeps its console and pictures of its screen; ANDROGSI_KERNEL is the folder of
//! the kernel, ANDROGSI_ARGS more words for it. With ANDROGSI_KEEP set, x.iso is written to, as in the app.
//! Without arguments it opens the app in a window. ANDROGSI_DATA is the data folder; ISOs are judged as on an ARM64 phone.
use androgsi::{system, system::Phase, ui};

const ARCH: &str = "aarch64";

fn fail(m: &str) -> ! { eprintln!("FAILED: {m}"); std::process::exit(1) }

fn main() {
    androgsi::logs::init();
    if let Ok(l) = std::env::var("ANDROGSI_LANGUAGE") { androgsi::i18n::set(&l); }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let open = |p: &str| std::fs::File::open(p).unwrap_or_else(|e| fail(&format!("{p}: {e}")));
    match a[..] {
        [] => androgsi::run(winit::event_loop::EventLoop::new().expect("event loop")),
        ["check", iso] => match system::check(&open(iso), ARCH) { Ok(i) => println!("{} {:?}", i.name, i.kind), Err(e) => fail(&e) },
        ["import", iso, ref rest @ ..] => {
            let f = open(iso);
            let began = system::check(&f, ARCH).map(|i| system::import(f, i));
            while system::busy() { std::thread::sleep(std::time::Duration::from_millis(50)); }
            for l in system::LINES.lock().unwrap().iter() { println!("{l}"); }
            if let ([out], Ok(())) = (rest, &began) { picture(&[], out, |u| u.go(ui::Screen::Importing)); }
            if began.is_err() || matches!(system::phase(), Phase::Failed(_)) { std::process::exit(1); }
        }
        ["boot", iso, seconds, out] => boot(iso, seconds.parse().unwrap(), std::path::Path::new(out)),
        ["shot", screen, out, ref rest @ ..] => shot(screen, out, rest),
        _ => fail("see the top of main.rs"),
    }
}

fn boot(iso: &str, seconds: u64, out: &std::path::Path) {
    use androgsi::{androgpu::SCREEN, iso::Kind, machine};
    std::fs::create_dir_all(out).unwrap();
    std::fs::create_dir_all(androgsi::data_dir()).unwrap();
    let image = std::path::Path::new(iso);
    let disc = androgsi::iso::read(&std::fs::File::open(image).unwrap()).unwrap();
    let Kind::Linux(starts) = &disc.kind else { fail("no Linux in it") };
    machine::start(image, &disc, &starts[0], (1280, 720), std::env::var_os("ANDROGSI_KEEP").is_some()).unwrap_or_else(|e| fail(&e));
    // Orders from the standard input, for a test: `type text`, `key 28`, `move 40 -10`, `click`, `right`, `wait 5` (seconds).
    std::thread::spawn(|| for l in std::io::stdin().lines().map_while(Result::ok) { order(&l); });
    let began = std::time::Instant::now();
    let (mut n, mut seen) = (0, 0);
    while began.elapsed().as_secs() < seconds && machine::state() == machine::State::On {
        std::thread::sleep(std::time::Duration::from_secs(5));
        let mut s = SCREEN.lock().unwrap();
        let whole = |s: &mut androgsi::androgpu::Screen| { let c = s.changed().is_some(); s.all(); s.changed().filter(|_| c) };
        if let Some((_, mut px)) = whole(&mut s) {
            let (w, h) = (s.w, s.h);
            drop(s);
            for p in px.chunks_exact_mut(4) { p.swap(0, 2); p[3] = 255; }
            png(&out.join(format!("{n:03}-{}s.png", began.elapsed().as_secs())), w, h, &px);
            // For a log without the pictures: a text console has a few colours, a desktop has thousands.
            let colours: std::collections::HashSet<&[u8]> = px.chunks_exact(4).collect();
            println!("picture {n:03} at {} s: {w}x{h}, {} colours", began.elapsed().as_secs(), colours.len());
            n += 1;
        }
        let c = machine::CONSOLE.lock().unwrap();
        for l in &c[seen.min(c.len())..] { println!("{l}"); }
        seen = c.len();
    }
    std::fs::write(out.join("console.txt"), machine::CONSOLE.lock().unwrap().join("\n")).unwrap();
    println!("{:?}, {n} pictures", machine::state());
    machine::kill();
}

fn order(l: &str) {
    use androgsi::{input, keys};
    let pause = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
    let press = |k: u16| { input::key(k, true); pause(30); input::key(k, false); pause(30); };
    let (what, rest) = l.split_once(' ').unwrap_or((l, ""));
    let n: Vec<i32> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
    match what {
        // As a phone's keyboard sends it: Android's codes, Shift around capitals.
        "type" => for c in rest.chars() {
            let shift = c.is_ascii_uppercase() || c == '>';
            let code = match c.to_ascii_uppercase() { u @ 'A'..='Z' => u as i32 - 65 + 29, u @ '0'..='9' => u as i32 - 48 + 7, ' ' => 62, '-' => 69, '/' => 76, '.' | '>' => 56, _ => 0 };
            if shift { input::key(42, true); }
            press(keys::from_android(code));
            if shift { input::key(42, false); }
        },
        "key" => for k in n { press(k as u16); },
        "move" => for _ in 0..10 { input::motion(n[0] / 10, n[1] / 10); pause(20); },
        "click" | "right" => { let b = if what == "click" { input::LEFT } else { input::RIGHT }; input::button(b, true); pause(60); input::button(b, false); }
        "wait" => pause(n[0] as u64 * 1000),
        _ => eprintln!("order: {l}"),
    }
}

fn shot(screen: &str, out: &str, rest: &[&str]) {
    let state = |p: Phase| *system::STATE.lock().unwrap() = (p, "Ubuntu 26.04".into());
    picture(rest, out, |u| match screen {
        "home" => {}
        "refused" | "new" => u.open_iso(std::fs::File::open(rest[1]).unwrap(), ARCH),
        "copy" => { state(Phase::Copying { done: 1_790_000_000, total: 4_161_089_536, file: "casper/minimal.squashfs".into() }); u.go(ui::Screen::Importing); }
        "failed" => { state(Phase::Failed(androgsi::tr!("The ISO is incomplete. Download it again.").into())); u.go(ui::Screen::Importing); }
        "bios" => u.go(ui::Screen::Bios),
        // The picture of `boot` in rest[1] as the system's screen.
        "desktop" | "full" => {
            let mut r = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(rest[1]).unwrap())).read_info().unwrap();
            let mut px = vec![0; r.output_buffer_size()];
            let i = r.next_frame(&mut px).unwrap();
            for p in px.chunks_exact_mut(4) { p.swap(0, 2); }
            state(Phase::Idle);
            *androgsi::machine::STATE.lock().unwrap() = androgsi::machine::State::On;
            { let mut s = androgsi::androgpu::SCREEN.lock().unwrap(); (s.w, s.h, s.px) = (i.width, i.height, px); s.all(); }
            u.size = (i.width, i.height);
            u.go(ui::Screen::Desktop);
            if screen == "full" { u.act(ui::Action::Full); }
        }
        "settings" => u.go(ui::Screen::Settings),
        "languages" => u.go(ui::Screen::Languages),
        "log" => u.act(ui::Action::ShareLog),
        "delete" => u.act(ui::Action::Remove(0)),
        s => fail(s),
    });
}

/// Draws a screen into a PNG. `prepare` opens it.
fn picture(rest: &[&str], out: &str, prepare: impl FnOnce(&mut ui::Ui)) {
    let (w, h) = rest.first().unwrap_or(&"393x852").split_once('x').map(|(a, b)| (a.parse::<f32>().unwrap(), b.parse::<f32>().unwrap())).unwrap();
    let scale = 2.0;
    let (a, dev, q) = pollster::block_on(androgsi::device(&androgsi::instance(None), None)).expect("no GPU adapter");
    let mut r = androgsi::gfx::Renderer::new(dev, q);
    let mut atlas = androgsi::atlas::Atlas::new();
    let mut u = ui::Ui::new();
    (u.w, u.h, u.top, u.bottom, u.gpu) = (w, h, 36.0, 16.0, a.get_info().name);
    prepare(&mut u);
    for _ in 0..60 {
        u.update(1.0 / 60.0);
        let mut d = androgsi::draw::Draw::new(&mut atlas, scale);
        u.build(&mut d);
        let f = d.f;
        r.render(&f, &mut atlas, (w * scale) as u32, (h * scale) as u32, scale);
    }
    let (w, h, px) = r.read_final();
    png(std::path::Path::new(out), w, h, &px);
}

fn png(out: &std::path::Path, w: u32, h: u32, px: &[u8]) {
    let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(out).expect("create png")), w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(px).unwrap();
}
