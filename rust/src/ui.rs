//! The screens, in the look of the same author's Androi: Home, Device and Settings behind a glass tab bar, the ROM's own screen,
//! and two sheets over them: one that shows the ROM start, one that puts APKs into it.
use crate::androbios::{self, Check};
use crate::atlas::FontW;
use crate::draw::*;
use crate::machine::{self, State};
use crate::system::{self, Phase};
use crate::{apk, i18n, input, settings, tr};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    None, Tab(usize), ExpandBar, Pick, Cancel, Choose(usize), Remove, Start, Resume, Hide, Stop, Sheet(Sheet), CloseSheet, PickApk, Recheck, Developer, Background,
    Next(usize), Gpu(bool), Clock(bool), Language(usize), Log, ShareLog, Back, Yes, No,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sheet { Boot, Apk }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen { Main, Rom, Log }
#[derive(Clone, Copy, PartialEq)]
enum Confirm { Remove, Stop }

struct Hit { x: f32, y: f32, w: f32, h: f32, a: Action }
struct Touch { id: u64, x0: f32, y0: f32, y: f32, drag: bool, hit: Option<Action>, sheet: bool }

pub struct Ui {
    pub w: f32,
    pub h: f32,
    pub top: f32,
    pub bottom: f32,
    pub gpu: String,
    pub screen: Screen,
    tab: usize,
    oses: Vec<system::Os>,
    /// The ROM that Start starts.
    chosen: usize,
    checks: Vec<Check>,
    scroll: [Scroll; 4],
    hits: Vec<Hit>,
    touch: Option<Touch>,
    press: Spring,
    pressed: Action,
    trans: Spring,
    lens: Spring,
    lift: Spring,
    compact: Spring,
    compact_drag: f32,
    sheet: Sheet,
    /// 0 closed, 1 open.
    up: Spring,
    confirm: Option<Confirm>,
    asked: Confirm,
    dlg: Fade,
    dlg_scale: Fade,
    toast: Option<(String, f32)>,
    /// Seconds since the start, for the motion of what waits.
    time: f32,
    /// The size of the running ROM's screen.
    pub size: (u32, u32),
    log: Vec<String>,
    /// What the last look saw, to act once when it changes.
    seen: (bool, u8, bool),
}

/// The settings that a tap moves on, and the values they can have; "" is how they come.
const CHOICES: [(&str, &[&str]); 2] = [("ram", &["", "3", "4", "6", "8"]), ("cpus", &["", "2", "4", "6"])];
const LOG: usize = 3;

pub fn gb(n: u64) -> String { format!("{:.1} GB", n as f64 / 1e9) }

/// Choice: a segmented control of (label, chosen, action).
enum Row { Choice(&'static str, &'static str, Vec<(String, bool, Action)>), Value(&'static str, &'static str, String, Action), Danger(&'static str, &'static str, Action) }

impl Ui {
    pub fn new() -> Self {
        let oses = system::installed();
        Ui {
            w: 393.0, h: 852.0, top: 0.0, bottom: 0.0, gpu: String::new(), screen: Screen::Main, tab: 0, chosen: oses.len().saturating_sub(1), oses, checks: vec![],
            scroll: [Scroll::default(); 4], hits: vec![], touch: None, press: Spring::stiff(0.0, 0.5, 300.0), pressed: Action::None, trans: Spring::ios(1.0, 1.0, 0.3),
            lens: Spring::ios(0.0, 0.85, 0.4), lift: Spring::stiff(0.0, 0.625, 541.5), compact: Spring::ios(0.0, 0.9, 0.35), compact_drag: 0.0,
            sheet: Sheet::Boot, up: Spring::ios(0.0, 0.86, 0.42), confirm: None, asked: Confirm::Stop, dlg: Fade::new(0.0), dlg_scale: Fade::new(1.2),
            toast: None, time: 0.0, size: (720, 1600), log: vec![], seen: (false, 0, false),
        }
    }

    fn go(&mut self, s: Screen, tab: usize) {
        if (s, tab) == (self.screen, self.tab) { return; }
        #[cfg(target_os = "android")]
        if (s == Screen::Rom) != (self.screen == Screen::Rom) { crate::android::immersive(s == Screen::Rom); }
        (self.screen, self.tab) = (s, tab);
        self.trans = Spring { x: 0.0, v: 0.0, target: 1.0, ..self.trans };
        self.lens.target = tab as f32;
        self.compact.target = 0.0;
        self.touch = None;
        if s == Screen::Main && tab == 1 { self.checks = androbios::checks(&self.gpu); }
    }
    fn open(&mut self, s: Sheet) { self.sheet = s; self.up.target = 1.0; }
    fn ask(&mut self, c: Confirm) { self.confirm = Some(c); self.asked = c; self.dlg_scale.snap(1.2); self.dlg.set(1.0); self.dlg_scale.set(1.0); }
    pub fn toast(&mut self, t: &str) { self.toast = Some((t.into(), 3.5)); }

    /// Back in front: from Android's settings, say.
    pub fn look_again(&mut self) { self.checks = androbios::checks(&self.gpu); }

    /// Back key; false when the app should go to the background.
    pub fn back(&mut self) -> bool {
        if self.confirm.is_some() { self.act(Action::No); }
        else if self.up.target > 0.0 { self.act(Action::CloseSheet); }
        else if self.screen == Screen::Rom { if machine::state() == State::On { input::key(158, true); input::key(158, false); } else { self.act(Action::Hide); } }
        else if self.screen == Screen::Log { self.act(Action::Back); }
        else if self.tab != 0 { self.act(Action::Tab(0)); }
        else { return false; }
        true
    }

