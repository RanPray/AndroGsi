//! The screens, in One UI's look after the app OneOS: Home with a card for each ROM, a page for one ROM, Settings, the ROM's own
//! screen, and sheets over them: how the ROM starts, the APKs that go into it, and its name and picture.
use crate::androbios::{self, Check};
use crate::atlas::FontW;
use crate::draw::*;
use crate::machine::{self, State};
use crate::system::{self, Phase};
use crate::{apk, cover, i18n, input, settings, tr};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    None, Pick, Cancel, Open(usize), Edit(usize), Remove, Start, Resume, Play(usize), Hide, Stop, Sheet(Sheet), CloseSheet, PickApk, Name, Picture, NoPicture, Settings, Developer, Background,
    Next(usize), Gpu(bool), Toggle(&'static str), Languages, Language(usize), Root, RootCheck, RootBest, RootLimit, RootApps, SkipSetup, ShareLog, Back, Yes, No,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sheet { Boot, Apk, Edit }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen { Home, Page, Settings, Languages, Root, Rom }
#[derive(Clone, Copy, PartialEq)]
enum Confirm { Remove, Stop }

struct Hit { x: f32, y: f32, w: f32, h: f32, a: Action }
#[derive(Clone, Copy, PartialEq)]
enum Drag { No, Down, Across }
struct Touch { id: u64, x0: f32, y0: f32, x: f32, y: f32, drag: Drag, hit: Option<Action>, sheet: bool }

pub struct Ui {
    pub w: f32,
    pub h: f32,
    pub top: f32,
    pub bottom: f32,
    pub gpu: String,
    pub screen: Screen,
    oses: Vec<system::Os>,
    /// The folder of the ROM that was started last.
    pub running: String,
    /// The ROM in the middle of Home, or the card behind them all, which imports one.
    chosen: usize,
    /// Where Home's row of cards is, in cards.
    row: Spring,
    checks: Vec<Check>,
    scroll: [Scroll; 6],
    hits: Vec<Hit>,
    touch: Option<Touch>,
    press: Spring,
    pressed: Action,
    trans: Spring,
    sheet: Sheet,
    /// 0 closed, 1 open.
    up: Spring,
    confirm: Option<Confirm>,
    asked: Confirm,
    dlg: Spring,
    toast: Option<(String, f32)>,
    /// Seconds since the start, for the motion of what waits.
    time: f32,
    /// The size of the running ROM's screen.
    pub size: (u32, u32),
    /// What the last look saw, to act once when it changes.
    seen: (bool, u8, bool),
}

/// The settings that a tap moves on, and the values they can have; "" is how they come.
const CHOICES: [(&str, &[&str]); 8] = [("ram", &["", "3", "4", "6", "8"]), ("cpus", &["", "2", "4", "6"]), ("quality", &["", "high", "low"]), ("interface", &["", "large", "small"]), ("hz", &["", "90", "120", "30"]),
    ("clock", &["", "full", "max"]), ("gpu_clock", &["", "full", "max"]), ("driver", &["", "turnip"])];

pub fn gb(n: u64) -> String { format!("{:.1} GB", n as f64 / 1e9) }

/// A row of a list. Value: its value stands under it in green. Pick: one of several, the chosen one with a sign.
enum Row { Value(&'static str, &'static str, String, Action), Switch(&'static str, &'static str, bool, Action), Danger(&'static str, &'static str, Action), Pick(&'static str, bool, Action) }

impl Ui {
    pub fn new() -> Self {
        let oses = system::installed();
        cover::load(&oses);
        let chosen = oses.len().saturating_sub(1);
        Ui {
            w: 393.0, h: 852.0, top: 0.0, bottom: 0.0, gpu: String::new(), screen: Screen::Home, chosen, oses, running: String::new(), row: Spring::ios(chosen as f32, 0.9, 0.38), checks: vec![],
            scroll: [Scroll::default(); 6], hits: vec![], touch: None, press: Spring::stiff(0.0, 0.8, 500.0), pressed: Action::None, trans: Spring::ios(1.0, 1.0, 0.3),
            sheet: Sheet::Boot, up: Spring::ios(0.0, 0.92, 0.4), confirm: None, asked: Confirm::Stop, dlg: Spring::ios(0.0, 1.0, 0.28),
            toast: None, time: 0.0, size: (720, 1600), seen: (false, 0, false),
        }
    }

    fn go(&mut self, s: Screen) {
        if s == self.screen { return; }
        #[cfg(target_os = "android")]
        if (s == Screen::Rom) != (self.screen == Screen::Rom) { crate::android::immersive(s == Screen::Rom, settings::get("float").is_some()); }
        // A page that is come back to stands where it was.
        if s as u8 > self.screen as u8 { self.scroll[s as usize] = Scroll::default(); }
        self.screen = s;
        self.trans = Spring { x: 0.0, v: 0.0, target: 1.0, ..self.trans };
        self.touch = None;
        if s == Screen::Page { self.checks = androbios::checks(&self.gpu); }
    }
    fn open(&mut self, s: Sheet) { self.sheet = s; self.up.target = 1.0; }
    fn ask(&mut self, c: Confirm) { self.confirm = Some(c); self.asked = c; self.dlg.target = 1.0; }
    pub fn toast(&mut self, t: &str) { self.toast = Some((t.into(), 3.5)); }
    fn choose(&mut self, i: usize) { self.chosen = i.min(self.oses.len()); self.row.target = self.chosen as f32; }

    pub fn chosen(&self) -> usize { self.chosen }

    /// The ROMs on the phone, looked at again, with the one named `dir` in front.
    fn reload(&mut self, dir: Option<&str>) {
        self.oses = system::installed();
        let i = dir.and_then(|d| self.oses.iter().position(|o| o.dir == d)).unwrap_or(self.oses.len().saturating_sub(1));
        self.choose(i);
        self.load_covers();
    }
    pub fn load_covers(&self) { cover::load(&self.oses); }
    /// Where the picture of the chosen ROM belongs.
    pub fn cover_file(&self) -> Option<std::path::PathBuf> { self.oses.get(self.chosen).map(|o| o.path().join("cover.png")) }
    pub fn rename(&mut self, name: &str) {
        let Some(dir) = self.oses.get(self.chosen).map(|o| o.dir.clone()) else { return };
        if let Err(e) = system::rename(&dir, name) { log::error!("name: {e}"); }
        self.reload(Some(&dir));
    }

    /// Back in front: from Android's settings, say.
    pub fn look_again(&mut self) { self.checks = androbios::checks(&self.gpu); }

    /// Back key; false when the app should go to the background.
    pub fn back(&mut self) -> bool {
        if self.confirm.is_some() { self.act(Action::No); }
        else if self.up.target > 0.0 { self.act(Action::CloseSheet); }
        else if self.screen == Screen::Rom { if machine::state() == State::On { input::key(158, true); input::key(158, false); } else { self.act(Action::Hide); } }
        else if self.screen != Screen::Home { self.act(Action::Back); }
        else { return false; }
        true
    }

    /// A ROM came back from the file picker.
    pub fn open_rom(&mut self, file: std::fs::File, name: &str) {
        match system::check(&file) { Ok(r) => system::import(file, r, name), Err(e) => system::set(Phase::Failed(e)) }
        self.go(Screen::Home);
        self.choose(usize::MAX);
    }
    pub fn open_apk(&mut self, file: std::fs::File, name: &str) { self.open(Sheet::Apk); apk::install(file, name.into()); }

    pub fn update(&mut self, dt: f32) -> bool {
        self.time += dt;
        let on = machine::state() == State::On;
        let now = (on, machine::stage(), system::busy());
        if now != self.seen {
            // At the home screen the sheet goes by itself: the ROM is what there is to see now.
            if on && now.1 == machine::HOME && self.seen.1 != machine::HOME && self.sheet == Sheet::Boot { self.up.target = 0.0; }
            // It ended by itself: the sheet says why.
            if self.seen.0 && !on && self.screen == Screen::Rom { self.open(Sheet::Boot); }
            // A new ROM gets its name and its picture first.
            if self.seen.2 && !now.2 { if let Phase::Imported(id) = system::phase() { self.reload(Some(&id)); if self.screen == Screen::Home { self.open(Sheet::Edit); } } }
            self.seen = now;
        }
        let mut moving = self.press.step(dt) | self.trans.step(dt) | self.up.step(dt) | self.dlg.step(dt);
        if self.touch.as_ref().is_none_or(|t| t.drag != Drag::Across) { moving |= self.row.step(dt); }
        for s in &mut self.scroll { moving |= s.step(dt); }
        if let Some(t) = crate::root::news() { self.toast(i18n::translated(&t)); }
        if let Some((_, t)) = &mut self.toast { *t -= dt; if *t <= 0.0 { self.toast = None; } moving = true; }
        // The logo and the bar of the start move until there is a picture.
        moving | (self.screen == Screen::Root) | (on && self.screen == Screen::Rom && !shown()) | (on && self.up.x > 0.0 && now.1 != machine::HOME)
    }

    /// `phase`: 0 down, 1 move, 2 up.
    pub fn touch(&mut self, id: u64, phase: u8, x: f32, y: f32) {
        let ours = self.touch.as_ref().is_some_and(|t| t.id == id);
        let hit = self.hits.iter().rev().find(|h| x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h).map(|h| h.a);
        let covered = self.confirm.is_some() || self.up.target > 0.0;
        // On the ROM's screen a finger is the ROM's, unless it came down on a button or a sheet.
        if self.screen == Screen::Rom && !ours && !(phase == 0 && (covered || hit.is_some())) {
            let [px, py, pw, _] = self.picture();
            let k = self.size.0 as f32 / pw;
            let at = |v: f32, max: u32| ((v * k) as i32).clamp(0, max as i32 - 1);
            return input::touch(id, phase, at(x - px, self.size.0), at(y - py, self.size.1));
        }
        let p = self.screen as usize;
        match phase {
            0 => {
                if self.touch.is_some() { return; }
                if let Some(a) = hit { self.pressed = a; self.press.target = 1.0; }
                self.scroll[p].vel = 0.0;
                self.touch = Some(Touch { id, x0: x, y0: y, x, y, drag: Drag::No, hit, sheet: self.up.target > 0.0 && self.confirm.is_none() });
            }
            1 => {
                let (h, step, cards) = (self.sheet_h(), self.card_size().0 + 14.0, self.screen == Screen::Home && !covered);
                let Some(t) = self.touch.as_mut().filter(|t| t.id == id) else { return };
                if t.drag == Drag::No && ((y - t.y0).abs() > 8.0 || (x - t.x0).abs() > 8.0) {
                    t.drag = if cards && (x - t.x0).abs() > (y - t.y0).abs() { Drag::Across } else { Drag::Down };
                    t.hit = None;
                    self.press.target = 0.0;
                }
                let (dx, dy) = (x - t.x, y - t.y);
                (t.x, t.y) = (x, y);
                match t.drag {
                    Drag::No => {}
                    Drag::Across => {
                        let end = self.oses.len() as f32;
                        let k = if self.row.x < 0.0 || self.row.x > end { 0.4 } else { 1.0 };
                        self.row.x -= dx / step * k;
                        self.row.v = -dx / step * 60.0;
                    }
                    Drag::Down if t.sheet => { self.up.x = (self.up.x - dy / h).clamp(0.0, 1.0); self.up.target = self.up.x.max(0.01); self.up.v = 0.0; }
                    Drag::Down => {
                        let s = &mut self.scroll[p];
                        s.dragging = true;
                        s.y -= if s.y < 0.0 || s.y > s.max.max(0.0) { dy * 0.45 } else { dy };
                        s.vel = -dy * 60.0;
                    }
                }
            }
            _ => {
                if !ours { return; }
                let t = self.touch.take().unwrap();
                self.press.target = 0.0;
                self.scroll[p].dragging = false;
                match t.drag {
                    // One card further at most, in the direction of the finger.
                    Drag::Across => { let to = (self.row.x + (self.row.v * 0.12).clamp(-0.6, 0.6)).round().clamp(self.row.target - 1.0, self.row.target + 1.0); self.choose(to.max(0.0) as usize); }
                    Drag::Down if t.sheet => self.up.target = if self.up.x < 0.72 { 0.0 } else { 1.0 },
                    Drag::No => if let Some(a) = t.hit { self.act(a); },
                    _ => {}
                }
            }
        }
    }

    /// A key of a real keyboard. False when the app does not take it.
    pub fn key(&mut self, code: u16, down: bool) -> bool {
        if self.screen != Screen::Rom || code == 0 || machine::state() != State::On { return false; }
        input::key(code, down);
        true
    }

    /// Where the ROM's screen is, in dp.
    fn picture(&self) -> [f32; 4] {
        let (sw, sh) = (self.size.0 as f32, self.size.1 as f32);
        let k = (self.w / sw).min(self.h / sh);
        [(self.w - sw * k) / 2.0, (self.h - sh * k) / 2.0, sw * k, sh * k]
    }

    /// A mouse wheel, `dy` in dp.
    pub fn wheel(&mut self, dy: f32) {
        if self.screen == Screen::Home { return self.choose((self.chosen as f32 + dy.signum()).max(0.0) as usize); }
        let s = &mut self.scroll[self.screen as usize];
        s.y += dy;
        s.vel = 0.0;
    }

    pub fn act(&mut self, a: Action) {
        match a {
            Action::None => {}
            Action::Pick => {
                #[cfg(target_os = "android")]
                crate::android::pick("rom");
            }
            Action::Cancel => system::cancel(),
            Action::Open(i) => { let there = i == self.chosen; self.choose(i); if there && i < self.oses.len() { self.go(Screen::Page); } }
            Action::Edit(i) => { self.choose(i); self.open(Sheet::Edit); }
            Action::Name => {
                #[cfg(target_os = "android")]
                if let Some(o) = self.oses.get(self.chosen) { crate::android::ask_name(tr!("Name of the ROM"), &o.name); }
            }
            Action::Picture => {
                #[cfg(target_os = "android")]
                crate::android::pick("cover");
            }
            Action::NoPicture => if let Some(p) = self.cover_file() { let _ = std::fs::remove_file(p); self.load_covers(); },
            Action::Remove => { self.up.target = 0.0; self.ask(Confirm::Remove); }
            Action::Play(i) => { self.choose(i); self.act(Action::Start); }
            Action::Start => {
                let Some(os) = self.oses.get(self.chosen) else { return };
                system::STATE.lock().unwrap().1 = os.name.clone();
                // The phone's own shape, at a size that a CPU could draw too.
                let long = (self.w.max(self.h) / self.w.min(self.h)).clamp(1.3, 2.6);
                let (short, density) = settings::screen();
                self.size = (short, (short as f32 * long / 8.0) as u32 * 8);
                self.time = 0.0;
                match machine::start(&os.path(), &os.name, self.size, density) {
                    Ok(()) => { self.running = os.dir.clone(); self.go(Screen::Rom); self.open(Sheet::Boot); }
                    Err(e) => self.toast(i18n::translated(&e)),
                }
            }
            Action::Resume => self.go(Screen::Rom),
            Action::Hide => { self.up.target = 0.0; self.go(Screen::Home); }
            Action::Stop => self.ask(Confirm::Stop),
            Action::Sheet(s) => self.open(s),
            Action::CloseSheet => self.up.target = 0.0,
            Action::PickApk => {
                #[cfg(target_os = "android")]
                crate::android::pick("apk");
            }
            Action::Settings => self.go(Screen::Settings),
            Action::Developer => {
                #[cfg(target_os = "android")]
                crate::android::developer_options();
            }
            Action::Background => {
                #[cfg(target_os = "android")]
                crate::android::ask_background();
            }
            Action::Next(i) => { let (name, all) = CHOICES[i]; settings::next(name, all); if i < 5 || name == "driver" { self.next_start(); } }
            Action::Gpu(on) => { settings::set("gpu", if on { "" } else { "off" }); self.next_start(); }
            Action::Toggle(name) => { settings::set(name, if settings::get(name).is_none() { "on" } else { "" }); if name == "light" { self.next_start(); } }
            Action::Languages => self.go(Screen::Languages),
            Action::Language(i) => i18n::choose(i),
            Action::Root => { if !matches!(crate::root::access(), crate::root::Access::Yes(_)) { crate::root::check(); } self.go(Screen::Root); }
            Action::RootCheck => crate::root::check(),
            Action::RootBest => { let (cpu, gpu) = crate::root::wanted(); for n in ["clock", "gpu_clock"] { settings::set(n, if cpu != 0 && gpu != 0 { "" } else { "full" }); } }
            Action::RootLimit => crate::root::lift_limit(),
            Action::RootApps => crate::root::close_apps(),
            Action::SkipSetup => { std::thread::spawn(|| apk::setup(true)); self.act(Action::Resume); self.up.target = 0.0; }
            Action::Back => self.go(if matches!(self.screen, Screen::Languages | Screen::Root) { Screen::Settings } else { Screen::Home }),
            Action::ShareLog => {
                self.toast(tr!("Collecting the logs…"));
                let device = crate::logs::device(&self.gpu).join("\n");
                std::thread::spawn(move || {
                    apk::crashes();
                    #[cfg(target_os = "android")]
                    crate::android::share_logs(&device);
                    #[cfg(not(target_os = "android"))]
                    println!("{device}");
                });
            }
            Action::No => { self.confirm = None; self.dlg.target = 0.0; }
            Action::Yes => {
                match self.confirm.take() {
                    Some(Confirm::Stop) => { machine::stop(); self.act(Action::Hide); }
                    Some(Confirm::Remove) => if let Some(o) = self.oses.get(self.chosen) { system::remove(&o.dir); self.reload(None); self.go(Screen::Home); },
                    None => {}
                }
                self.dlg.target = 0.0;
            }
        }
    }
    fn next_start(&mut self) { if machine::state() == State::On { self.toast(tr!("From the next start of the ROM")); } }

    // ---------- Drawing ----------

    pub fn build(&mut self, d: &mut Draw) {
        self.hits.clear();
        d.alpha = self.trans.x.clamp(0.0, 1.0);
        match self.screen {
            Screen::Home => self.home(d),
            Screen::Page => self.page(d),
            Screen::Settings => self.settings(d),
            Screen::Languages => self.languages(d),
            Screen::Root => self.root(d),
            Screen::Rom => self.rom(d),
        }
        d.alpha = 1.0;
        if self.up.x > 0.002 { self.sheet(d); }
        if self.dlg.x > 0.005 || self.confirm.is_some() { self.dialog(d); }
        d.top_alpha = 1.0;
        if let Some((t, left)) = self.toast.clone() {
            let th = theme();
            d.top_alpha = (left / 0.25).min(1.0);
            let lines = d.wrap(14.0, FontW::Medium, &t, self.w - 96.0);
            let w = lines.iter().map(|l| d.measure(14.0, FontW::Medium, l)).fold(0.0, f32::max) + 44.0;
            let h = 24.0 + 20.0 * lines.len() as f32;
            let (x, y) = ((self.w - w) / 2.0, self.h - self.bottom - 100.0 - h);
            d.shadow(Layer::Top, x, y + 3.0, w, h, 22.0, 10.0, rgba(0x000000, 0.25));
            d.rect(Layer::Top, x, y, w, h, 22.0, rgba(if th.bg == 0 { 0x3A3A3D } else { 0xFFFFFF }, 1.0));
            for (i, l) in lines.iter().enumerate() { d.text_center(Layer::Top, self.w / 2.0, y + 13.0 + 20.0 * i as f32, 14.0, FontW::Medium, rgba(th.ink, 1.0), l); }
            d.top_alpha = 1.0;
        }
    }

    fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, a: Action) { if a != Action::None { self.hits.push(Hit { x, y, w, h, a }); } }
    fn down(&self, a: Action) -> f32 { if self.pressed == a && a != Action::None { self.press.x.clamp(0.0, 1.0) } else { 0.0 } }
    /// The column that the pages use: all of a phone's width, the middle of a wider screen.
    fn column(&self) -> (f32, f32) { let w = (self.w - 20.0).min(560.0); ((self.w - w) / 2.0, w) }
    fn card(&self, d: &mut Draw, x: f32, y: f32, w: f32, h: f32) { d.rect(Layer::Scene, x, y, w, h, 26.0, rgba(theme().card, 1.0)); }
    /// Whether this ROM runs now.
    fn runs(&self, i: usize) -> bool { machine::state() == State::On && self.oses.get(i).is_some_and(|o| o.dir == self.running) }

    /// A filled button. One UI's shrinks a little under the finger.
    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, d: &mut Draw, l: Layer, x: f32, y: f32, w: f32, h: f32, label: &str, icon: &'static str, fill: u32, c: u32, a: Action) {
        self.hit(x, y, w, h, a);
        let (p, off) = (self.down(a), a == Action::None);
        let k = 1.0 - 0.035 * p;
        d.rect(l, x + w * (1.0 - k) / 2.0, y + h * (1.0 - k) / 2.0, w * k, h * k, h * k / 2.0, mix(rgba(fill, if off { 0.45 } else { 1.0 }), rgba(0x000000, 1.0), 0.15 * p));
        let px = if h > 48.0 { 17.0 } else { 15.0 };
        let c = rgba(c, if off { 0.55 } else { 1.0 });
        if icon.is_empty() { d.fit_center(l, x + w / 2.0, y + (h - px - 4.0) / 2.0, px, FontW::Bold, c, label, w - 28.0); }
        else { d.labelled(l, x + w / 2.0, y + (h - px - 3.0) / 2.0, w, px, icon, px + 3.0, c, label); }
    }

    /// An icon alone, in a round field that a finger lights up.
    #[allow(clippy::too_many_arguments)]
    fn round(&mut self, d: &mut Draw, x: f32, y: f32, size: f32, icon: &'static str, back: [f32; 4], c: u32, a: Action) {
        d.rect(Layer::Scene, x, y, size, size, size / 2.0, back);
        let p = self.down(a);
        if p > 0.01 { d.rect(Layer::Scene, x, y, size, size, size / 2.0, rgba(0x808080, 0.3 * p)); }
        let i = size * 0.5;
        d.icon(Layer::Scene, icon, x + (size - i) / 2.0, y + (size - i) / 2.0, i, rgba(c, 1.0));
        self.hit(x - 2.0, y - 2.0, size + 4.0, size + 4.0, a);
    }

    /// The bar of a page: back, and its title. Drawn last, it stays while the page scrolls under it.
    fn title(&mut self, d: &mut Draw, t: &str) {
        let (x, w) = self.column();
        let th = theme();
        d.rect(Layer::Scene, 0.0, 0.0, self.w, self.top + 60.0, 0.0, rgba(th.bg, 1.0));
        d.grad(Layer::Scene, 0.0, self.top + 60.0, self.w, 14.0, 0.0, rgba(th.bg, 1.0), rgba(th.bg, 0.0));
        self.round(d, x + 6.0, self.top + 9.0, 42.0, "chevron-left", rgba(th.bg, 0.0), th.ink, Action::Back);
        d.fit(Layer::Scene, x + 56.0, self.top + 17.0, 22.0, FontW::Bold, rgba(th.ink, 1.0), t, w - 72.0);
    }
    fn begin(&self) -> f32 { self.top + 70.0 - self.scroll[self.screen as usize].y }

    /// `y`: where the page ends; `foot`: what is pinned over its lower end.
    fn end(&mut self, y: f32, foot: f32) { let s = &mut self.scroll[self.screen as usize]; s.max = (y + s.y - (self.h - self.bottom - foot)).max(0.0); }

    fn bar(&self, d: &mut Draw, l: Layer, x: f32, y: f32, w: f32, k: f32) {
        d.rect(l, x, y, w, 6.0, 3.0, rgba(theme().track, 0.5));
        d.rect(l, x, y, (w * k).max(6.0), 6.0, 3.0, rgba(theme().green, 1.0));
    }

    /// A card of Home, as high as there is room for.
    fn card_size(&self) -> (f32, f32) {
        let h = (self.h - self.top - self.bottom - 76.0 - 52.0).max(260.0);
        let w = (self.w * 0.76).min(400.0).min(h * 0.72);
        (w, h.min(w * 1.95))
    }

    fn home(&mut self, d: &mut Draw) {
        let th = theme();
        d.logo(Layer::Scene, 24.0, self.top + 19.0, 36.0);
        let x = 72.0 + d.text(Layer::Scene, 72.0, self.top + 21.0, 25.0, FontW::Bold, rgba(th.ink, 1.0), "Andro");
        d.text(Layer::Scene, x, self.top + 21.0, 25.0, FontW::Bold, rgba(th.green, 1.0), "Gsi");
        self.round(d, self.w - 62.0, self.top + 15.0, 44.0, "settings", rgba(th.bg, 0.0), th.ink, Action::Settings);
        let (w, h) = self.card_size();
        let room = self.h - self.top - self.bottom - 76.0 - 44.0;
        let y = self.top + 76.0 + (room - h) / 2.0;
        let n = self.oses.len();
        for i in 0..=n {
            let off = i as f32 - self.row.x;
            let near = off.abs().min(1.0);
            // Those beside the middle one stand back a little.
            let k = 1.0 - 0.07 * near;
            let cx = self.w / 2.0 + off * (w + 14.0) - off.signum() * near * w * 0.03;
            let (cw, ch) = (w * k, h * k);
            let (x, y) = (cx - cw / 2.0, y + (h - ch) / 2.0);
            if x > self.w || x + cw < 0.0 { continue; }
            if i < n { self.rom_card(d, i, x, y, cw, ch, 1.0 - 0.35 * near); } else { self.import_card(d, i, x, y, cw, ch); }
        }
        // Where in the row this is.
        for i in 0..=n {
            let k = 1.0 - (i as f32 - self.row.x).abs().min(1.0);
            let dw = 7.0 + 13.0 * k;
            let x = self.w / 2.0 + (i as f32 - n as f32 / 2.0) * 15.0 - dw / 2.0;
            d.rect(Layer::Scene, x + (self.row.x - i as f32).clamp(-1.0, 1.0) * -6.0, y + h + 20.0, dw, 7.0, 3.5, mix(rgba(th.track, 1.0), rgba(th.green, 1.0), k));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rom_card(&mut self, d: &mut Draw, i: usize, x: f32, y: f32, w: f32, h: f32, light: f32) {
        let (name, sub) = { let o = &self.oses[i]; (o.name.clone(), [o.version(), &gb(o.size)].iter().filter(|t| !t.is_empty()).map(|t| if t.len() < 4 { format!("Android {t}") } else { t.to_string() }).collect::<Vec<_>>().join(" · ")) };
        let run = self.runs(i);
        let p = self.down(Action::Open(i));
        self.hit(x, y, w, h, Action::Open(i));
        d.cover(Layer::Scene, i, x, y, w, h, 28.0, light * (1.0 - 0.12 * p));
        // The words stand on a shade, whatever the picture is.
        d.shade(Layer::Scene, x, y, w, h, 28.0, 1.0 - 190.0 / h, 0.75);
        d.ring(Layer::Scene, x, y, w, h, 28.0, 1.0, rgba(WHITE, 0.16));
        let state = if run && machine::stage() == machine::HOME { tr!("Running") } else if run { tr!("Starting") } else { tr!("Ready") };
        let cw = d.measure(14.0, FontW::Bold, state) + 44.0;
        d.rect(Layer::Scene, x + 14.0, y + 14.0, cw, 36.0, 18.0, rgba(0x101012, 0.62));
        d.rect(Layer::Scene, x + 28.0, y + 28.0, 8.0, 8.0, 4.0, rgba(if run { GREEN } else { WHITE }, 1.0));
        d.text(Layer::Scene, x + 44.0, y + 23.0, 14.0, FontW::Bold, rgba(WHITE, 1.0), state);
        self.round(d, x + w - 50.0, y + 14.0, 36.0, "ellipsis-vertical", rgba(0x101012, 0.62), WHITE, Action::Edit(i));
        let tw = w - 40.0 - 68.0;
        let lines = d.wrap(25.0, FontW::Bold, &name, tw);
        let two = lines.len() > 1;
        for (j, l) in lines.iter().take(2).enumerate() { d.fit(Layer::Scene, x + 20.0, y + h - if two { 102.0 } else { 74.0 } + 29.0 * j as f32, 25.0, FontW::Bold, rgba(WHITE, 1.0), l, tw); }
        d.fit(Layer::Scene, x + 20.0, y + h - 39.0, 14.0, FontW::Medium, rgba(WHITE, 0.86), &sub, tw);
        let a = if run { Action::Resume } else if machine::state() == State::On || system::busy() { Action::None } else { Action::Play(i) };
        if a != Action::None { self.round(d, x + w - 72.0, y + h - 72.0, 54.0, if run { "smartphone" } else { "play" }, rgba(theme().button, 1.0), WHITE, a); }
    }

    /// The last card: it brings a ROM in, and each number on it is a count of bytes that were read and written.
    fn import_card(&mut self, d: &mut Draw, i: usize, x: f32, y: f32, w: f32, h: f32) {
        let th = theme();
        let phase = system::phase();
        d.rect(Layer::Scene, x, y, w, h, 28.0, rgba(th.card, 1.0));
        let (tx, tw, cx) = (x + 24.0, w - 48.0, x + w / 2.0);
        if let Phase::Unpacking { done, total } | Phase::Verifying { done, total } = phase {
            self.hit(x, y, w, h, Action::Open(i));
            let k = done as f32 / total.max(1) as f32;
            let my = y + h * 0.34;
            d.text_center(Layer::Scene, cx, my, 58.0, FontW::Bold, rgba(th.green, 1.0), &format!("{:.0}%", (k * 100.0).floor()));
            let what = if matches!(phase, Phase::Verifying { .. }) { tr!("Checking") } else { tr!("Unpacking") };
            d.text_center(Layer::Scene, cx, my + 74.0, 15.0, FontW::Bold, rgba(th.ink, 1.0), what);
            self.bar(d, Layer::Scene, tx, my + 108.0, tw, k);
            d.fit_center(Layer::Scene, cx, my + 126.0, 14.0, FontW::Medium, rgba(th.muted, 1.0), &format!("{} / {}", gb(done), gb(total)), tw);
            d.fit_center(Layer::Scene, cx, y + 26.0, 14.0, FontW::Medium, rgba(th.muted, 1.0), &system::name(), tw);
            return self.button(d, Layer::Scene, tx, y + h - 72.0, tw, 48.0, tr!("Cancel"), "", if th.bg == 0 { 0x2F2F32 } else { 0xE6E7EA }, th.ink, Action::Cancel);
        }
        let failed = if let Phase::Failed(e) = &phase { Some(i18n::translated(e).to_string()) } else { None };
        let (icon, c) = if failed.is_some() { ("circle-alert", th.red) } else { ("plus", th.green) };
        self.hit(x, y, w, h, Action::Pick);
        let my = y + h * 0.24;
        d.rect(Layer::Scene, cx - 40.0, my, 80.0, 80.0, 40.0, rgba(c, 0.14));
        d.icon(Layer::Scene, icon, cx - 19.0, my + 21.0, 38.0, rgba(c, 1.0));
        d.fit_center(Layer::Scene, cx, my + 100.0, 23.0, FontW::Bold, rgba(th.ink, 1.0), if failed.is_some() { tr!("Not imported") } else { tr!("Import a ROM") }, tw);
        let t = failed.unwrap_or_else(|| tr!("A GSI for ARM64 as .zip, .img.xz or .img, Android 14 or newer. Your phone's own system stays as it is.").to_string());
        for (j, l) in d.wrap(14.0, FontW::Medium, &t, tw).iter().enumerate() { d.text_center(Layer::Scene, cx, my + 138.0 + 20.0 * j as f32, 14.0, FontW::Medium, rgba(th.muted, 1.0), l); }
        self.button(d, Layer::Scene, tx, y + h - 76.0, tw, 52.0, tr!("Pick a file"), "file-up", th.button, WHITE, Action::Pick);
    }

    /// One ROM: its picture, what this phone has for it, and what can be done with it.
    fn page(&mut self, d: &mut Draw) {
        let th = theme();
        let Some((name, about)) = self.oses.get(self.chosen).map(|o| (o.name.clone(), [o.about("ro.build.display.id").or(o.about("file")).unwrap_or("").to_string(), gb(o.size)].join(" · "))) else { return self.go(Screen::Home) };
        let (x, w) = self.column();
        let mut y = self.begin();
        let h = (w * 0.79).min(self.h * 0.42);
        d.cover(Layer::Scene, self.chosen, x, y, w, h, 28.0, 1.0);
        d.ring(Layer::Scene, x, y, w, h, 28.0, 1.0, rgba(WHITE, 0.14));
        self.hit(x, y, w, h, Action::Sheet(Sheet::Edit));
        y += h + 12.0;
        d.fit(Layer::Scene, x + 16.0, y, 13.5, FontW::Medium, rgba(th.muted, 1.0), &about, w - 32.0);
        y += 28.0;
        // The checks, two in a line; an odd last one takes all of it.
        let checks = self.checks.clone();
        let lines = checks.len().div_ceil(2) as f32;
        self.card(d, x, y, w, lines * 84.0 + 12.0);
        let half = (w - 28.0) / 2.0;
        for (i, c) in checks.iter().enumerate() {
            let last = i + 1 == checks.len() && i % 2 == 0;
            let (tx, ty, tw) = (x + 10.0 + (i % 2) as f32 * (half + 8.0), y + 10.0 + (i / 2) as f32 * 84.0, if last { w - 20.0 } else { half });
            d.rect(Layer::Scene, tx, ty, tw, 76.0, 18.0, rgba(if c.ok { th.tile_ok } else { th.tile_warn }, 1.0));
            d.icon(Layer::Scene, ["cpu", "memory-stick", "monitor-smartphone", "layers", "hard-drive"][i.min(4)], tx + 14.0, ty + 27.0, 22.0, rgba(if c.ok { th.green } else { th.amber }, 1.0));
            d.fit(Layer::Scene, tx + 48.0, ty + 18.0, 15.0, FontW::Bold, rgba(th.ink, 1.0), c.name, tw - 58.0);
            d.fit(Layer::Scene, tx + 48.0, ty + 40.0, 13.0, FontW::Medium, rgba(if c.ok { th.muted } else { th.amber }, 1.0), &c.value, tw - 58.0);
        }
        y += lines * 84.0 + 24.0;
        for (on, t, a) in [
            (androbios::process_limit(), tr!("Android ends an app that runs more than 32 programs, and a ROM runs over a hundred. Tap here, turn on \"Disable child process restrictions\" and come back."), Action::Developer),
            (androbios::paused_behind(), tr!("Android can pause the ROM while you use another app. Tap here to let AndroGsi run in the background."), Action::Background),
        ] {
            if !on { continue; }
            let h = d.wrap(14.0, FontW::Medium, t, w - 80.0).len() as f32 * 14.0 * 1.38 + 34.0;
            d.rect(Layer::Scene, x, y, w, h, 26.0, rgba(th.tile_warn, 1.0));
            d.icon(Layer::Scene, "triangle-alert", x + 20.0, y + 17.0, 22.0, rgba(th.amber, 1.0));
            d.para(Layer::Scene, x + 58.0, y + 17.0, 14.0, FontW::Medium, rgba(th.ink, 1.0), t, w - 80.0);
            self.hit(x, y, w, h, a);
            y += h + 12.0;
        }
        let run = self.runs(self.chosen);
        let mut rows = vec![Row::Value("pencil", tr!("Name and picture"), String::new(), Action::Sheet(Sheet::Edit)), Row::Value("package-plus", if apk::kind() == "HAP" { "HAP" } else { tr!("Install an APK") }, String::new(), Action::Sheet(Sheet::Apk))];
        if !run { rows.push(Row::Danger("trash-2", tr!("Delete this ROM"), Action::Remove)); }
        y = self.group(d, x, y, w, "", &rows, "");
        self.end(y + 8.0, 96.0);
        // What the page is for, always in reach.
        let (by, foot) = (self.h - self.bottom - 74.0, 104.0 + self.bottom);
        d.grad(Layer::Scene, 0.0, self.h - foot, self.w, foot, 0.0, rgba(th.bg, 0.0), rgba(th.bg, 0.95));
        let bw = (w - 60.0).min(340.0);
        let bx = (self.w - bw) / 2.0;
        if run {
            self.button(d, Layer::Scene, bx, by, bw * 0.62 - 5.0, 56.0, tr!("Open"), "smartphone", th.button, WHITE, Action::Resume);
            self.button(d, Layer::Scene, bx + bw * 0.62 + 5.0, by, bw * 0.38 - 5.0, 56.0, tr!("Stop"), "", if th.bg == 0 { 0x2F2F32 } else { 0xDFE0E4 }, th.red, Action::Stop);
        } else {
            let a = if machine::state() == State::On || system::busy() { Action::None } else { Action::Start };
            self.button(d, Layer::Scene, bx, by, bw, 56.0, &format!("{} {name}", tr!("Start")), "", th.button, WHITE, a);
        }
        self.title(d, &name);
    }

    fn settings(&mut self, d: &mut Draw) {
        let (x, w) = self.column();
        let y = self.begin();
        let get = |n: &str| settings::get(n).unwrap_or_default();
        let ram = settings::number("ram").map_or(tr!("Auto").to_string(), |g| format!("{g} GB"));
        let cpus = settings::number("cpus").map_or(tr!("All").to_string(), |n| n.to_string());
        let gpu = settings::accelerated() && crate::virgl::offered();
        let quality = format!("{} · {}p", match &get("quality")[..] { "low" => tr!("Low"), "high" => tr!("Sharp"), _ => tr!("Standard") }, settings::screen().0);
        let size = match &get("interface")[..] { "small" => tr!("Small"), "large" => tr!("Large"), _ => tr!("Normal") };
        let mut rows = vec![
            Row::Switch("play", tr!("Fewer animations, no blur"), !get("light").is_empty(), Action::Toggle("light")),
            Row::Value("memory-stick", tr!("RAM for the ROM"), ram, Action::Next(0)),
            Row::Value("cpu", tr!("CPU cores"), cpus, Action::Next(1)),
            Row::Switch("monitor-smartphone", tr!("Draw with the phone's GPU"), gpu, if crate::virgl::offered() { Action::Gpu(!gpu) } else { Action::None }),
            Row::Value("shield-check", tr!("Root"), if crate::root::wanted() != (0, 0) { tr!("On") } else { tr!("CPU and GPU clocks, process limit") }.into(), Action::Root),
        ];
        // Only where it can change something.
        if gpu && crate::virgl::turnip_offered(&self.gpu) { rows.insert(4, Row::Value("cpu", tr!("GPU driver"), if get("driver").is_empty() { tr!("The phone's own") } else { "Turnip" }.into(), Action::Next(7))); }
        let y = self.group(d, x, y, w, tr!("Speed"), &rows, "");
        let y = self.group(d, x, y, w, tr!("Display"), &[
            Row::Value("image", tr!("Rendering quality"), quality, Action::Next(2)),
            Row::Value("smartphone", tr!("Interface size"), size.into(), Action::Next(3)),
            Row::Value("refresh-cw", tr!("Refresh rate"), format!("{} Hz", settings::hz()), Action::Next(4)),
        ], tr!("A lower quality and refresh rate make a slow phone faster. For the next start of the ROM."));
        let y = self.group(d, x, y, w, tr!("While a ROM runs"), &[
            Row::Switch("gauge", tr!("Frame rate"), !get("fps").is_empty(), Action::Toggle("fps")),
            Row::Switch("layers", tr!("Floating window"), !get("float").is_empty(), Action::Toggle("float")),
        ], tr!("The floating window keeps the ROM in view, and running, when you leave AndroGsi."));
        let y = self.group(d, x, y, w, tr!("App"), &[
            Row::Value("languages", tr!("Language"), i18n::name().into(), Action::Languages),
            Row::Value("scroll-text", tr!("Share the log"), String::new(), Action::ShareLog),
        ], tr!("One zip with all logs and the ROM's crash reports. None of your files are in it."));
        d.text_center(Layer::Scene, self.w / 2.0, y + 4.0, 13.0, FontW::Medium, rgba(theme().muted, 1.0), &format!("AndroGsi {} · {} · GPL-3.0", crate::VERSION, crate::build()));
        self.end(y + 40.0, 0.0);
        self.title(d, tr!("Settings"));
    }

    fn languages(&mut self, d: &mut Draw) {
        let (x, w) = self.column();
        let y = self.begin();
        let now = i18n::chosen();
        let rows: Vec<Row> = std::iter::once(tr!("As the phone")).chain(i18n::LANGS.iter().map(|l| l.name)).enumerate().map(|(i, n)| Row::Pick(n, i == now, Action::Language(i))).collect();
        let y = self.group(d, x, y, w, "", &rows, "");
        self.end(y + 20.0, 0.0);
        self.title(d, tr!("Language"));
    }

    /// All that needs root, after Androi's page of the same name.
    fn root(&mut self, d: &mut Draw) {
        use crate::root::{self, Access};
        let (x, w) = self.column();
        let y = self.begin();
        let access = root::access();
        let state = match &access { Access::Yes(name) => name.clone(), Access::No => tr!("Not given").into(), _ => tr!("Asking…").into() };
        let yes = matches!(access, Access::Yes(_));
        let why = if yes { "" } else if access == Access::No { tr!("This phone has no root, or AndroGsi may not use it. Allow AndroGsi in Magisk, KernelSU or APatch, then check again. ROMs run without root too.") } else { tr!("Answer the question of your root manager.") };
        let mut y = self.group(d, x, y, w, "", &[Row::Value("shield-check", tr!("Root access"), state, Action::None), Row::Value("refresh-cw", tr!("Check again"), String::new(), Action::RootCheck)], why);
        if yes {
            let want = root::wanted();
            let clock = |n: u32| [tr!("Auto"), tr!("Full"), tr!("Max")][n as usize].to_string();
            y = self.group(d, x, y, w, tr!("Speed"), &[
                Row::Switch("gauge", tr!("Fix lag"), want.0 != 0 && want.1 != 0, Action::RootBest),
                Row::Value("cpu", tr!("CPU clock"), clock(want.0), Action::Next(5)),
                Row::Value("monitor-smartphone", tr!("GPU clock"), clock(want.1), Action::Next(6)),
            ], tr!("Full takes away the cap that Android puts on the clock. Max also holds it at the top: more heat, less battery. Both only while a ROM runs. From 41 °C the clock steps down, and at 45 °C Android's own comes back."));
            let limit = androbios::process_limit();
            y = self.group(d, x, y, w, tr!("Memory and programs"), &[
                Row::Value("layers", tr!("Android's process limit"), if limit { tr!("Lift it") } else { tr!("Lifted") }.into(), if limit { Action::RootLimit } else { Action::None }),
                Row::Value("memory-stick", tr!("Close background apps"), String::new(), Action::RootApps),
            ], "");
            let (cpu, battery) = root::readings();
            y = self.group(d, x, y, w, tr!("Now"), &[Row::Value("cpu", tr!("CPU may run at"), cpu, Action::None), Row::Value("info", tr!("Battery"), battery, Action::None)], "");
        }
        self.end(y + 20.0, 0.0);
        self.title(d, tr!("Root"));
    }

    /// A list in a card, with its title above and a word on it below.
    #[allow(clippy::too_many_arguments)]
    fn group(&mut self, d: &mut Draw, x: f32, mut y: f32, w: f32, title: &str, rows: &[Row], note: &str) -> f32 {
        let th = theme();
        if !title.is_empty() { d.text(Layer::Scene, x + 16.0, y, 14.0, FontW::Bold, rgba(th.muted, 1.0), title); y += 28.0; }
        const H: f32 = 62.0;
        self.card(d, x, y, w, rows.len() as f32 * H);
        for (i, r) in rows.iter().enumerate() {
            let ry = y + H * i as f32;
            let (icon, t, a, c) = match r { Row::Value(i, t, _, a) => (*i, *t, *a, th.ink), Row::Switch(i, t, _, a) => (*i, *t, *a, th.ink), Row::Danger(i, t, a) => (*i, *t, *a, th.red), Row::Pick(t, on, a) => (if *on { "circle-check" } else { "" }, *t, *a, th.ink) };
            let p = self.down(a);
            if p > 0.01 { d.rect(Layer::Scene, x + 4.0, ry + 3.0, w - 8.0, H - 6.0, 22.0, rgba(0x808080, 0.18 * p)); }
            if !icon.is_empty() { d.icon(Layer::Scene, icon, x + 20.0, ry + 20.0, 22.0, rgba(if matches!(r, Row::Pick(..)) { th.green } else if c == th.ink { th.icon } else { c }, 1.0)); }
            let (tx, tw) = (x + 58.0, w - 58.0 - if matches!(r, Row::Switch(..)) { 78.0 } else { 20.0 });
            let v = if let Row::Value(_, _, v, _) = r { v.as_str() } else { "" };
            d.fit(Layer::Scene, tx, ry + if v.is_empty() { 20.0 } else { 11.0 }, 17.0, FontW::Medium, rgba(c, 1.0), t, tw);
            if !v.is_empty() { d.fit(Layer::Scene, tx, ry + 34.0, 13.5, FontW::Medium, rgba(th.green, 1.0), v, tw); }
            if let Row::Switch(_, _, on, _) = r {
                let (sx, sy) = (x + w - 64.0, ry + 19.0);
                d.rect(Layer::Scene, sx, sy, 44.0, 24.0, 12.0, rgba(if *on { th.button } else { th.track }, if a == Action::None { 0.5 } else { 1.0 }));
                d.rect(Layer::Scene, sx + if *on { 22.0 } else { 2.0 }, sy + 2.0, 20.0, 20.0, 10.0, rgba(WHITE, 1.0));
            }
            if i + 1 < rows.len() { d.rect(Layer::Scene, x + 58.0, ry + H - 0.5, w - 78.0, 1.0, 0.0, rgba(th.line, 1.0)); }
            self.hit(x, ry, w, H, a);
        }
        y += rows.len() as f32 * H + 10.0;
        if note.is_empty() { return y + 4.0; }
        y + d.para(Layer::Scene, x + 16.0, y, 13.0, FontW::Medium, rgba(th.muted, 1.0), note, w - 32.0) + 26.0
    }

    /// The ROM's own screen on all of the phone; before its first picture, the logo, breathing.
    fn rom(&mut self, d: &mut Draw) {
        let on = machine::state() == State::On;
        d.f.clear = rgba(0x000000, 1.0);
        if on && shown() { d.screen(self.picture()); }
        else {
            let size = (self.w * 0.34).min(150.0);
            let s = size * (1.0 + 0.012 * (self.time * 2.2).sin());
            let y = if self.up.target > 0.0 { self.h - self.sheet_h() } else { self.h * 0.8 } / 2.0;
            d.logo(Layer::Scene, (self.w - s) / 2.0, y - s / 2.0, s);
        }
        // As Androi shows it.
        if settings::get("fps").is_some() && on && shown() {
            let t = crate::speed::LINE.lock().unwrap().clone();
            let tw = d.measure(11.0, FontW::Medium, &t);
            if !t.is_empty() {
                d.rect(Layer::Top, 24.0, self.h - 9.0 - 18.0, tw + 16.0, 18.0, 9.0, rgba(0x000000, 0.55));
                d.text(Layer::Top, 32.0, self.h - 9.0 - 15.5, 11.0, FontW::Medium, rgba(WHITE, 1.0), &t);
            }
        }
        // A floating window has no room for it, and takes no touch.
        if self.w < 260.0 { return; }
        // The way to the sheet. It keeps to the edge, out of the way of the ROM's own buttons.
        if self.up.target > 0.0 { return; }
        let (w, h) = (22.0, 72.0);
        let (x, y) = (self.w - 12.0, self.h * 0.30);
        d.rect(Layer::Top, x, y, w, h, 11.0, rgba(0x2C2C2E, 0.55));
        d.rect(Layer::Top, x + 4.0, y + 22.0, 3.5, 28.0, 1.75, rgba(WHITE, 0.85));
        self.hit(x - 16.0, y - 8.0, w + 14.0, h + 16.0, Action::Sheet(Sheet::Boot));
    }

    fn sheet_h(&self) -> f32 { match self.sheet { Sheet::Boot => (self.h * 0.66).clamp(420.0, 640.0), Sheet::Apk => 330.0, Sheet::Edit => 390.0 } }

    /// One UI's sheet: a card that stands free over the lower edge. It is drawn over everything, and takes every touch while it is open.
    fn sheet(&mut self, d: &mut Draw) {
        let (h, k) = (self.sheet_h(), self.up.x.clamp(0.0, 1.04));
        let w = (self.w - 20.0).min(560.0);
        let (x, y) = ((self.w - w) / 2.0, self.h - (h + self.bottom + 10.0) * k);
        self.hits.clear();
        if self.up.target > 0.0 { self.hit(0.0, 0.0, self.w, self.h, Action::CloseSheet); self.hits.push(Hit { x, y, w, h, a: Action::None }); }
        d.top_alpha = 1.0;
        d.rect(Layer::Top, 0.0, 0.0, self.w, self.h, 0.0, rgba(0x000000, 0.5 * k.min(1.0)));
        d.rect(Layer::Top, x, y, w, h, 30.0, rgba(if theme().bg == 0 { 0x1F1F22 } else { 0xFCFCFD }, 1.0));
        d.rect(Layer::Top, self.w / 2.0 - 18.0, y + 9.0, 36.0, 4.0, 2.0, rgba(theme().track, 1.0));
        let (x, y, w, h) = (x + 24.0, y + 30.0, w - 48.0, h - 50.0);
        match self.sheet { Sheet::Boot => self.boot_sheet(d, x, y, w, h), Sheet::Apk => self.apk_sheet(d, x, y, w, h), Sheet::Edit => self.edit_sheet(d, x, y, w, h) }
    }

    /// Buttons side by side at the end of a sheet; the last is the one that is meant.
    fn sheet_buttons(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, list: &[(&str, &'static str, Action)]) {
        let th = theme();
        let bw = (w - 8.0 * (list.len() as f32 - 1.0)) / list.len() as f32;
        for (i, (t, icon, a)) in list.iter().enumerate() {
            let (fill, c) = if *a == Action::Stop { (if th.bg == 0 { 0x3A2526 } else { 0xFBE4E3 }, th.red) } else if i + 1 == list.len() { (th.button, WHITE) } else { (if th.bg == 0 { 0x343438 } else { 0xE9EAED }, th.ink) };
            self.button(d, Layer::Top, x + (bw + 8.0) * i as f32, y, bw, 48.0, t, icon, fill, c, *a);
        }
        if self.up.target == 0.0 { self.hits.clear(); }
    }

    /// A ROM's name and its picture.
    fn edit_sheet(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, h: f32) {
        let th = theme();
        let Some((name, own)) = self.oses.get(self.chosen).map(|o| (o.name.clone(), o.path().join("cover.png").exists())) else { return };
        d.text(Layer::Top, x, y, 21.0, FontW::Bold, rgba(th.ink, 1.0), tr!("Name and picture"));
        let (pw, ph) = (118.0, 177.0);
        let py = y + 44.0;
        d.cover(Layer::Top, self.chosen, x, py, pw, ph, 20.0, 1.0);
        self.hit(x, py, pw, ph, Action::Picture);
        let (tx, tw) = (x + pw + 18.0, w - pw - 18.0);
        d.text(Layer::Top, tx, py + 2.0, 13.0, FontW::Medium, rgba(th.muted, 1.0), tr!("Name of the ROM"));
        let field = if th.bg == 0 { 0x2B2B2F } else { 0xF0F1F3 };
        d.rect(Layer::Top, tx, py + 24.0, tw, 48.0, 16.0, mix(rgba(field, 1.0), rgba(0x808080, 1.0), 0.2 * self.down(Action::Name)));
        d.fit(Layer::Top, tx + 14.0, py + 37.0, 16.0, FontW::Bold, rgba(th.ink, 1.0), &name, tw - 52.0);
        d.icon(Layer::Top, "pencil", tx + tw - 32.0, py + 39.0, 18.0, rgba(th.green, 1.0));
        self.hit(tx, py + 24.0, tw, 48.0, Action::Name);
        d.text(Layer::Top, tx, py + 86.0, 13.0, FontW::Medium, rgba(th.muted, 1.0), tr!("Picture"));
        let soft = if th.bg == 0 { 0x343438 } else { 0xE9EAED };
        self.button(d, Layer::Top, tx, py + 108.0, tw, 42.0, tr!("Pick a picture"), "image", soft, th.ink, Action::Picture);
        if own {
            d.fit(Layer::Top, tx + 4.0, py + 158.0, 13.5, FontW::Bold, rgba(th.green, 1.0), tr!("Use AndroGsi's picture"), tw - 4.0);
            self.hit(tx, py + 152.0, tw, 30.0, Action::NoPicture);
        }
        let run = self.runs(self.chosen);
        let mut list = vec![(tr!("Done"), "", Action::CloseSheet)];
        if !run && self.screen == Screen::Home { list.insert(0, (tr!("Delete"), "", Action::Remove)); }
        self.sheet_buttons(d, x, y + h - 48.0, w, &list);
    }

    fn boot_sheet(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, h: f32) {
        let th = theme();
        let state = machine::state();
        let on = state == State::On;
        let stage = machine::stage();
        let names = [tr!("Kernel"), tr!("System"), tr!("Data"), tr!("Android"), tr!("Boot animation"), tr!("Home screen")];
        let (c, head) = match &state {
            State::Off => (th.muted, tr!("The ROM is off").to_string()),
            State::Ended(why) if why.is_empty() => (th.muted, tr!("The ROM is off").to_string()),
            State::Ended(_) => (th.red, tr!("The ROM stopped").to_string()),
            _ if stage == machine::HOME => (th.green, tr!("The ROM is running").to_string()),
            _ => (th.amber, format!("{} {}", tr!("Starting"), system::name())),
        };
        d.rect(Layer::Top, x, y + 8.0, 10.0, 10.0, 5.0, rgba(c, 1.0));
        let t = machine::seconds().map(|s| format!("{}:{:02}", s / 60, s % 60)).unwrap_or_default();
        let tw = d.measure(15.0, FontW::Medium, &t);
        d.text(Layer::Top, x + w - tw, y + 4.0, 15.0, FontW::Medium, rgba(th.muted, 1.0), &t);
        d.fit(Layer::Top, x + 20.0, y, 21.0, FontW::Bold, rgba(th.ink, 1.0), &head, w - 32.0 - tw);
        // One bar for each part of the start, lit by what the ROM itself reported.
        let (n, gap) = (names.len(), 5.0);
        let one = (w - gap * (n as f32 - 1.0)) / n as f32;
        for i in 0..n {
            let a = if i < stage as usize { 1.0 } else if on && i == stage as usize { 0.35 + 0.25 * (self.time * 4.0).sin() } else { 0.0 };
            let bx = x + (one + gap) * i as f32;
            d.rect(Layer::Top, bx, y + 40.0, one, 5.0, 2.5, rgba(th.track, 0.55));
            if a > 0.0 { d.rect(Layer::Top, bx, y + 40.0, one, 5.0, 2.5, rgba(th.green, a)); }
        }
        let doing = names[(stage as usize).min(n - 1)];
        let setup = on && apk::SETUP.load(std::sync::atomic::Ordering::Relaxed);
        if setup {
            let t = tr!("Skip it");
            let tw = d.measure(14.0, FontW::Bold, t);
            d.text(Layer::Top, x + w - tw, y + 54.0, 14.0, FontW::Bold, rgba(th.green, 1.0), t);
            self.hit(x + w - tw - 14.0, y + 42.0, tw + 28.0, 38.0, Action::SkipSetup);
        }
        d.fit(Layer::Top, x, y + 54.0, 14.0, FontW::Bold, rgba(th.ink, 1.0), &if setup { tr!("The ROM's first setup waits for you").to_string() } else if stage == machine::HOME { tr!("Reached the home screen").to_string() } else { format!("{}/{n} · {doing}", (stage as usize + 1).min(n)) }, w);
        let gpu = machine::renderer().unwrap_or_else(|| tr!("not told yet").into());
        let soft = gpu.contains("SwiftShader") || gpu.contains("llvmpipe");
        d.fit(Layer::Top, x, y + 75.0, 13.0, FontW::Medium, rgba(if soft { th.amber } else { th.muted }, 1.0), &format!("{}: {gpu}", tr!("Graphics")), w);
        let slow = machine::engine_failed().is_some();
        if slow { d.fit(Layer::Top, x, y + 94.0, 13.0, FontW::Medium, rgba(th.amber, 1.0), tr!("The fast engine failed on this phone. The usual one is in use."), w); }
        // The log, its newest line last.
        let top = if slow { 121.0 } else { 102.0 };
        let (ly, line) = (y + top, 13.5);
        let lh = h - top - 48.0 - 14.0;
        d.rect(Layer::Top, x - 6.0, ly, w + 12.0, lh, 18.0, rgba(0x0E0E10, 1.0));
        let (rows, cols) = (((lh - 18.0) / line) as usize, ((w - 12.0) / d.measure(9.0, FontW::Mono, "0")) as usize);
        {
            let all = machine::CONSOLE.lock().unwrap();
            for (i, l) in all[all.len().saturating_sub(rows)..].iter().enumerate() {
                let bad = l.contains("panic") || l.contains("Fatal") || l.contains("FATAL");
                let l: String = l.chars().take(cols).collect();
                d.text(Layer::Top, x + 4.0, ly + 9.0 + line * i as f32, 9.0, FontW::Mono, rgba(if bad { 0xFF7A75 } else if l.contains("androgsi") { GREEN } else { 0xC4C4C9 }, 1.0), &l);
            }
        }
        let by = ly + lh + 14.0;
        if on {
            let a = if self.screen == Screen::Rom { (tr!("Exit"), "", Action::Hide) } else { (tr!("Open"), "", Action::Resume) };
            self.sheet_buttons(d, x, by, w, &[(tr!("Stop"), "", Action::Stop), (apk::kind(), "package-plus", Action::Sheet(Sheet::Apk)), a]);
        } else {
            let start = if self.oses.get(self.chosen).is_none() { Action::None } else { Action::Start };
            self.sheet_buttons(d, x, by, w, &[(tr!("Share the log"), "", Action::ShareLog), (tr!("Start"), "play", start)]);
        }
    }

    fn apk_sheet(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, h: f32) {
        let th = theme();
        d.text(Layer::Top, x, y, 21.0, FontW::Bold, rgba(th.ink, 1.0), &tr!("Install an APK").replace("APK", apk::kind()));
        let (state, ready) = (apk::state(), apk::ready());
        let (icon, c, t, sub) = match &state {
            apk::State::Sending { name, .. } => ("package", th.green, name.clone(), tr!("Going into the ROM").to_string()),
            apk::State::Installing(name) => ("package", th.green, name.clone(), tr!("The ROM installs it").to_string()),
            apk::State::Done(name) => ("circle-check", th.green, name.clone(), tr!("Installed. It is among the ROM's apps.").to_string()),
            apk::State::Failed(e) => ("circle-x", th.red, tr!("Not installed").to_string(), i18n::translated(e).to_string()),
            _ if ready => ("package-plus", th.green, tr!("The ROM is ready for APKs").to_string(), tr!("Pick an ARM64 APK from this phone.").to_string()),
            _ if machine::state() == State::On => ("info", th.amber, tr!("The ROM still starts").to_string(), tr!("APKs can go in once it is at its home screen.").to_string()),
            _ => ("info", th.muted, tr!("The ROM is off").to_string(), tr!("Start it first. APKs go into the running ROM.").to_string()),
        };
        let (t, sub) = (if matches!(state, apk::State::Idle) { t.replace("APK", apk::kind()) } else { t }, sub.replace("APK", apk::kind()));
        d.rect(Layer::Top, x - 6.0, y + 42.0, w + 12.0, h - 42.0 - 48.0 - 16.0, 22.0, rgba(if th.bg == 0 { 0x2B2B2F } else { 0xF0F1F3 }, 1.0));
        d.rect(Layer::Top, x + 8.0, y + 58.0, 48.0, 48.0, 24.0, rgba(c, 0.15));
        d.icon(Layer::Top, icon, x + 20.0, y + 70.0, 24.0, rgba(c, 1.0));
        d.fit(Layer::Top, x + 70.0, y + 60.0, 16.0, FontW::Bold, rgba(th.ink, 1.0), &t, w - 78.0);
        // The ROM's own words can be long: four lines of them are enough to know what is wrong.
        for (i, l) in d.wrap(13.0, FontW::Medium, &sub, w - 78.0).iter().take(4).enumerate() { d.text(Layer::Top, x + 70.0, y + 83.0 + 18.0 * i as f32, 13.0, FontW::Medium, rgba(th.muted, 1.0), l); }
        if let apk::State::Sending { done, total, .. } = state {
            self.bar(d, Layer::Top, x + 8.0, y + 124.0, w - 16.0, done as f32 / total.max(1) as f32);
            d.text(Layer::Top, x + 8.0, y + 138.0, 13.0, FontW::Medium, rgba(th.muted, 1.0), &format!("{:.1} / {:.1} MB", done as f64 / 1e6, total as f64 / 1e6));
        }
        let pick = if ready && !apk::busy() { Action::PickApk } else { Action::None };
        self.sheet_buttons(d, x, y + h - 48.0, w, &[(tr!("Close"), "", Action::CloseSheet), (&tr!("Pick an APK").replace("APK", apk::kind()), "file-up", pick)]);
    }

    /// One UI's question: a card over the lower edge, its answers in words.
    fn dialog(&mut self, d: &mut Draw) {
        let th = theme();
        let k = self.dlg.x.clamp(0.0, 1.0);
        let (title, msg, yes) = match self.asked {
            Confirm::Remove => (tr!("Delete this ROM?"), tr!("Its apps and data in AndroGsi go too. Your zip stays."), tr!("Delete")),
            Confirm::Stop => (tr!("Stop the ROM?"), tr!("What is not saved in it is lost, as when a battery is pulled out."), tr!("Stop")),
        };
        if self.confirm.is_some() { self.hits.clear(); self.hit(0.0, 0.0, self.w, self.h, Action::No); }
        d.top_alpha = k;
        d.rect(Layer::Top, 0.0, 0.0, self.w, self.h, 0.0, rgba(0x000000, 0.5));
        let w = (self.w - 20.0).min(420.0);
        let lines = d.wrap(15.0, FontW::Medium, msg, w - 48.0);
        let h = 138.0 + 21.0 * lines.len() as f32;
        let (x, y) = ((self.w - w) / 2.0, self.h - self.bottom - 10.0 - h + 40.0 * (1.0 - k));
        d.rect(Layer::Top, x, y, w, h, 30.0, rgba(if th.bg == 0 { 0x252528 } else { 0xFCFCFD }, 1.0));
        d.fit(Layer::Top, x + 24.0, y + 22.0, 19.0, FontW::Bold, rgba(th.ink, 1.0), title, w - 48.0);
        for (i, l) in lines.iter().enumerate() { d.text(Layer::Top, x + 24.0, y + 57.0 + 21.0 * i as f32, 15.0, FontW::Medium, rgba(th.muted, 1.0), l); }
        let (bw, by) = ((w - 32.0) / 2.0, y + h - 62.0);
        for (i, (label, c, a)) in [(tr!("Cancel"), th.ink, Action::No), (yes, th.red, Action::Yes)].into_iter().enumerate() {
            let bx = x + 12.0 + i as f32 * (bw + 8.0);
            if self.confirm.is_some() { self.hit(bx, by, bw, 48.0, a); }
            let p = self.down(a);
            if p > 0.01 { d.rect(Layer::Top, bx, by, bw, 48.0, 24.0, rgba(0x808080, 0.2 * p)); }
            d.fit_center(Layer::Top, bx + bw / 2.0, by + 14.0, 17.0, FontW::Bold, rgba(c, 1.0), label, bw - 20.0);
        }
        d.rect(Layer::Top, self.w / 2.0, by + 15.0, 1.0, 18.0, 0.0, rgba(th.track, 1.0));
        d.top_alpha = 1.0;
    }
}

fn shown() -> bool { crate::androgpu::SCREEN.lock().unwrap().w > 0 }
