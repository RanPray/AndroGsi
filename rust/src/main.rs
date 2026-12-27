//! For development, without a phone: `check rom.zip` · `import rom.zip` · `shot <screen> <out.png> [WxH]`.
//! `boot <seconds> <folder>` starts the first imported ROM and keeps its logs and pictures of its screen; ANDROGSI_KERNEL is the
//! folder of the kernel and the vendor side, ANDROGSI_ARGS more words for the kernel.
//! Without arguments it opens the app in a window. ANDROGSI_DATA is the data folder.
use androgsi::{system, system::Phase, ui};

fn fail(m: &str) -> ! { eprintln!("FAILED: {m}"); std::process::exit(1) }

fn main() {
    androgsi::logs::init();
    if std::env::var("ANDROGSI_LIGHT").is_ok() { androgsi::draw::NIGHT.store(false, std::sync::atomic::Ordering::Relaxed); }
    if let Ok(l) = std::env::var("ANDROGSI_LANGUAGE") { androgsi::i18n::set(&l); }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let open = |p: &str| std::fs::File::open(p).unwrap_or_else(|e| fail(&format!("{p}: {e}")));
    match a[..] {
        [] => androgsi::run(winit::event_loop::EventLoop::new().expect("event loop")),
        ["check", file] => match system::check(&open(file)) { Ok(r) => println!("{r:?}"), Err(e) => fail(&e) },
        ["import", file] => {
            let f = open(file);
            match system::check(&f) { Ok(r) => system::import(f, r, file.rsplit('/').next().unwrap()), Err(e) => fail(&e) }
            while system::busy() { std::thread::sleep(std::time::Duration::from_millis(50)); }
            for l in system::LINES.lock().unwrap().iter() { println!("{l}"); }
            if !matches!(system::phase(), Phase::Imported(_)) { std::process::exit(1); }
        }
        ["boot", seconds, out] => boot(seconds.parse().unwrap(), std::path::Path::new(out)),
        ["shot", screen, out, ref rest @ ..] => shot(screen, out, rest),
        _ => fail("see the top of main.rs"),
    }
}