    /// A ROM came back from the file picker.
    pub fn open_rom(&mut self, file: std::fs::File, name: &str) {
        match system::check(&file) {
            Ok(r) => { system::import(file, r, name); self.go(Screen::Main, 0); }
            Err(e) => { system::set(Phase::Failed(e)); self.go(Screen::Main, 0); }
        }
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
            if self.seen.2 && !now.2 { self.oses = system::installed(); self.chosen = self.oses.len().saturating_sub(1); }
            self.seen = now;
        }
        let mut moving = self.press.step(dt) | self.trans.step(dt) | self.lens.step(dt) | self.lift.step(dt) | self.compact.step(dt) | self.up.step(dt) | self.dlg.step(dt) | self.dlg_scale.step(dt);
        for s in &mut self.scroll { moving |= s.step(dt); }
        if let Some((_, t)) = &mut self.toast { *t -= dt; if *t <= 0.0 { self.toast = None; } moving = true; }
        // The logo and the bar of the start move until there is a picture.
        moving | (on && self.screen == Screen::Rom && !shown()) | (on && self.up.x > 0.0 && now.1 != machine::HOME)
    }

    fn page(&self) -> usize { if self.screen == Screen::Log { LOG } else { self.tab } }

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
        match phase {
            0 => {
                if self.touch.is_some() { return; }
                match hit { Some(Action::Tab(_)) => self.lift.target = 1.0, Some(a) => { self.pressed = a; self.press.target = 1.0; } None => {} }
                self.compact_drag = self.compact.target;
                let p = self.page();
                self.scroll[p].vel = 0.0;
                let sheet = self.up.target > 0.0 && self.confirm.is_none();
                self.touch = Some(Touch { id, x0: x, y0: y, y, drag: false, hit, sheet });
            }
            1 => {
                let (p, h, tab_w, w) = (self.page(), self.sheet_h(), self.bar_full() / 3.0, self.w);
                let Some(t) = self.touch.as_mut().filter(|t| t.id == id) else { return };
                let tabs = matches!(t.hit, Some(Action::Tab(_)));
                if !t.drag && ((y - t.y0).abs() > 8.0 || (x - t.x0).abs() > 8.0) { t.drag = true; if !tabs { t.hit = None; self.press.target = 0.0; } }
                // Across the tab bar the lens follows the finger.
                if tabs { self.lens.spec(0.85, 0.2); self.lens.target = ((x - (w - tab_w * 3.0) / 2.0) / tab_w - 0.5).clamp(0.0, 2.0); return; }
                let dy = y - t.y;
                t.y = y;
                if !t.drag { return; }
                if t.sheet { self.up.x = (self.up.x - dy / h).clamp(0.0, 1.0); self.up.target = self.up.x.max(0.01); self.up.v = 0.0; return; }
                let s = &mut self.scroll[p];
                s.dragging = true;
                s.y -= if s.y < 0.0 || s.y > s.max.max(0.0) { dy * 0.45 } else { dy };
                s.vel = -dy * 60.0;
                // Scrolling down makes the tab bar small; it comes back at the top.
                if s.y <= 0.0 { self.compact_drag = 0.0; } else if dy < 0.0 && s.max > 96.0 { self.compact_drag = (self.compact_drag - dy / 64.0).min(1.0); }
                self.compact.target = self.compact_drag;
            }
            _ => {
                if !ours { return; }
                let t = self.touch.take().unwrap();
                let p = self.page();
                self.press.target = 0.0;
                self.lift.target = 0.0;
                self.lens.spec(0.85, 0.4);
                self.scroll[p].dragging = false;
                self.compact.target = (self.compact_drag >= 1.0) as u8 as f32;
                if t.sheet && t.drag { self.up.target = if self.up.x < 0.72 { 0.0 } else { 1.0 }; return; }
                match t.hit {
                    Some(Action::Tab(n)) => self.act(Action::Tab(if t.drag { self.lens.target.round() as usize } else { n })),
                    Some(a) if !t.drag => self.act(a),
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
    pub fn wheel(&mut self, dy: f32) { let p = self.page(); self.scroll[p].y += dy; self.scroll[p].vel = 0.0; }

    pub fn act(&mut self, a: Action) {
        match a {
            Action::None => {}
            Action::Tab(n) => { self.lens.target = n as f32; self.go(Screen::Main, n); }
            Action::ExpandBar => self.compact.target = 0.0,
            Action::Pick => {
                #[cfg(target_os = "android")]
                crate::android::pick("rom");
            }
            Action::Cancel => system::cancel(),
            Action::Choose(i) => self.chosen = i,
            Action::Remove => self.ask(Confirm::Remove),
            Action::Start => {
                let Some(os) = self.oses.get(self.chosen) else { return };
                system::STATE.lock().unwrap().1 = os.name.clone();
                // The phone's own shape, at a size that a CPU could draw too.
                let long = (self.w.max(self.h) / self.w.min(self.h)).clamp(1.3, 2.6);
                self.size = (720, (720.0 * long / 8.0) as u32 * 8);
                self.time = 0.0;
                match machine::start(&os.path(), &os.name, self.size, 320) {
                    Ok(()) => { self.go(Screen::Rom, 0); self.open(Sheet::Boot); }
                    Err(e) => self.toast(i18n::translated(&e)),
                }
            }
            Action::Resume => self.go(Screen::Rom, 0),
            Action::Hide => { self.up.target = 0.0; self.go(Screen::Main, 0); }
            Action::Stop => self.ask(Confirm::Stop),
            Action::Sheet(s) => self.open(s),
            Action::CloseSheet => self.up.target = 0.0,
            Action::PickApk => {
                #[cfg(target_os = "android")]
                crate::android::pick("apk");
            }
            Action::Recheck => { self.checks = androbios::checks(&self.gpu); self.toast(tr!("Checked again")); }
            Action::Developer => {
                #[cfg(target_os = "android")]
                crate::android::developer_options();
            }
            Action::Background => {
                #[cfg(target_os = "android")]
                crate::android::ask_background();
            }
            Action::Next(i) => { let (name, all) = CHOICES[i]; settings::next(name, all); self.next_start(); }
            Action::Gpu(on) => { settings::set("gpu", if on { "" } else { "off" }); self.next_start(); }
            Action::Clock(on) => { settings::set("clock", if on { "full" } else { "" }); if on { crate::root::check(); } }
            Action::Language(i) => i18n::choose(i),
            Action::Log => { self.log = crate::logs::collect(&self.gpu); self.scroll[LOG] = Scroll::default(); self.go(Screen::Log, self.tab); }
            Action::Back => self.go(Screen::Main, self.tab),
            Action::ShareLog => {
                #[cfg(target_os = "android")]
                crate::android::share_logs(&crate::logs::device(&self.gpu).join("\n"));
            }
            Action::No => { self.confirm = None; self.dlg.set(0.0); }
            Action::Yes => {
                match self.confirm.take() {
                    Some(Confirm::Stop) => { machine::stop(); self.act(Action::Hide); }
                    Some(Confirm::Remove) => if self.chosen < self.oses.len() { system::remove(&self.oses.remove(self.chosen).dir); self.chosen = self.oses.len().saturating_sub(1); },
                    None => {}
                }
                self.dlg.set(0.0);
            }
        }
    }
    fn next_start(&mut self) { if machine::state() == State::On { self.toast(tr!("From the next start of the ROM")); } }

    // ---------- Drawing ----------

    pub fn build(&mut self, d: &mut Draw) {
        self.hits.clear();
        d.alpha = self.trans.x.clamp(0.0, 1.0);
        match (self.screen, self.tab) {
            (Screen::Rom, _) => self.rom(d),
            (Screen::Log, _) => self.log(d),
            (_, 0) => self.home(d),
            (_, 1) => self.device(d),
            _ => self.settings(d),
        }
        d.alpha = 1.0;
        d.top_alpha = 1.0 - 0.7 * self.dlg.value().clamp(0.0, 1.0);
        if self.screen == Screen::Main { self.tab_bar(d); }
        if self.up.x > 0.002 { self.sheet(d); }
        d.top_alpha = 1.0;
        if self.dlg.value() > 0.005 || self.confirm.is_some() { self.dialog(d); }
        if let Some((t, left)) = self.toast.clone() {
            let a = (left / 0.25).min(1.0);
            let lines = d.wrap(14.0, FontW::Bold, &t, self.w - 84.0);
            let w = lines.iter().map(|l| d.measure(14.0, FontW::Bold, l)).fold(0.0, f32::max) + 36.0;
            let h = 22.0 + 20.0 * lines.len() as f32;
            let y = self.h - self.bottom - 90.0 - h;
            d.glass_top((self.w - w) / 2.0, y, w, h, 21.0, GlassStyle::tinted(0x1C1C1E, 0.6 * a));
            for (i, l) in lines.iter().enumerate() { d.text_center(Layer::Top, self.w / 2.0, y + 12.0 + 20.0 * i as f32, 14.0, FontW::Bold, rgba(INK, a), l); }
        }
    }

    fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, a: Action) { if a != Action::None { self.hits.push(Hit { x, y, w, h, a }); } }
    fn down(&self, a: Action) -> f32 { if self.pressed == a { self.press.x.max(0.0) } else { 0.0 } }
    /// The column that the pages use: all of a phone's width, the middle of a wider screen.
    fn column(&self) -> (f32, f32) { let w = (self.w - 32.0).min(520.0); ((self.w - w) / 2.0, w) }
    fn card(&self, d: &mut Draw, x: f32, y: f32, w: f32, h: f32) { d.rect(Layer::Under, x, y, w, h, 26.0, rgba(0x1C1C1E, 1.0)); }

    /// A round button in a card, `h` high. Pressed it grows, like iOS 27's.
    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, h: f32, label: &str, icon: &'static str, fill: u32, c: u32, a: Action) {
        self.hit(x, y, w, h, a);
        let p = self.down(a);
        let k = press_scale(w, h, p);
        pill(d, x - w * (k - 1.0) / 2.0, y - h * (k - 1.0) / 2.0, w * k, h * k, h * k / 2.0, fill, p);
        let px = if h > 48.0 { 17.0 } else { 15.0 };
        d.labelled(x + w / 2.0, y + (h - px - 3.0) / 2.0, w, px, icon, px + 3.0, rgba(c, if a == Action::None { 0.45 } else { 1.0 }), label);
    }

    fn title(&mut self, d: &mut Draw, y: f32, t: &str, sub: &str) -> f32 {
        let (x, w) = self.column();
        let y = y + d.para(Layer::Scene, x + 8.0, y, 32.0, FontW::Black, rgba(INK, 1.0), t, w - 16.0) + 2.0;
        y + d.para(Layer::Scene, x + 8.0, y, 15.0, FontW::Medium, rgba(MUTED, 1.0), sub, w - 16.0) + 18.0
    }

    /// `y`: where the page ends; it scrolls clear of the tab bar.
    fn end(&mut self, y: f32) { let (p, v) = (self.page(), self.h - self.bottom - 110.0); self.scroll[p].max = (y + self.scroll[p].y - v).max(0.0); }

    fn bar(&self, d: &mut Draw, l: Layer, x: f32, y: f32, w: f32, k: f32, c: u32) {
        d.rect(l, x, y, w, 6.0, 3.0, rgba(0xFFFFFF, 0.12));
        d.rect(l, x, y, (w * k).max(6.0), 6.0, 3.0, rgba(c, 1.0));
    }

    fn home(&mut self, d: &mut Draw) {
        let (x, w) = self.column();
        let mut y = self.top + 14.0 - self.scroll[0].y;
        d.logo(Layer::Scene, x + 8.0, y + 4.0, 34.0);
        d.text(Layer::Scene, x + 52.0, y + 4.0, 30.0, FontW::Black, rgba(INK, 1.0), "AndroGsi");
        y += 58.0;
        let on = machine::state() == State::On;
        let os = self.oses.get(self.chosen).map(|o| (o.name.clone(), o.about("ro.build.display.id").or(o.about("file")).unwrap_or_default().to_string(), gb(o.size)));
        let h = 248.0;
        self.card(d, x, y, w, h);
        let px = x + 20.0;
        // A small phone that shows what will run.
        d.rect(Layer::Over, px, y + 20.0, 72.0, 140.0, 16.0, rgba(0x000000, 0.45));
        d.ring(Layer::Over, px, y + 20.0, 72.0, 140.0, 16.0, 1.5, rgba(0xFFFFFF, 0.35));
        d.rect(Layer::Over, px + 33.0, y + 27.0, 6.0, 6.0, 3.0, rgba(0xFFFFFF, 0.25));
        for i in 0..8 { d.rect(Layer::Over, px + 9.0 + (i % 4) as f32 * 14.5, y + 96.0 + (i / 4) as f32 * 15.0, 10.0, 10.0, 5.0, rgba(if i % 3 == 0 { GREEN } else { INK }, if i % 3 == 0 { 0.9 } else { 0.35 })); }
        d.rect(Layer::Over, px + 9.0, y + 134.0, 54.0, 12.0, 6.0, rgba(INK, 0.22));
        let (tx, tw) = (px + 92.0, w - 132.0);
        d.fit(Layer::Over, tx, y + 24.0, 24.0, FontW::Black, rgba(INK, 1.0), os.as_ref().map_or(tr!("No ROM yet"), |o| &o.0), tw);
        d.fit(Layer::Over, tx, y + 56.0, 14.0, FontW::Medium, rgba(MUTED, 1.0), &os.as_ref().map_or_else(|| tr!("Import a GSI").to_string(), |o| format!("{} · {}", o.1, o.2)), tw);
        let lines = [if os.is_some() { (GREEN, tr!("ROM ready")) } else { (AMBER, tr!("Waits for a ROM")) },
            if on && machine::stage() == machine::HOME { (GREEN, tr!("Running")) } else if on { (AMBER, tr!("Starting")) } else { (MUTED, tr!("Off")) }];
        for (i, (c, t)) in lines.into_iter().enumerate() {
            let ly = y + 86.0 + 24.0 * i as f32;
            d.rect(Layer::Over, tx, ly, 8.0, 8.0, 4.0, rgba(c, 1.0));
            d.fit(Layer::Over, tx + 14.0, ly - 5.0, 14.0, FontW::Bold, rgba(c, 1.0), t, tw - 14.0);
        }
        let (by, bw) = (y + 176.0, (w - 52.0) / 2.0);
        if on {
            self.button(d, x + 20.0, by, bw, 52.0, tr!("Open"), "smartphone", 0x2C2C2E, INK, Action::Resume);
            self.button(d, x + 32.0 + bw, by, bw, 52.0, tr!("Stop"), "power", 0x2C2C2E, RED, Action::Stop);
        } else {
            let a = if os.is_some() && !system::busy() { Action::Start } else { Action::None };
            self.button(d, x + 20.0, by, w - 40.0, 52.0, tr!("Start"), "play", 0x2C2C2E, INK, a);
        }
        y += h + 26.0;
        d.text(Layer::Scene, x + 12.0, y, 13.0, FontW::Bold, rgba(MUTED, 1.0), "ROM");
        y = self.import(d, y + 24.0, x, w);
        // The other ROMs, each one tap from being the one that starts.
        let chosen = self.chosen;
        for i in (0..self.oses.len()).filter(|i| *i != chosen && !on) {
            y += 12.0;
            self.card(d, x, y, w, 68.0);
            d.rect(Layer::Over, x + 16.0, y + 14.0, 40.0, 40.0, 12.0, rgba(0xFFFFFF, 0.10));
            d.icon(Layer::Over, "layers", x + 26.0, y + 24.0, 20.0, rgba(GREEN, 1.0));
            let o = &self.oses[i];
            let (name, sub) = (o.name.clone(), format!("{} · {}", o.about("ro.build.display.id").unwrap_or_default(), gb(o.size)));
            d.fit(Layer::Over, x + 70.0, y + 14.0, 16.0, FontW::Bold, rgba(INK, 1.0), &name, w - 110.0);
            d.fit(Layer::Over, x + 70.0, y + 37.0, 12.5, FontW::Medium, rgba(MUTED, 1.0), &sub, w - 110.0);
            d.icon(Layer::Over, "chevron-right", x + w - 34.0, y + 25.0, 18.0, rgba(MUTED, 0.8));
            self.hit(x, y, w, 68.0, Action::Choose(i));
            y += 68.0;
        }
        self.end(y + 26.0);
    }

    /// The card that imports a ROM: each number in it is a count of bytes that were read and written. Returns its bottom.
    fn import(&mut self, d: &mut Draw, y: f32, x: f32, w: f32) -> f32 {
        let half = (w - 48.0) / 2.0;
        let phase = system::phase();
        if let Phase::Unpacking { done, total } | Phase::Verifying { done, total } = phase {
            self.card(d, x, y, w, 158.0);
            d.fit(Layer::Over, x + 18.0, y + 18.0, 16.0, FontW::Bold, rgba(INK, 1.0), &system::name(), w - 90.0);
            let k = done as f32 / total.max(1) as f32;
            let pct = format!("{:.0}%", (k * 100.0).floor());
            let pw = d.measure(16.0, FontW::Bold, &pct);
            d.text(Layer::Over, x + w - 18.0 - pw, y + 18.0, 16.0, FontW::Bold, rgba(GREEN, 1.0), &pct);
            self.bar(d, Layer::Over, x + 18.0, y + 48.0, w - 36.0, k, GREEN);
            let what = if matches!(phase, Phase::Verifying { .. }) { tr!("Checking") } else { tr!("Unpacking") };
            d.fit(Layer::Over, x + 18.0, y + 64.0, 13.0, FontW::Medium, rgba(MUTED, 1.0), &format!("{what} · {} / {}", gb(done), gb(total)), w - 36.0);
            self.button(d, x + 18.0, y + 98.0, w - 36.0, 42.0, tr!("Cancel"), "x", 0x2C2C2E, INK, Action::Cancel);
            return y + 158.0;
        }
        let (icon, c, t) = match &phase {
            Phase::Failed(e) => ("circle-x", RED, i18n::translated(e).to_string()),
            _ if self.oses.is_empty() => ("info", MUTED, tr!("A GSI for ARM64 as .zip, .img.xz or .img, Android 14 or newer. Your phone's own system stays as it is.").to_string()),
            _ => ("circle-check", GREEN, tr!("Imported and checked.").to_string()),
        };
        let th = d.wrap(14.0, FontW::Medium, &t, w - 64.0).len() as f32 * 14.0 * 1.38;
        let h = th + 98.0;
        self.card(d, x, y, w, h);
        d.icon(Layer::Over, icon, x + 18.0, y + 17.0, 20.0, rgba(c, 1.0));
        d.para(Layer::Over, x + 46.0, y + 18.0, 14.0, FontW::Medium, rgba(INK, 0.95), &t, w - 64.0);
        let by = y + th + 36.0;
        let on = machine::state() == State::On;
        if self.oses.is_empty() { self.button(d, x + 18.0, by, w - 36.0, 46.0, tr!("Import zip"), "file-up", GREEN, 0x06140C, Action::Pick); }
        else {
            self.button(d, x + 18.0, by, half, 46.0, tr!("Import zip"), "file-up", 0x2C2C2E, INK, Action::Pick);
            self.button(d, x + 30.0 + half, by, half, 46.0, tr!("Delete"), "trash-2", 0x2C2C2E, INK, if on { Action::None } else { Action::Remove });
        }
        y + h
    }

    fn device(&mut self, d: &mut Draw) {
        let (x, w) = self.column();
        let y = self.title(d, self.top + 14.0 - self.scroll[1].y, tr!("Device"), tr!("What a ROM needs, and what this phone has."));
        let rows = self.checks.clone();
        self.card(d, x, y, w, rows.len() as f32 * 60.0 + 8.0);
        for (i, r) in rows.iter().enumerate() {
            let ry = y + 4.0 + i as f32 * 60.0;
            let icon = ["cpu", "memory-stick", "monitor-smartphone", "layers", "hard-drive"][i.min(4)];
            d.rect(Layer::Over, x + 16.0, ry + 10.0, 40.0, 40.0, 12.0, rgba(0xFFFFFF, 0.10));
            d.icon(Layer::Over, icon, x + 26.0, ry + 20.0, 20.0, rgba(INK, 0.92));
            let vw = d.measure(14.0, FontW::Medium, &r.value).min(w * 0.45);
            d.fit(Layer::Over, x + 70.0, ry + 20.0, 16.0, FontW::Bold, rgba(INK, 1.0), r.name, w - 130.0 - vw);
            d.fit(Layer::Over, x + w - 50.0 - vw, ry + 21.0, 14.0, FontW::Medium, rgba(MUTED, 1.0), &r.value, vw + 0.5);
            d.icon(Layer::Over, if r.ok { "circle-check" } else { "circle-alert" }, x + w - 38.0, ry + 19.0, 22.0, rgba(if r.ok { GREEN } else { AMBER }, 1.0));
            if i + 1 < rows.len() { d.rect(Layer::Over, x + 70.0, ry + 59.5, w - 86.0, 1.0, 0.0, rgba(0xFFFFFF, 0.08)); }
        }
        let mut y = y + rows.len() as f32 * 60.0 + 22.0;
        for (on, t, a) in [
            (androbios::process_limit(), tr!("Android ends an app that runs more than 32 programs, and a ROM runs over a hundred. Tap here, turn on \"Disable child process restrictions\" and come back."), Action::Developer),
            (androbios::paused_behind(), tr!("Android can pause the ROM while you use another app. Tap here to let AndroGsi run in the background."), Action::Background),
        ] {
            if !on { continue; }
            let h = d.wrap(14.0, FontW::Medium, t, w - 76.0).len() as f32 * 14.0 * 1.38 + 34.0;
            self.card(d, x, y, w, h);
            d.icon(Layer::Over, "triangle-alert", x + 20.0, y + 17.0, 22.0, rgba(AMBER, 1.0));
            d.para(Layer::Over, x + 56.0, y + 17.0, 14.0, FontW::Medium, rgba(INK, 1.0), t, w - 76.0);
            self.hit(x, y, w, h, a);
            y += h + 12.0;
        }
        self.button(d, x, y, w, 42.0, tr!("Check again"), "refresh-cw", 0x2C2C2E, INK, Action::Recheck);
        self.end(y + 60.0);
    }

    fn settings(&mut self, d: &mut Draw) {
        let (x, w) = self.column();
        let mut y = self.title(d, self.top + 14.0 - self.scroll[2].y, tr!("Settings"), tr!("For the next start of the ROM."));
        let ram = settings::number("ram").map_or(tr!("Auto").to_string(), |g| format!("{g} GB"));
        let cpus = settings::number("cpus").map_or(tr!("All").to_string(), |n| n.to_string());
        let gpu = settings::accelerated() && crate::virgl::offered();
        let full = crate::root::wanted();
        y = self.group(d, x, y, w, "ROM", &[
            Row::Value("memory-stick", tr!("RAM for the ROM"), ram, Action::Next(0)),
            Row::Value("cpu", tr!("CPU cores"), cpus, Action::Next(1)),
            Row::Choice("monitor-smartphone", tr!("Graphics"), vec![("GPU".into(), gpu, if crate::virgl::offered() { Action::Gpu(true) } else { Action::None }), ("CPU".into(), !gpu, Action::Gpu(false))]),
            Row::Choice("gauge", if full && crate::root::access() == crate::root::Access::No { tr!("Full CPU speed: no root") } else { tr!("Full CPU speed (root)") }, vec![(tr!("On").into(), full, Action::Clock(true)), (tr!("Off").into(), !full, Action::Clock(false))]),
            Row::Value("package-plus", if apk::kind() == "HAP" { "HAP" } else { tr!("Install an APK") }, String::new(), Action::Sheet(Sheet::Apk)),
            Row::Value("file-up", tr!("Import zip"), String::new(), if system::busy() { Action::None } else { Action::Pick }),
        ]);
        if !self.oses.is_empty() && machine::state() != State::On { y = self.group(d, x, y - 14.0, w, "", &[Row::Danger("trash-2", tr!("Delete this ROM"), Action::Remove)]); }
        let now = i18n::chosen();
        let mut all = vec![(tr!("Auto").to_string(), now == 0, Action::Language(0))];
        all.extend(i18n::LANGS.iter().enumerate().map(|(i, l)| (l.tag.to_uppercase(), now == i + 1, Action::Language(i + 1))));
        y = self.group(d, x, y, w, tr!("APP"), &[Row::Choice("languages", tr!("Language"), all), Row::Value("gauge", tr!("Watch the start"), String::new(), Action::Sheet(Sheet::Boot)), Row::Value("scroll-text", tr!("Share the log"), String::new(), Action::Log)]);
        d.text_center(Layer::Scene, self.w / 2.0, y + 4.0, 12.5, FontW::Medium, rgba(MUTED, 0.85), &format!("AndroGsi {} · {} · GPL-3.0", crate::VERSION, crate::build()));
        self.end(y + 30.0);
    }

    fn group(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, title: &str, rows: &[Row]) -> f32 {
        d.text(Layer::Scene, x + 12.0, y, 13.0, FontW::Bold, rgba(MUTED, 1.0), title);
        let y = y + if title.is_empty() { 0.0 } else { 22.0 };
        let h = rows.len() as f32 * 52.0 + 4.0;
        self.card(d, x, y, w, h);
        for (i, r) in rows.iter().enumerate() {
            let ry = y + 2.0 + 52.0 * i as f32;
            match r {
                Row::Value(..) | Row::Danger(..) => {
                    let (icon, t, v, a, c) = match r { Row::Value(i, t, v, a) => (*i, *t, v.as_str(), *a, INK), Row::Danger(i, t, a) => (*i, *t, "", *a, RED), _ => unreachable!() };
                    let p = self.down(a).clamp(0.0, 1.0);
                    if p > 0.01 { d.rect(Layer::Over, x + 4.0, ry + 2.0, w - 8.0, 48.0, 20.0, rgba(0xFFFFFF, 0.08 * p)); }
                    d.icon(Layer::Over, icon, x + 18.0, ry + 15.0, 20.0, rgba(c, 0.95));
                    let vw = d.measure(15.0, FontW::Medium, v).min(w * 0.4);
                    d.fit(Layer::Over, x + 52.0, ry + 15.0, 16.0, FontW::Medium, rgba(c, 1.0), t, w - 100.0 - vw);
                    d.fit(Layer::Over, x + w - 38.0 - vw, ry + 16.0, 15.0, FontW::Medium, rgba(MUTED, 1.0), v, vw + 0.5);
                    d.icon(Layer::Over, "chevron-right", x + w - 34.0, ry + 16.0, 18.0, rgba(MUTED, 0.8));
                    self.hit(x, ry, w, 52.0, a);
                }
                Row::Choice(icon, t, sides) => {
                    d.icon(Layer::Over, icon, x + 18.0, ry + 15.0, 20.0, rgba(INK, 0.95));
                    let sw = if sides.len() > 2 { 144.0 } else { 128.0 };
                    d.fit(Layer::Over, x + 52.0, ry + 15.0, 16.0, FontW::Medium, rgba(INK, 1.0), t, w - 80.0 - sw);
                    let (sx, sy, one) = (x + w - 18.0 - sw, ry + 10.0, sw / sides.len() as f32);
                    d.rect(Layer::Over, sx, sy, sw, 32.0, 9.0, rgba(0x767680, 0.24));
                    for (j, (label, on, a)) in sides.iter().enumerate() {
                        let px = sx + j as f32 * one;
                        if *on { d.rect(Layer::Over, px + 2.0, sy + 2.0, one - 4.0, 28.0, 7.0, rgba(0x636366, 1.0)); }
                        d.fit_center(Layer::Over, px + one / 2.0, sy + 7.0, 14.0, FontW::Bold, rgba(INK, if *on { 1.0 } else { 0.6 }), label, one - 6.0);
                        self.hit(px, ry, one, 52.0, *a);
                    }
                }
            }
            if i + 1 < rows.len() { d.rect(Layer::Over, x + 18.0, ry + 51.5, w - 36.0, 1.0, 0.0, rgba(0xFFFFFF, 0.08)); }
        }
        y + h + 24.0
    }

    /// What will be sent is seen first.
    fn log(&mut self, d: &mut Draw) {
        let (x, w) = self.column();
        let y = self.top + 14.0 - self.scroll[LOG].y;
        let c = rgba(GREEN, 1.0 - 0.5 * self.down(Action::Back).clamp(0.0, 1.0));
        d.text(Layer::Scene, x + 8.0, y + 1.0, 17.0, FontW::Medium, c, tr!("Back"));
        self.hit(x, y - 10.0, 120.0, 44.0, Action::Back);
        let y = self.title(d, y + 34.0, tr!("Share the log"), tr!("One zip with these logs in full is sent. None of your files are in it."));
        self.button(d, x, y, w, 46.0, tr!("Share"), "share-2", GREEN, 0x06140C, Action::ShareLog);
        let cols = ((w - 16.0) / d.measure(8.5, FontW::Mono, "0")) as usize;
        let mut ry = y + 62.0;
        for l in &self.log {
            // Long lines go on in the next row; only rows that show are drawn.
            let c: Vec<char> = l.chars().collect();
            for part in c.chunks(cols.max(1)).chain(c.is_empty().then_some(&[][..])) {
                if ry > -20.0 && ry < self.h { d.text(Layer::Scene, x + 8.0, ry, 8.5, FontW::Mono, rgba(if l.starts_with("==") { GREEN } else { 0xC8C8CC }, 1.0), &part.iter().collect::<String>()); }
                ry += 13.0;
            }
        }
        self.end(ry);
    }

    /// The ROM's own screen on all of the phone; before its first picture, the logo, breathing.
    fn rom(&mut self, d: &mut Draw) {
        let on = machine::state() == State::On;
        if on && shown() { d.screen(self.picture()); }
        else {
            let size = (self.w * 0.34).min(150.0);
            let s = size * (1.0 + 0.012 * (self.time * 2.2).sin());
            let y = if self.up.target > 0.0 { self.h - self.sheet_h() } else { self.h * 0.8 } / 2.0;
            d.logo(Layer::Scene, (self.w - s) / 2.0, y - s / 2.0, s);
        }
        // The way to the sheet. It keeps to the edge, out of the way of the ROM's own buttons.
        if self.up.target > 0.0 { return; }
        let (w, h) = (26.0, 72.0);
        let (x, y) = (self.w - w + 8.0, self.h * 0.30);
        d.glass_top(x, y, w, h, 13.0, GlassStyle::tinted(0x2C2C2E, 0.35));
        d.rect(Layer::Top, x + 7.0, y + 22.0, 3.5, 28.0, 1.75, rgba(INK, 0.85));
        self.hit(x - 14.0, y - 8.0, w + 14.0, h + 16.0, Action::Sheet(Sheet::Boot));
    }

    fn sheet_h(&self) -> f32 { match self.sheet { Sheet::Boot => (self.h * 0.66).clamp(420.0, 640.0), Sheet::Apk => 336.0 + self.bottom } }

    /// A sheet of glass from the bottom edge. It is drawn over everything, and takes every touch while it is open.
    fn sheet(&mut self, d: &mut Draw) {
        let (h, k) = (self.sheet_h(), self.up.x.clamp(0.0, 1.06));
        let (y, w) = (self.h - h * k, self.w.min(560.0));
        let x = (self.w - w) / 2.0;
        self.hits.clear();
        if self.up.target > 0.0 { self.hit(0.0, 0.0, self.w, self.h, Action::CloseSheet); self.hits.push(Hit { x, y, w, h, a: Action::None }); }
        d.rect(Layer::TopUnder, 0.0, 0.0, self.w, self.h, 0.0, rgba(0x000000, 0.35 * k.min(1.0)));
        d.glass_top(x + 6.0, y, w - 12.0, h + 60.0, 38.0, GlassStyle { frost: 1.0, ..GlassStyle::tinted(0x1C1C1E, 0.86) });
        d.rect(Layer::Top, self.w / 2.0 - 18.0, y + 8.0, 36.0, 5.0, 2.5, rgba(INK, 0.3));
        match self.sheet { Sheet::Boot => self.boot_sheet(d, x + 26.0, y + 28.0, w - 52.0, h - 28.0), Sheet::Apk => self.apk_sheet(d, x + 26.0, y + 28.0, w - 52.0, h - 28.0) }
    }

    /// Two or three glass buttons side by side on a sheet.
    fn sheet_buttons(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, list: &[(&str, &'static str, u32, Action)]) {
        let bw = (w - 10.0 * (list.len() as f32 - 1.0)) / list.len() as f32;
        for (i, (t, icon, c, a)) in list.iter().enumerate() {
            let bx = x + (bw + 10.0) * i as f32;
            if self.up.target > 0.0 { self.hit(bx, y, bw, 48.0, *a); }
            let p = self.down(*a);
            let k = press_scale(bw, 48.0, p);
            let g = if *c == GREEN { GlassStyle::tinted(GREEN, 0.3) } else { GlassStyle::tinted(0xFFFFFF, 0.1) };
            d.glass_top(bx - bw * (k - 1.0) / 2.0, y - 24.0 * (k - 1.0), bw * k, 48.0 * k, 24.0 * k, GlassStyle { press: p.clamp(0.0, 1.0), ..g });
            let gap = 25.0;
            let tw = d.measure(15.0, FontW::Bold, t).min(bw - 20.0 - gap);
            let left = bx + (bw - tw - gap) / 2.0;
            let c = rgba(*c, if *a == Action::None { 0.4 } else { 1.0 });
            d.icon(Layer::Top, icon, left, y + 15.0, 18.0, c);
            d.fit(Layer::Top, left + gap, y + 14.5, 15.0, FontW::Bold, c, t, tw + 0.5);
        }
    }

    fn boot_sheet(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, h: f32) {
        let state = machine::state();
        let on = state == State::On;
        let stage = machine::stage();
        let names = [tr!("Kernel"), tr!("System"), tr!("Data"), tr!("Android"), tr!("Boot animation"), tr!("Home screen")];
        let (c, head) = match &state {
            State::Off => (MUTED, tr!("The ROM is off").to_string()),
            State::Ended(why) if why.is_empty() => (MUTED, tr!("The ROM is off").to_string()),
            State::Ended(_) => (RED, tr!("The ROM stopped").to_string()),
            _ if stage == machine::HOME => (GREEN, tr!("The ROM is running").to_string()),
            _ => (AMBER, format!("{} {}", tr!("Starting"), system::name())),
        };
        d.rect(Layer::Top, x, y + 8.0, 10.0, 10.0, 5.0, rgba(c, 1.0));
        let t = machine::seconds().map(|s| format!("{}:{:02}", s / 60, s % 60)).unwrap_or_default();
        let tw = d.measure(15.0, FontW::Medium, &t);
        d.text(Layer::Top, x + w - tw, y + 4.0, 15.0, FontW::Medium, rgba(MUTED, 1.0), &t);
        d.fit(Layer::Top, x + 20.0, y, 21.0, FontW::Black, rgba(INK, 1.0), &head, w - 32.0 - tw);
        // One bar for each part of the start, lit by what the ROM itself reported.
        let (n, gap) = (names.len(), 5.0);
        let one = (w - gap * (n as f32 - 1.0)) / n as f32;
        for i in 0..n {
            let a = if i < stage as usize { 1.0 } else if on && i == stage as usize { 0.35 + 0.25 * (self.time * 4.0).sin() } else { 0.0 };
            let bx = x + (one + gap) * i as f32;
            d.rect(Layer::Top, bx, y + 40.0, one, 5.0, 2.5, rgba(0xFFFFFF, 0.14));
            if a > 0.0 { d.rect(Layer::Top, bx, y + 40.0, one, 5.0, 2.5, rgba(GREEN, a)); }
        }
        let doing = names[(stage as usize).min(n - 1)];
        d.fit(Layer::Top, x, y + 54.0, 14.0, FontW::Bold, rgba(INK, 0.95), &if stage == machine::HOME { tr!("Reached the home screen").to_string() } else { format!("{}/{n} · {doing}", (stage as usize + 1).min(n)) }, w);
        let gpu = machine::renderer().unwrap_or_else(|| tr!("not told yet").into());
        let soft = gpu.contains("SwiftShader") || gpu.contains("llvmpipe");
        d.fit(Layer::Top, x, y + 75.0, 13.0, FontW::Medium, rgba(if soft { AMBER } else { MUTED }, 1.0), &format!("{}: {gpu}", tr!("Graphics")), w);
        let slow = machine::engine_failed().is_some();
        if slow { d.fit(Layer::Top, x, y + 94.0, 13.0, FontW::Medium, rgba(AMBER, 1.0), tr!("The fast engine failed on this phone. The usual one is in use."), w); }
        // The log, its newest line last.
        let top = if slow { 121.0 } else { 102.0 };
        let (ly, line) = (y + top, 13.5);
        let lh = h - top - 48.0 - 16.0 - 14.0 - self.bottom;
        d.rect(Layer::Top, x - 6.0, ly, w + 12.0, lh, 18.0, rgba(0x000000, 0.45));
        let (rows, cols) = (((lh - 18.0) / line) as usize, ((w - 12.0) / d.measure(9.0, FontW::Mono, "0")) as usize);
        {
            let all = machine::CONSOLE.lock().unwrap();
            for (i, l) in all[all.len().saturating_sub(rows)..].iter().enumerate() {
                let bad = l.contains("panic") || l.contains("Fatal") || l.contains("FATAL");
                let l: String = l.chars().take(cols).collect();
                d.text(Layer::Top, x + 4.0, ly + 9.0 + line * i as f32, 9.0, FontW::Mono, rgba(if bad { RED } else if l.contains("androgsi") { GREEN } else { 0xC4C4C9 }, 1.0), &l);
            }
        }
        let by = ly + lh + 14.0;
        if on {
            let a = if self.screen == Screen::Rom { (tr!("Exit"), "chevron-down", INK, Action::Hide) } else { (tr!("Open"), "smartphone", INK, Action::Resume) };
            self.sheet_buttons(d, x, by, w, &[(apk::kind(), "package-plus", INK, Action::Sheet(Sheet::Apk)), a, (tr!("Stop"), "power", RED, Action::Stop)]);
        } else {
            let start = if self.oses.is_empty() { Action::None } else { Action::Start };
            self.sheet_buttons(d, x, by, w, &[(tr!("Share the log"), "share-2", INK, Action::Log), (tr!("Start"), "play", GREEN, start)]);
        }
    }

    fn apk_sheet(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, h: f32) {
        d.text(Layer::Top, x, y, 21.0, FontW::Black, rgba(INK, 1.0), &tr!("Install an APK").replace("APK", apk::kind()));
        let (state, ready) = (apk::state(), apk::ready());
        let (icon, c, t, sub) = match &state {
            apk::State::Sending { name, .. } => ("package", GREEN, name.clone(), tr!("Going into the ROM").to_string()),
            apk::State::Installing(name) => ("package", GREEN, name.clone(), tr!("The ROM installs it").to_string()),
            apk::State::Done(name) => ("circle-check", GREEN, name.clone(), tr!("Installed. It is among the ROM's apps.").to_string()),
            apk::State::Failed(e) => ("circle-x", RED, tr!("Not installed").to_string(), i18n::translated(e).to_string()),
            _ if ready => ("package-plus", GREEN, tr!("The ROM is ready for APKs").to_string(), tr!("Pick an ARM64 APK from this phone.").to_string()),
            _ if machine::state() == State::On => ("info", AMBER, tr!("The ROM still starts").to_string(), tr!("APKs can go in once it is at its home screen.").to_string()),
            _ => ("info", MUTED, tr!("The ROM is off").to_string(), tr!("Start it first. APKs go into the running ROM.").to_string()),
        };
        let (t, sub) = (if matches!(state, apk::State::Idle) { t.replace("APK", apk::kind()) } else { t }, sub.replace("APK", apk::kind()));
        d.rect(Layer::Top, x - 6.0, y + 42.0, w + 12.0, h - 42.0 - 48.0 - 28.0 - self.bottom, 22.0, rgba(0x000000, 0.35));
        d.rect(Layer::Top, x + 8.0, y + 58.0, 48.0, 48.0, 14.0, rgba(0xFFFFFF, 0.10));
        d.icon(Layer::Top, icon, x + 20.0, y + 70.0, 24.0, rgba(c, 1.0));
        d.fit(Layer::Top, x + 70.0, y + 60.0, 16.0, FontW::Bold, rgba(INK, 1.0), &t, w - 78.0);
        // The ROM's own words can be long: four lines of them are enough to know what is wrong.
        for (i, l) in d.wrap(13.0, FontW::Medium, &sub, w - 78.0).iter().take(4).enumerate() { d.text(Layer::Top, x + 70.0, y + 83.0 + 18.0 * i as f32, 13.0, FontW::Medium, rgba(MUTED, 1.0), l); }
        if let apk::State::Sending { done, total, .. } = state {
            self.bar(d, Layer::Top, x + 8.0, y + 124.0, w - 16.0, done as f32 / total.max(1) as f32, GREEN);
            d.text(Layer::Top, x + 8.0, y + 138.0, 13.0, FontW::Medium, rgba(MUTED, 1.0), &format!("{:.1} / {:.1} MB", done as f64 / 1e6, total as f64 / 1e6));
        }
        let pick = if ready && !apk::busy() { Action::PickApk } else { Action::None };
        self.sheet_buttons(d, x, y + h - 48.0 - 14.0 - self.bottom, w, &[(tr!("Close"), "x", INK, Action::CloseSheet), (&tr!("Pick an APK").replace("APK", apk::kind()), "file-up", GREEN, pick)]);
    }

    /// iOS 27 alert: scales 1.2 -> 1 while fading in; dismissal only fades.
    fn dialog(&mut self, d: &mut Draw) {
        let k = self.dlg.value().clamp(0.0, 1.0);
        let (title, msg, yes) = match self.asked {
            Confirm::Remove => (tr!("Delete this ROM?"), tr!("Its apps and data in AndroGsi go too. Your zip stays."), tr!("Delete")),
            Confirm::Stop => (tr!("Stop the ROM?"), tr!("What is not saved in it is lost, as when a battery is pulled out."), tr!("Stop")),
        };
        if self.confirm.is_some() { self.hits.clear(); self.hit(0.0, 0.0, self.w, self.h, Action::No); }
        d.rect(Layer::TopUnder, 0.0, 0.0, self.w, self.h, 0.0, rgba(0x000000, 0.45 * k));
        let w = (self.w - 64.0).min(320.0);
        let lines = d.wrap(14.0, FontW::Medium, msg, w - 48.0);
        let h = 124.0 + 20.0 * lines.len() as f32;
        let sc = self.dlg_scale.value();
        let (cx, cy) = (self.w / 2.0, self.h / 2.0);
        d.top_alpha = k;
        d.glass_top(cx - w * sc / 2.0, cy - h * sc / 2.0, w * sc, h * sc, 32.0 * sc, GlassStyle { frost: 1.0, ..GlassStyle::tinted(0x1C1C1E, 0.96) });
        let oy = cy - h / 2.0;
        let at = |v: f32| cy + (v - cy) * sc;
        d.fit_center(Layer::Top, cx, at(oy + 22.0), 17.0 * sc, FontW::Bold, rgba(INK, 1.0), title, (w - 36.0) * sc);
        for (i, l) in lines.iter().enumerate() { d.text_center(Layer::Top, cx, at(oy + 52.0 + 20.0 * i as f32), 14.0 * sc, FontW::Medium, rgba(MUTED, 1.0), l); }
        let (bw, by) = ((w - 48.0) / 2.0, oy + h - 64.0);
        for (i, (label, c, a)) in [(tr!("Cancel"), INK, Action::No), (yes, RED, Action::Yes)].into_iter().enumerate() {
            let bx = cx - w / 2.0 + 18.0 + i as f32 * (bw + 12.0);
            if self.confirm.is_some() { self.hit(bx, by, bw, 46.0, a); }
            let p = self.down(a);
            let g = press_scale(bw, 46.0, p) * sc;
            let (mx, my) = (cx + (bx + bw / 2.0 - cx) * sc, at(by + 23.0));
            let st = if i == 1 { GlassStyle::tinted(RED, 0.3) } else { GlassStyle::tinted(0xFFFFFF, 0.1) };
            d.glass_top(mx - bw * g / 2.0, my - 23.0 * g, bw * g, 46.0 * g, 23.0 * g, GlassStyle { press: p.clamp(0.0, 1.0), ..st });
            d.fit_center(Layer::Top, mx, my - 9.5 * sc, 15.5 * sc, FontW::Bold, rgba(c, 1.0), label, (bw - 16.0) * sc);
        }
        d.top_alpha = 1.0;
    }

    fn bar_full(&self) -> f32 { (self.w - 48.0).min(330.0) }

    /// iOS 27's tab bar: a glass lens slides between the tabs, lifts while held and stretches with its speed; scrolling down makes
    /// the bar a circle with the current tab.
    fn tab_bar(&mut self, d: &mut Draw) {
        let c = self.compact.x;
        let cc = c.clamp(0.0, 1.0);
        let full = self.bar_full();
        let (bw, bh) = (full + (54.0 - full) * c, 66.0 + (54.0 - 66.0) * c);
        let lift = self.lift.x.clamp(0.0, 1.2);
        let grow = press_scale(bw, bh, lift * (1.0 - cc));
        let x0 = (self.w - full) / 2.0 + (24.0 - (self.w - full) / 2.0) * cc;
        let y0 = self.h - self.bottom - 12.0 - 66.0 + (66.0 - bh) / 2.0;
        let (gw, gh) = (bw * grow, bh * grow);
        let (x, y) = (x0 - (gw - bw) / 2.0, y0 - (gh - bh) / 2.0);
        d.shadow(Layer::TopUnder, x, y + 8.0, gw, gh, gh / 2.0, 22.0, rgba(0x000000, 0.4));
        d.glass_top(x, y, gw, gh, gh / 2.0, GlassStyle::bar());
        let (slot, fx, vis) = (full / 3.0, (self.w - full) / 2.0, 1.0 - cc);
        if vis > 0.01 {
            let v = (self.lens.v * slot).abs() / 1100.0;
            let lw = (slot - 8.0 + 16.0 * lift) / (1.0 - (v * 0.75).min(0.2));
            let lh = (bh - 10.0 + 16.0 * lift) * (1.0 - (v * 0.25).min(0.2));
            let ta = d.top_alpha;
            d.top_alpha *= vis;
            d.glass_top(fx + self.lens.x * slot + (slot - lw) / 2.0, y0 + (bh - lh) / 2.0, lw, lh, lh / 2.0, GlassStyle::lens(lift.min(1.0)));
            d.top_alpha = ta;
        }
        for (i, (icon, t)) in [("house", tr!("Home")), ("cpu", tr!("Device")), ("settings", tr!("Settings"))].into_iter().enumerate() {
            let col = mix(rgba(INK, 0.85), rgba(GREEN, 1.0), 1.0 - (self.lens.x - i as f32).abs().min(1.0));
            let sel = i == self.tab;
            let a = if sel { 1.0 } else { vis };
            if cc < 0.5 { self.hit(fx + slot * i as f32, y0, slot, bh, Action::Tab(i)); }
            if a < 0.01 { continue; }
            let far = fx + slot * (i as f32 + 0.5);
            let cx = if sel { far + (x0 + bw / 2.0 - far) * cc } else { far };
            let size = 24.0 + 4.0 * cc;
            let iy = y0 + bh / 2.0 - size / 2.0 - 9.0 * (1.0 - cc);
            d.icon(Layer::Top, icon, cx - size / 2.0, iy, size, [col[0], col[1], col[2], col[3] * a]);
            if cc < 0.95 { d.fit_center(Layer::Top, cx, iy + 29.0, 11.5, FontW::Bold, [col[0], col[1], col[2], col[3] * (1.0 - cc) * a], t, slot - 10.0); }
        }
        if cc >= 0.5 { self.hit(x0, y0, bw, bh, Action::ExpandBar); }
    }
}

/// The ROM has drawn something.
fn shown() -> bool { crate::androgpu::SCREEN.lock().unwrap().w > 0 }