fn boot(seconds: u64, out: &std::path::Path) {
    use androgsi::{androgpu::SCREEN, machine};
    std::fs::create_dir_all(out).unwrap();
    let all = system::installed();
    let os = all.first().unwrap_or_else(|| fail("no ROM is imported"));
    let (short, density) = androgsi::settings::screen();
    let size = (short, short * 1600 / 720 / 8 * 8);
    // Stopped at once and started again, in one process: what the first start holds, the second must get.
    if androgsi::settings::get("once").is_none() {
        machine::start(&os.path(), &os.name, size, density).unwrap_or_else(|e| fail(&e));
        std::thread::sleep(std::time::Duration::from_secs(3));
        machine::stop();
        while machine::state() == machine::State::On { std::thread::sleep(std::time::Duration::from_millis(20)); }
    }
    machine::start(&os.path(), &os.name, size, density).unwrap_or_else(|e| fail(&e));
    // Orders from the standard input, for a test: `tap 360 800`, `swipe 360 1500 360 300`, `key 28`, `apk file`, `ready` (until
    // APKs are taken), `wait 5` (seconds), `battery 57 3 0 312`, `end`.
    std::thread::spawn(|| for l in std::io::stdin().lines().map_while(Result::ok) { order(&l); });
    let began = std::time::Instant::now();
    let (mut n, mut seen) = (0, 0);
    let mut last = (String::new(), began);
    while began.elapsed().as_secs() < seconds && machine::state() == machine::State::On {
        std::thread::sleep(std::time::Duration::from_secs(5));
        // A start that says nothing for so long is stuck.
        let line = machine::CONSOLE.lock().unwrap().last().cloned().unwrap_or_default();
        if line != last.0 { last = (line, std::time::Instant::now()); } else if machine::stage() != machine::HOME && last.1.elapsed().as_secs() > 240 { println!("stuck"); break; }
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
    use androgsi::{apk, input};
    let pause = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
    let press = |k: u16| { input::key(k, true); pause(30); input::key(k, false); pause(30); };
    let (what, rest) = l.split_once(' ').unwrap_or((l, ""));
    let mut n: Vec<i32> = rest.split(' ').filter_map(|v| v.parse().ok()).collect();
    // Places are told as on a screen of 720 by 1600.
    if matches!(what, "tap" | "swipe") { for v in &mut n { *v = *v * androgsi::settings::screen().0 as i32 / 720; } }
    match what {
        "key" => for k in n { press(k as u16); },
        "tap" => { input::touch(1, 0, n[0], n[1]); pause(80); input::touch(1, 2, 0, 0); }
        "swipe" => {
            input::touch(1, 0, n[0], n[1]);
            for i in 1..=20 { pause(12); input::touch(1, 1, n[0] + (n[2] - n[0]) * i / 20, n[1] + (n[3] - n[1]) * i / 20); }
            input::touch(1, 2, 0, 0);
        }
        "ready" => while !apk::ready() { pause(500) },
        "apk" => { apk::install(std::fs::File::open(rest).unwrap(), rest.rsplit('/').next().unwrap().into()); while apk::busy() { pause(200) } println!("apk: {:?}", apk::state()); }
        "battery" => apk::battery(rest),
        "crashes" => apk::crashes(),
        "end" => androgsi::machine::kill(),
        "wait" => pause(n[0] as u64 * 1000),
        _ => eprintln!("order: {l}"),
    }
}

fn shot(screen: &str, out: &str, rest: &[&str]) {
    use androgsi::{apk, machine};
    let state = |p: Phase| *system::STATE.lock().unwrap() = (p, "Pixel-17-AxisGSI".into());
    let on = || *machine::STATE.lock().unwrap() = machine::State::On;
    picture(rest, out, |u| match screen {
        "home" => {}
        "new" => u.act(ui::Action::Open(usize::MAX)),
        "import" => { state(Phase::Unpacking { done: 1_790_000_000, total: 4_184_408_064 }); u.act(ui::Action::Open(usize::MAX)); }
        "failed" => { state(Phase::Failed(androgsi::msg!("The file is incomplete. Download it again.").into())); u.act(ui::Action::Open(usize::MAX)); }
        "page" => u.act(ui::Action::Open(u.chosen())),
        "edit" => u.act(ui::Action::Edit(u.chosen())),
        "settings" => u.act(ui::Action::Settings),
        "languages" => { u.act(ui::Action::Settings); u.act(ui::Action::Languages); }
        "root" => { androgsi::root::check_now(); u.act(ui::Action::Settings); u.act(ui::Action::Root); }
        "remove" => u.act(ui::Action::Remove),
        "apk" => { on(); apk::set(apk::State::Sending { name: "Aurora Store.apk".into(), done: 6_100_000, total: 9_400_000 }); u.act(ui::Action::Resume); u.act(ui::Action::Sheet(ui::Sheet::Apk)); }
        // The log in rest[1], and the picture of `boot` in rest[2] as the ROM's screen.
        "boot" | "rom" => {
            on();
            system::STATE.lock().unwrap().1 = "Android 17".into();
            if let Some(l) = rest.get(1) { machine::replay(&std::fs::read_to_string(l).unwrap()); }
            if let Some(p) = rest.get(2) {
                let mut r = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(p).unwrap())).read_info().unwrap();
                let mut px = vec![0; r.output_buffer_size()];
                let i = r.next_frame(&mut px).unwrap();
                for p in px.chunks_exact_mut(4) { p.swap(0, 2); }
                let mut s = androgsi::androgpu::SCREEN.lock().unwrap();
                (s.w, s.h, s.px) = (i.width, i.height, px);
                s.all();
                u.size = (i.width, i.height);
            }
            u.act(ui::Action::Resume);
            if screen == "boot" { u.act(ui::Action::Sheet(ui::Sheet::Boot)); }
        }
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
