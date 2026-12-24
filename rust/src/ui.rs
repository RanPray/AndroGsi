//! The screens: Home, an ISO before and while it is imported, and androbios.
use crate::androbios::{self, Check};
use crate::atlas::FontW;
use crate::draw::*;
use crate::system::{self, Phase};
use crate::{i18n, input, iso, keys, machine, settings, tr};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action { Pick, Import, Home, Cancel, Start(usize), Boot(usize), Remove(usize), Show, ShareLog, Yes, No, Full, Exit, Leave, ToDesktop, Developer, Background, Settings, Languages, Language(usize), Next(usize), Log(bool), SendLog, Power, Keyboard, Key(u16) }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen { Home, New, Importing, Bios, Desktop, Settings, Languages, Log }

struct Hit { x: f32, y: f32, w: f32, h: f32, a: Action }
struct Touch { id: u64, x0: f32, y0: f32, y: f32, drag: bool, hit: Option<usize> }

pub struct Ui {
    pub w: f32,
    pub h: f32,
    pub top: f32,
    pub bottom: f32,
    pub screen: Screen,
    pub gpu: String,
    pub oses: Vec<system::Os>,
    pub picked: Option<(std::fs::File, iso::Iso, u64)>,
    /// Why the last ISO cannot run.
    pub refused: Option<String>,
    checks: Vec<Check>,
    boot_error: Option<String>,
    scroll: Scroll,
    hits: Vec<Hit>,
    touch: Option<Touch>,
    press: Spring,
    pressed: Action,
    /// The system whose deletion waits for a yes.
    confirm: Option<usize>,
    dlg: Fade,
    dlg_scale: Fade,
    trans: Spring,
    /// The system's screen alone, in landscape.
    pub full: bool,
    pad: crate::pad::Pad,
    /// The lines of the log page, and whether they are the whole log that is to be shared.
    log: (Vec<String>, bool),
    /// Ctrl, Alt and Super stay down until the next key.
    sticky: Vec<u16>,
    /// The screen the running system has.
    pub size: (u32, u32),
}

/// The settings that a tap moves on, and the values they can have; "" is how they come.
const CHOICES: [(&str, &[&str]); 5] = [("ram", &["", "2", "3", "4", "6", "8"]), ("cpus", &["", "1", "2", "4", "6"]), ("speed", &["", "fast", "slow"]), ("keys", &["", "off"]), ("gpu", &["", "off"])];

pub fn gb(n: u64) -> String { format!("{:.1} GB", n as f64 / 1e9) }

impl Ui {
    pub fn new() -> Self {
        Ui {
            w: 393.0, h: 852.0, top: 0.0, bottom: 0.0, screen: Screen::Home, gpu: String::new(), oses: system::installed(), picked: None, refused: None,
            checks: vec![], boot_error: None, scroll: Scroll::default(), hits: vec![], touch: None, press: Spring::stiff(0.0, 0.5, 300.0), pressed: Action::Home,
            confirm: None, dlg: Fade::new(0.0), dlg_scale: Fade::new(1.2), trans: Spring::ios(1.0, 1.0, 0.3),
            full: false, pad: Default::default(), log: (vec![], false), sticky: vec![], size: (1280, 720),
        }
    }

    pub fn go(&mut self, s: Screen) {
        if s == self.screen { return; }
        #[cfg(target_os = "android")]
        if (s == Screen::Desktop) != (self.screen == Screen::Desktop) { crate::android::desktop(s == Screen::Desktop); }
        self.screen = s;
        self.scroll = Scroll::default();
        self.trans = Spring { x: 0.0, v: 0.0, target: 1.0, ..self.trans };
        self.touch = None;
        if s == Screen::Home { self.oses = system::installed(); }
        if s == Screen::Bios { self.checks = androbios::checks(&self.gpu); self.boot_error = None; }
    }

    /// Back from Android's settings.
    pub fn look_again(&mut self) { if self.screen == Screen::Bios { self.checks = androbios::checks(&self.gpu); } }

    /// Back key; false when the app should go to the background.
    pub fn back(&mut self) -> bool {
        if self.confirm.is_some() { self.act(Action::No); return true; }
        if self.screen == Screen::Home { return false; }
        if self.full { self.act(Action::Exit); return true; }
        if matches!(self.screen, Screen::Languages | Screen::Log) { self.go(Screen::Settings); return true; }
        // An import goes on behind Home, whose card leads back.
        self.go(Screen::Home);
        true
    }

    /// An ISO came back from the file picker.
    pub fn open_iso(&mut self, file: std::fs::File, arch: &str) {
        self.refused = None;
        let size = file.metadata().map_or(0, |m| m.len());
        match system::check(&file, arch) {
            Ok(i) => { self.picked = Some((file, i, size)); self.go(Screen::New); }
            Err(e) => { self.refused = Some(e); self.go(Screen::Home); }
        }
    }

    pub fn update(&mut self, dt: f32) -> bool {
        if self.screen == Screen::Importing && system::phase() == Phase::Idle { self.go(Screen::Home); }
        if self.screen == Screen::Desktop && machine::state() != machine::State::On && self.full { self.act(Action::Exit); }
        self.press.step(dt) | self.trans.step(dt) | self.dlg.step(dt) | self.dlg_scale.step(dt) | self.scroll.step(dt)
    }

    /// `phase`: 0 down, 1 move, 2 up.
    pub fn touch(&mut self, id: u64, phase: u8, x: f32, y: f32) {
        // On the desktop everything that is no button is touchpad.
        if self.screen == Screen::Desktop && self.touch.as_ref().is_none_or(|t| t.id != id) && !(phase == 0 && self.over(x, y)) { return self.pad.touch(id, phase, x, y); }
        match phase {
            0 => {
                if self.touch.is_some() { return; }
                let hit = self.hits.iter().rposition(|h| x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h);
                if let Some(i) = hit { self.pressed = self.hits[i].a; self.press.target = 1.0; }
                self.scroll.vel = 0.0;
                self.touch = Some(Touch { id, x0: x, y0: y, y, drag: false, hit });
            }
            1 => {
                let Some(t) = self.touch.as_mut().filter(|t| t.id == id) else { return };
                if !t.drag && ((y - t.y0).abs() > 8.0 || (x - t.x0).abs() > 8.0) { t.drag = true; t.hit = None; self.press.target = 0.0; }
                if t.drag {
                    let (dy, s) = (y - t.y, &mut self.scroll);
                    s.dragging = true;
                    s.y -= if s.y < 0.0 || s.y > s.max.max(0.0) { dy * 0.45 } else { dy };
                    s.vel = -dy * 60.0;
                }
                t.y = y;
            }
            _ => {
                if self.touch.as_ref().is_none_or(|t| t.id != id) { return; }
                let t = self.touch.take().unwrap();
                self.press.target = 0.0;
                self.scroll.dragging = false;
                if let Some(a) = t.hit.and_then(|i| self.hits.get(i)).map(|h| h.a) { self.act(a); }
            }
        }
    }

    fn over(&self, x: f32, y: f32) -> bool { self.hits.iter().any(|h| x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h) }

    /// A key of a real keyboard, or of Android's. False when the app does not take it.
    pub fn key(&mut self, code: u16, down: bool) -> bool {
        if self.screen != Screen::Desktop || code == 0 { return false; }
        input::key(code, down);
        if !down { self.release(); }
        true
    }

    fn release(&mut self) { for k in self.sticky.drain(..) { input::key(k, false); } }

    /// A real mouse. In full screen its pointer can press the Exit button too.
    pub fn mouse(&mut self, dx: i32, dy: i32, wheel: i32) { if self.screen == Screen::Desktop { input::motion(dx, dy); if wheel != 0 { input::wheel(wheel); } } }
    pub fn mouse_button(&mut self, code: u16, down: bool) {
        if self.screen != Screen::Desktop { return; }
        let ([x, y, w, _], (px, py)) = (self.picture(), crate::androgpu::SCREEN.lock().unwrap().cursor_at);
        let k = w / self.size.0 as f32;
        if self.full && down && self.over(x + px as f32 * k, y + py as f32 * k) { return self.act(Action::Exit); }
        input::button(code, down);
    }

    /// Where the system's screen is, in dp.
    fn picture(&self) -> [f32; 4] {
        let (sw, sh) = (self.size.0 as f32, self.size.1 as f32);
        let (w, h) = if self.full { let k = (self.w / sw).min(self.h / sh); (sw * k, sh * k) } else { (self.w, self.w * sh / sw) };
        if self.full { [(self.w - w) / 2.0, (self.h - h) / 2.0, w, h] } else { [0.0, self.top + 60.0, w, h] }
    }

    /// A mouse wheel, `dy` in dp.
    pub fn wheel(&mut self, dy: f32) { self.scroll.y += dy; self.scroll.vel = 0.0; }

    pub fn act(&mut self, a: Action) {
        match a {
            Action::Pick => {
                #[cfg(target_os = "android")]
                crate::android::pick_iso();
            }
            Action::Import => if let Some((f, i, _)) = self.picked.take() { system::import(f, i); self.go(Screen::Importing); },
            Action::Home => { if !system::busy() { system::set(Phase::Idle); } self.go(Screen::Home); }
            Action::Cancel => system::cancel(),
            Action::Show => self.go(Screen::Importing),
            Action::Start(_) => { if !system::busy() { system::set(Phase::Idle); } self.oses = system::installed(); self.go(Screen::Bios); }
            Action::Boot(i) => if let Some(os) = self.oses.get(i) {
                // The shape of the phone held sideways, at a size a desktop fits in and a CPU can draw.
                let long = self.w.max(self.h) / self.w.min(self.h);
                self.size = (((720.0 * long / 8.0) as u32 * 8).clamp(960, 1720), 720);
                self.boot_error = androbios::boot(os, self.size).err();
                if self.boot_error.is_none() { self.go(Screen::Desktop); }
            },
            Action::Leave => self.go(Screen::Home),
            Action::Background => {
                #[cfg(target_os = "android")]
                crate::android::ask_background();
            }
            Action::Developer => {
                #[cfg(target_os = "android")]
                crate::android::developer_options();
            }
            Action::ToDesktop => self.go(Screen::Desktop),
            Action::Full | Action::Exit => {
                self.full = a == Action::Full;
                #[cfg(target_os = "android")]
                crate::android::fullscreen(self.full);
            }
            Action::Power => if machine::state() == machine::State::On { self.confirm = Some(usize::MAX); self.dlg_scale.snap(1.2); self.dlg.set(1.0); self.dlg_scale.set(1.0); },
            Action::Keyboard => {
                #[cfg(target_os = "android")]
                crate::android::soft_keyboard();
            }
            Action::Key(k @ (keys::CTRL | keys::ALT | keys::SUPER)) => {
                if let Some(i) = self.sticky.iter().position(|s| *s == k) { self.sticky.remove(i); input::key(k, false); }
                else { self.sticky.push(k); input::key(k, true); }
            }
            Action::Key(k) => { input::key(k, true); input::key(k, false); self.release(); }
            Action::Settings => self.go(Screen::Settings),
            Action::Languages => self.go(Screen::Languages),
            Action::Language(i) => { i18n::choose(i); self.go(Screen::Settings); }
            Action::Next(i) => { let (name, all) = CHOICES[i]; settings::next(name, all); }
            // What will be sent is seen first.
            Action::ShareLog => { self.log = (crate::logs::collect(&self.gpu), true); self.go(Screen::Log); }
            Action::Log(whole) => { self.log = (if whole { crate::logs::collect(&self.gpu) } else { machine::last_log() }, whole); self.go(Screen::Log); }
            Action::SendLog => {
                #[cfg(target_os = "android")]
                crate::android::share_text(&self.log.0.join("\n"));
            }
            Action::Remove(i) => {
                self.confirm = Some(i);
                self.dlg_scale.snap(1.2);
                self.dlg.set(1.0);
                self.dlg_scale.set(1.0);
            }
            Action::No => { self.confirm = None; self.dlg.set(0.0); }
            Action::Yes => {
                if self.confirm == Some(usize::MAX) { self.confirm = None; machine::power(); }
                if let Some(i) = self.confirm.take().filter(|i| *i < self.oses.len()) { system::remove(&self.oses.remove(i).dir); }
                self.dlg.set(0.0);
            }
        }
    }

    // ---------- Drawing ----------

    pub fn build(&mut self, d: &mut Draw) {
        self.hits.clear();
        d.alpha = self.trans.x.clamp(0.0, 1.0);
        match self.screen {
            Screen::Home => self.home(d),
            Screen::New => self.new_os(d),
            Screen::Importing => self.importing(d),
            Screen::Bios => self.bios(d),
            Screen::Desktop => self.desktop(d),
            Screen::Settings => self.settings(d),
            Screen::Languages => self.languages(d),
            Screen::Log => self.log(d),
        }
        d.alpha = 1.0;
        if self.confirm.is_some() || self.dlg.value() > 0.005 { self.dialog(d); }
    }

    fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, a: Action) { self.hits.push(Hit { x, y, w, h, a }); }
    fn down(&self, a: Action) -> f32 { if self.pressed == a { self.press.x.max(0.0) } else { 0.0 } }
    fn card(&self, d: &mut Draw, x: f32, y: f32, w: f32, h: f32) { d.rect(Layer::Scene, x, y, w, h, 26.0, rgba(0x1C1C1E, 1.0)); }

    /// A glass button above the page. `main`: the green one. Without an action it is switched off.
    fn button(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, label: &str, main: bool, a: Option<Action>) {
        let (h, p) = (52.0, a.map_or(0.0, |a| self.down(a)));
        if let Some(a) = a { self.hit(x, y, w, h, a); }
        let k = press_scale(w, h, p);
        let g = if main && a.is_some() { GlassStyle::tinted(GREEN, 0.82) } else { GlassStyle::tinted(0x2C2C2E, 0.6) };
        d.glass_top(x - w * (k - 1.0) / 2.0, y - h * (k - 1.0) / 2.0, w * k, h * k, h * k / 2.0, GlassStyle { press: p.clamp(0.0, 1.0), ..g });
        let c = if a.is_none() { rgba(INK, 0.4) } else if main { rgba(0x06140C, 1.0) } else { rgba(INK, 1.0) };
        d.fit_center(Layer::Top, x + w / 2.0, y + 15.5, 17.0, FontW::Bold, c, label, w - 24.0);
    }

    /// The row of glass buttons at the foot of a page, over what scrolls beneath it.
    fn foot(&mut self, d: &mut Draw, list: &[(&str, bool, Option<Action>)]) {
        let (x, w) = self.column();
        let bw = (w - 12.0 * (list.len() as f32 - 1.0)) / list.len() as f32;
        for (i, (label, main, a)) in list.iter().enumerate() { self.button(d, x + (bw + 12.0) * i as f32, self.h - self.bottom - 72.0, bw, label, *main, *a); }
    }

    /// The column that the pages use: all of a phone's width, the middle of a wider screen.
    fn column(&self) -> (f32, f32) { let w = (self.w - 32.0).min(520.0); ((self.w - w) / 2.0, w) }

    fn title(&mut self, d: &mut Draw, t: &str, sub: &str) -> f32 {
        let (x, w) = self.column();
        let y = self.top + 18.0 - self.scroll.y;
        let y = y + d.para(Layer::Scene, x + 8.0, y, 32.0, FontW::Black, rgba(INK, 1.0), t, w - 16.0) + 4.0;
        y + d.para(Layer::Scene, x + 8.0, y, 15.0, FontW::Medium, rgba(MUTED, 1.0), sub, w - 16.0) + 20.0
    }

    /// `y`: where the page ends; it scrolls clear of the foot.
    fn end(&mut self, y: f32) { self.scroll.max = (y + self.scroll.y - (self.h - self.bottom - 92.0)).max(0.0); }

    /// A line with an icon in a tile, as in a card's list. Returns its height.
    fn row(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, icon: &'static str, c: u32, t: &str, sub: &str, sub_c: u32) -> f32 {
        d.rect(Layer::Scene, x + 16.0, y + 14.0, 44.0, 44.0, 13.0, rgba(0x2C2C2E, 1.0));
        d.icon(Layer::Scene, icon, x + 27.0, y + 25.0, 22.0, rgba(c, 1.0));
        d.fit(Layer::Scene, x + 74.0, y + 15.0, 16.0, FontW::Bold, rgba(INK, 1.0), t, w - 92.0);
        let h = d.para(Layer::Scene, x + 74.0, y + 38.0, 13.0, FontW::Medium, rgba(sub_c, 1.0), sub, w - 92.0);
        (h + 52.0).max(72.0)
    }

    fn home(&mut self, d: &mut Draw) {
        let (x, w) = self.column();
        let mut y = self.top + 18.0 - self.scroll.y;
        d.logo(Layer::Scene, x + 8.0, y, 44.0);
        d.text(Layer::Scene, x + 64.0, y + 2.0, 32.0, FontW::Black, rgba(INK, 1.0), "AndroGsi");
        d.icon(Layer::Scene, "settings", x + w - 34.0, y + 10.0, 24.0, rgba(INK, 0.9));
        self.hit(x + w - 52.0, y - 4.0, 60.0, 54.0, Action::Settings);
        y += 66.0;
        let phase = system::phase();
        if system::busy() {
            self.card(d, x, y, w, 72.0);
            self.row(d, x, y, w, "package", GREEN, &system::name(), tr!("Being imported. Tap to see it."), GREEN);
            self.hit(x, y, w, 72.0, Action::Show);
            y += 86.0;
        }
        if machine::state() == machine::State::On {
            self.card(d, x, y, w, 72.0);
            self.row(d, x, y, w, "terminal", GREEN, &system::name(), tr!("Is running. Tap to see its screen."), GREEN);
            self.hit(x, y, w, 72.0, Action::ToDesktop);
            y += 86.0;
        }
        for i in 0..self.oses.len() {
            self.card(d, x, y, w, 72.0);
            let (name, size) = (self.oses[i].name.clone(), gb(self.oses[i].size));
            self.row(d, x, y, w - 52.0, "hard-drive", GREEN, &name, &format!("ARM64 · {size}"), MUTED);
            d.icon(Layer::Scene, "trash-2", x + w - 42.0, y + 26.0, 20.0, rgba(RED, 1.0));
            self.hit(x, y, w - 64.0, 72.0, Action::Start(i));
            self.hit(x + w - 64.0, y, 64.0, 72.0, Action::Remove(i));
            y += 86.0;
        }
        if let Some(r) = self.refused.as_deref().map(i18n::translated) {
            let h = d.wrap(14.0, FontW::Medium, r, w - 76.0).len() as f32 * 14.0 * 1.38 + 34.0;
            self.card(d, x, y, w, h);
            d.icon(Layer::Scene, "circle-x", x + 20.0, y + 17.0, 22.0, rgba(RED, 1.0));
            d.para(Layer::Scene, x + 56.0, y + 17.0, 14.0, FontW::Medium, rgba(INK, 1.0), r, w - 76.0);
            y += h + 14.0;
        }
        let from = y;
        // The card's height is known after its rows, so it is drawn first with the height they had to have.
        let subs = [(tr!("The file name says arm64 or aarch64"), GREEN), (tr!("For Intel and AMD PCs. Cannot run on a phone's chip."), MUTED), (tr!("Recognised, does not start yet"), MUTED)];
        let hs: Vec<f32> = subs.iter().map(|(s, _)| (d.wrap(13.0, FontW::Medium, s, w - 92.0).len() as f32 * 13.0 * 1.38 + 52.0).max(72.0)).collect();
        self.card(d, x, from, w, hs.iter().sum());
        for (i, (icon, c, t)) in [("circle-check", GREEN, "Linux ARM64"), ("triangle-alert", AMBER, "x86 / x64 / amd64"), ("info", INK, "Windows 11 ARM")].into_iter().enumerate() {
            y += self.row(d, x, y, w, icon, c, t, subs[i].0, subs[i].1);
        }
        y += 12.0;
        d.icon(Layer::Scene, "scroll-text", x + 12.0, y + 11.0, 18.0, rgba(MUTED, 1.0));
        d.text(Layer::Scene, x + 38.0, y + 11.0, 14.0, FontW::Medium, rgba(MUTED, 1.0), tr!("Share the log"));
        self.hit(x, y, w / 2.0, 44.0, Action::ShareLog);
        let v = format!("{} · {}", crate::VERSION, crate::build());
        let vw = d.measure(12.5, FontW::Medium, &v);
        d.text(Layer::Scene, x + w - 12.0 - vw, y + 12.0, 12.5, FontW::Medium, rgba(MUTED, 0.8), &v);
        self.end(y + 44.0);
        let idle = !matches!(phase, Phase::Copying { .. } | Phase::Verifying { .. });
        self.foot(d, &[(tr!("Import ISO"), true, idle.then_some(Action::Pick))]);
    }

    fn new_os(&mut self, d: &mut Draw) {
        let Some((name, image, files, size)) = self.picked.as_ref().map(|(_, i, s)| (i.name.clone(), match &i.kind { iso::Kind::Linux(s) => s[0].title.clone(), _ => String::new() }, i.files.len(), *s)) else { return self.go(Screen::Home) };
        let (x, w) = self.column();
        let y = self.title(d, &name, tr!("Linux for ARM64: made for the kind of CPU that phones have."));
        let free = system::free_space();
        let enough = free >= size;
        let rows = [("package", tr!("Size of the ISO"), gb(size), INK), ("folder-open", tr!("Files in it"), files.to_string(), INK),
            ("terminal", tr!("Starts as"), image, INK), ("hard-drive", tr!("Free storage"), gb(free), if enough { GREEN } else { RED })];
        self.card(d, x, y, w, 52.0 * rows.len() as f32);
        for (i, (icon, k, v, c)) in rows.iter().enumerate() {
            let ry = y + 52.0 * i as f32;
            d.icon(Layer::Scene, icon, x + 18.0, ry + 16.0, 20.0, rgba(INK, 0.95));
            let kw = d.text(Layer::Scene, x + 52.0, ry + 16.0, 16.0, FontW::Medium, rgba(INK, 1.0), k);
            let room = w - 84.0 - kw;
            let vw = d.measure(15.0, FontW::Bold, v).min(room);
            d.fit(Layer::Scene, x + w - 18.0 - vw, ry + 16.5, 15.0, FontW::Bold, rgba(*c, 1.0), v, room);
        }
        self.end(y + 52.0 * rows.len() as f32);
        self.foot(d, &[(tr!("Cancel"), false, Some(Action::Home)), (tr!("Import"), true, enough.then_some(Action::Import))]);
    }

    fn importing(&mut self, d: &mut Draw) {
        let (phase, name) = (system::phase(), system::name());
        let (x, w) = self.column();
        let sub = match phase { Phase::Imported(_) => tr!("Imported."), Phase::Failed(_) => tr!("The import stopped."), _ => tr!("You can leave the app: a notification stays until it is done.") };
        let y = self.title(d, &name, sub);
        // What was copied, and then what was compared, each a count of bytes.
        let (now, done, total) = match &phase {
            Phase::Copying { done, total, .. } => (1, *done, *total),
            Phase::Verifying { done, total } => (2, *done, *total),
            Phase::Imported(_) => (4, 1, 1),
            _ => (0, 0, 1),
        };
        let failed = if let Phase::Failed(e) = &phase { Some(i18n::translated(e)) } else { None };
        let (k, c) = (done as f32 / total.max(1) as f32, if failed.is_some() { RED } else { GREEN });
        self.card(d, x, y, w, 104.0);
        let head = match now { 1 => tr!("Copying"), 2 => tr!("Comparing"), 4 => tr!("Done"), _ => tr!("Stopped") };
        d.text(Layer::Scene, x + 20.0, y + 16.0, 22.0, FontW::Bold, rgba(INK, 1.0), head);
        if failed.is_none() {
            let pct = format!("{:.0}%", (k * 100.0).floor());
            let pw = d.measure(22.0, FontW::Black, &pct);
            d.text(Layer::Scene, x + w - 20.0 - pw, y + 16.0, 22.0, FontW::Black, rgba(GREEN, 1.0), &pct);
        }
        d.rect(Layer::Scene, x + 20.0, y + 54.0, w - 40.0, 8.0, 4.0, rgba(0xFFFFFF, 0.12));
        d.rect(Layer::Scene, x + 20.0, y + 54.0, ((w - 40.0) * k).max(8.0), 8.0, 4.0, rgba(c, 1.0));
        if now == 1 || now == 2 { d.text(Layer::Scene, x + 20.0, y + 74.0, 13.0, FontW::Medium, rgba(MUTED, 1.0), &format!("{} / {}", gb(done), gb(total))); }
        let y = y + 118.0;
        // The log fills the page down to the buttons, its newest line last.
        let (line, h) = (15.0, (self.h - self.bottom - 96.0 - y - if failed.is_some() { 70.0 } else { 0.0 }).max(200.0));
        d.rect(Layer::Scene, x, y, w, h, 22.0, rgba(0x050506, 1.0));
        let log = system::LINES.lock().unwrap();
        let (rows, cols) = (((h - 28.0) / line) as usize, ((w - 32.0) / d.measure(10.0, FontW::Mono, "0")) as usize);
        for (i, l) in log[log.len().saturating_sub(rows)..].iter().enumerate() {
            let c = if l.contains("] stopped") { RED } else if l.contains("] copy:") { 0xB8B8BD } else { INK };
            // Too long: the middle goes, so that the time and the size stay.
            let n = l.chars().count();
            let l = if n <= cols { l.clone() } else { l.chars().take(cols / 2).chain(['…']).chain(l.chars().skip(n + 1 + cols / 2 - cols)).collect() };
            d.text(Layer::Scene, x + 16.0, y + 14.0 + line * i as f32, 10.0, FontW::Mono, rgba(c, 1.0), &l);
        }
        drop(log);
        let mut y = y + h + 14.0;
        if let Some(e) = failed { y += d.para(Layer::Scene, x + 8.0, y, 15.0, FontW::Medium, rgba(RED, 1.0), e, w - 16.0); }
        self.end(y);
        match phase {
            Phase::Imported(_) => self.foot(d, &[(tr!("Back"), false, Some(Action::Home)), (tr!("Start"), true, Some(Action::Start(0)))]),
            Phase::Failed(_) => self.foot(d, &[(tr!("Back"), false, Some(Action::Home))]),
            _ => self.foot(d, &[(tr!("Cancel"), false, Some(Action::Cancel))]),
        }
    }

    fn bios(&mut self, d: &mut Draw) {
        let (x, w) = self.column();
        let y = self.title(d, "androbios", tr!("Checks the phone, then starts the system you pick."));
        self.card(d, x, y, w, 46.0 * self.checks.len() as f32 + 12.0);
        for (i, c) in self.checks.iter().enumerate() {
            let ry = y + 6.0 + 46.0 * i as f32;
            d.icon(Layer::Scene, if c.ok { "circle-check" } else { "triangle-alert" }, x + 18.0, ry + 13.0, 20.0, rgba(if c.ok { GREEN } else { AMBER }, 1.0));
            let kw = d.text(Layer::Scene, x + 50.0, ry + 13.5, 15.5, FontW::Bold, rgba(INK, 1.0), c.name);
            let room = w - 80.0 - kw;
            let vw = d.measure(14.0, FontW::Medium, &c.value).min(room);
            d.fit(Layer::Scene, x + w - 18.0 - vw, ry + 14.5, 14.0, FontW::Medium, rgba(MUTED, 1.0), &c.value, room);
        }
        let mut y = y + 46.0 * self.checks.len() as f32 + 30.0;
        for (on, t, a) in [
            (androbios::process_limit(), tr!("Android ends a system that runs more than 32 programs. Tap here, turn on \"Disable child process restrictions\" and come back."), Action::Developer),
            (androbios::paused_behind(), tr!("Android can pause the system while you use another app. Tap here to let AndroGsi run in the background."), Action::Background),
        ] {
            if !on { continue; }
            let h = d.wrap(14.0, FontW::Medium, t, w - 76.0).len() as f32 * 14.0 * 1.38 + 34.0;
            self.card(d, x, y - 16.0, w, h);
            d.icon(Layer::Scene, "triangle-alert", x + 20.0, y + 1.0, 22.0, rgba(AMBER, 1.0));
            d.para(Layer::Scene, x + 56.0, y + 1.0, 14.0, FontW::Medium, rgba(INK, 1.0), t, w - 76.0);
            self.hit(x, y - 16.0, w, h, a);
            y += h + 14.0;
        }
        d.text(Layer::Scene, x + 12.0, y, 13.0, FontW::Bold, rgba(MUTED, 1.0), tr!("BOOT FROM"));
        y += 24.0;
        for i in 0..self.oses.len() {
            let p = self.down(Action::Boot(i)).clamp(0.0, 1.0);
            self.card(d, x, y, w, 72.0);
            if p > 0.01 { d.rect(Layer::Scene, x, y, w, 72.0, 26.0, rgba(0xFFFFFF, 0.08 * p)); }
            let (name, sub) = (self.oses[i].name.clone(), format!("system.iso · {}", gb(self.oses[i].size)));
            self.row(d, x, y, w - 34.0, "hard-drive", GREEN, &name, &sub, MUTED);
            d.icon(Layer::Scene, "chevron-right", x + w - 36.0, y + 27.0, 18.0, rgba(MUTED, 1.0));
            self.hit(x, y, w, 72.0, Action::Boot(i));
            y += 84.0;
        }
        if let Some(e) = self.boot_error.as_deref().map(i18n::translated) {
            d.icon(Layer::Scene, "circle-alert", x + 10.0, y + 8.0, 22.0, rgba(AMBER, 1.0));
            y += 8.0 + d.para(Layer::Scene, x + 44.0, y + 8.0, 15.0, FontW::Medium, rgba(INK, 1.0), e, w - 52.0);
        }
        self.end(y);
        self.foot(d, &[(tr!("Back"), false, Some(Action::Home))]);
    }

    fn settings(&mut self, d: &mut Draw) {
        let (x, w) = self.column();
        let mut y = self.title(d, tr!("Settings"), tr!("For the next start of a system."));
        let ram = settings::number("ram").map_or(tr!("Auto").to_string(), |g| format!("{g} GB"));
        let cpus = settings::number("cpus").map_or(tr!("All").to_string(), |n| n.to_string());
        let speed = match settings::get("speed").as_deref() { Some("slow") => tr!("Slow"), Some("fast") => tr!("Fast"), _ => tr!("Normal") };
        let keys = if settings::keys() { tr!("On") } else { tr!("Off") };
        type Line = (&'static str, &'static str, String, Action);
        let mut system: Vec<Line> = vec![("memory-stick", tr!("RAM for the system"), ram, Action::Next(0)), ("cpu", tr!("CPU cores"), cpus, Action::Next(1))];
        if crate::virgl::offered() { system.push(("package", tr!("Graphics on the GPU"), if settings::accelerated() { tr!("On") } else { tr!("Off") }.into(), Action::Next(4))); }
        let groups: [(&str, Vec<Line>); 3] = [
            (tr!("SYSTEM"), system),
            (tr!("CONTROLS"), vec![("gauge", tr!("Pointer speed"), speed.into(), Action::Next(2)), ("keyboard", tr!("Key row"), keys.into(), Action::Next(3)), ("languages", tr!("Language"), i18n::name().into(), Action::Languages)]),
            (tr!("HELP"), vec![("scroll-text", tr!("Boot log"), String::new(), Action::Log(false)), ("share-2", tr!("Share the log"), String::new(), Action::Log(true))]),
        ];
        for (head, lines) in groups {
            d.text(Layer::Scene, x + 12.0, y, 13.0, FontW::Bold, rgba(MUTED, 1.0), head);
            y += 24.0;
            self.card(d, x, y, w, 54.0 * lines.len() as f32);
            for (icon, t, v, a) in lines {
                let p = self.down(a).clamp(0.0, 1.0);
                if p > 0.01 { d.rect(Layer::Scene, x + 6.0, y + 4.0, w - 12.0, 46.0, 18.0, rgba(0xFFFFFF, 0.08 * p)); }
                d.icon(Layer::Scene, icon, x + 18.0, y + 17.0, 20.0, rgba(INK, 0.95));
                let vw = d.measure(14.5, FontW::Medium, &v).min(w * 0.45);
                d.fit(Layer::Scene, x + 52.0, y + 17.5, 16.0, FontW::Medium, rgba(INK, 1.0), t, w - 100.0 - vw);
                d.fit(Layer::Scene, x + w - 40.0 - vw, y + 18.5, 14.5, FontW::Medium, rgba(MUTED, 1.0), &v, vw + 0.5);
                d.icon(Layer::Scene, "chevron-right", x + w - 34.0, y + 19.0, 16.0, rgba(MUTED, 0.8));
                self.hit(x, y, w, 54.0, a);
                y += 54.0;
            }
            y += 22.0;
        }
        d.para(Layer::Scene, x + 12.0, y - 6.0, 13.0, FontW::Medium, rgba(MUTED, 1.0), tr!("A real keyboard and mouse are more comfortable"), w - 24.0);
        self.end(y + 30.0);
        self.foot(d, &[(tr!("Back"), false, Some(Action::Home))]);
    }

    fn languages(&mut self, d: &mut Draw) {
        let (x, w) = self.column();
        let y = self.title(d, tr!("Language"), "");
        self.card(d, x, y, w, 50.0 * (i18n::LANGS.len() + 1) as f32);
        for i in 0..=i18n::LANGS.len() {
            let ry = y + 50.0 * i as f32;
            let t = if i == 0 { tr!("As the phone") } else { i18n::LANGS[i - 1].name };
            d.fit(Layer::Scene, x + 20.0, ry + 15.0, 16.0, FontW::Medium, rgba(INK, 1.0), t, w - 70.0);
            if i18n::chosen() == i { d.icon(Layer::Scene, "check", x + w - 40.0, ry + 15.0, 20.0, rgba(GREEN, 1.0)); }
            self.hit(x, ry, w, 50.0, Action::Language(i));
        }
        self.end(y + 50.0 * (i18n::LANGS.len() + 1) as f32);
        self.foot(d, &[(tr!("Back"), false, Some(Action::Settings))]);
    }

    fn log(&mut self, d: &mut Draw) {
        let (x, w) = self.column();
        let whole = self.log.1;
        let y = self.title(d, if whole { tr!("Share the log") } else { tr!("Boot log") }, if whole { tr!("This is all that is sent. None of your files are in it.") } else { tr!("What the kernel and the system wrote at the last start.") });
        let cols = ((w - 16.0) / d.measure(8.5, FontW::Mono, "0")) as usize;
        let mut ry = y;
        for l in &self.log.0 {
            // Long lines go on in the next row; only rows that show are drawn.
            let c: Vec<char> = l.chars().collect();
            for part in c.chunks(cols.max(1)).chain(c.is_empty().then_some(&[][..])) {
                if ry > -20.0 && ry < self.h { d.text(Layer::Scene, x + 8.0, ry, 8.5, FontW::Mono, rgba(if l.starts_with("==") { GREEN } else { 0xC8C8CC }, 1.0), &part.iter().collect::<String>()); }
                ry += 13.0;
            }
        }
        if self.log.0.is_empty() { d.text(Layer::Scene, x + 8.0, y, 15.0, FontW::Medium, rgba(INK, 1.0), tr!("Nothing yet")); }
        self.end(ry);
        if whole { self.foot(d, &[(tr!("Back"), false, Some(Action::Settings)), (tr!("Share"), true, Some(Action::SendLog))]); }
        else { self.foot(d, &[(tr!("Back"), false, Some(Action::Settings))]); }
    }

    fn desktop(&mut self, d: &mut Draw) {
        let on = machine::state() == machine::State::On;
        let pic @ [px, py, pw, ph] = self.picture();
        d.screen(pic);
        if self.full {
            let (w, h) = (d.measure(14.0, FontW::Bold, tr!("Exit")) + 32.0, 36.0);
            let (x, y) = (self.w - w - 16.0, self.h - h - 14.0);
            d.glass_top(x, y, w, h, 18.0, GlassStyle::tinted(0x2C2C2E, 0.35));
            d.text(Layer::Top, x + 16.0, y + 9.5, 14.0, FontW::Bold, rgba(INK, 0.95), tr!("Exit"));
            self.hit(x - 8.0, y - 8.0, w + 24.0, h + 22.0, Action::Exit);
            return;
        }
        d.fit(Layer::Scene, 20.0, self.top + 17.0, 20.0, FontW::Black, rgba(INK, 1.0), &system::name(), self.w - 190.0);
        for (i, (icon, a)) in [("power", Action::Power), ("maximize", Action::Full), ("chevron-down", Action::Leave)].into_iter().enumerate() {
            let x = self.w - 160.0 + 50.0 * i as f32;
            self.key_cap(d, x, self.top + 9.0, 42.0, 42.0, None, Some(icon), a, false);
        }
        // Until the system has a screen: what its kernel says.
        if crate::androgpu::SCREEN.lock().unwrap().w == 0 {
            let all = machine::CONSOLE.lock().unwrap();
            let rows = ((ph - 16.0) / 11.0) as usize;
            for (i, l) in all[all.len().saturating_sub(rows)..].iter().enumerate() {
                let l: String = l.chars().take(((pw - 20.0) / d.measure(7.5, FontW::Mono, "0")) as usize).collect();
                d.text(Layer::Scene, px + 10.0, py + 8.0 + 11.0 * i as f32, 7.5, FontW::Mono, rgba(0xB8B8BD, 1.0), &l);
            }
        }
        let y = py + ph + 14.0;
        if !on {
            let why = match machine::state() { machine::State::Ended(w) if !w.is_empty() => w, _ => tr!("The system is off.").to_string() };
            d.para(Layer::Scene, 24.0, y + 6.0, 15.0, FontW::Medium, rgba(INK, 1.0), &why, self.w - 48.0);
            return self.foot(d, &[(tr!("Share the log"), false, Some(Action::ShareLog)), (tr!("Back"), true, Some(Action::Leave))]);
        }
        use keys::*;
        let show = settings::keys();
        let rows: [[(&str, Option<&'static str>, u16); 5]; 2] = [[("Esc", None, ESC), ("Tab", None, TAB), ("Super", None, SUPER), ("", Some("chevron-up"), UP), ("", Some("keyboard"), 0)],
            [("Ctrl", None, CTRL), ("Alt", None, ALT), ("", Some("chevron-left"), LEFT), ("", Some("chevron-down"), DOWN), ("", Some("chevron-right"), RIGHT)]];
        let (gap, kh) = (8.0, 46.0);
        let kw = (self.w - 32.0 - gap * 4.0) / 5.0;
        let ky = self.h - self.bottom - 14.0 - if show { 2.0 * kh + gap } else { 0.0 };
        for (r, row) in rows.into_iter().enumerate().filter(|_| show) {
            for (c, (t, icon, code)) in row.into_iter().enumerate() {
                let a = if code == 0 { Action::Keyboard } else { Action::Key(code) };
                self.key_cap(d, 16.0 + (kw + gap) * c as f32, ky + (kh + gap) * r as f32, kw, kh, Some(t).filter(|t| !t.is_empty()), icon, a, self.sticky.contains(&code));
            }
        }
        let h = ky - y - 14.0;
        if h < 60.0 { return; }
        d.rect(Layer::Scene, 16.0, y, self.w - 32.0, h, 28.0, rgba(0x1C1C1E, 1.0));
        let (cx, cy) = (self.w / 2.0, y + h / 2.0);
        d.fit_center(Layer::Scene, cx, cy - 30.0, 15.0, FontW::Bold, rgba(INK, 0.9), tr!("Touchpad"), self.w - 72.0);
        d.fit_center(Layer::Scene, cx, cy - 6.0, 13.0, FontW::Medium, rgba(MUTED, 1.0), tr!("Tap to click, two fingers to right-click and scroll"), self.w - 72.0);
        d.fit_center(Layer::Scene, cx, cy + 14.0, 13.0, FontW::Medium, rgba(MUTED, 1.0), tr!("A real keyboard and mouse are more comfortable"), self.w - 72.0);
    }

    /// A small glass key with a word or an icon.
    #[allow(clippy::too_many_arguments)]
    fn key_cap(&mut self, d: &mut Draw, x: f32, y: f32, w: f32, h: f32, t: Option<&str>, icon: Option<&'static str>, a: Action, on: bool) {
        self.hit(x, y, w, h, a);
        let p = self.down(a);
        let k = press_scale(w, h, p);
        let g = if on { GlassStyle::tinted(GREEN, 0.82) } else { GlassStyle::tinted(0x2C2C2E, 0.6) };
        d.glass_top(x - w * (k - 1.0) / 2.0, y - h * (k - 1.0) / 2.0, w * k, h * k, (h * k / 2.0).min(18.0), GlassStyle { press: p.clamp(0.0, 1.0), ..g });
        let c = rgba(if on { 0x06140C } else { INK }, 1.0);
        if let Some(t) = t { d.fit_center(Layer::Top, x + w / 2.0, y + h / 2.0 - 9.0, 15.0, FontW::Bold, c, t, w - 10.0); }
        if let Some(i) = icon { d.icon(Layer::Top, i, x + w / 2.0 - 10.0, y + h / 2.0 - 10.0, 20.0, c); }
    }

    fn dialog(&mut self, d: &mut Draw) {
        let k = self.dlg.value().clamp(0.0, 1.0);
        let off = self.screen == Screen::Desktop;
        if self.confirm.is_some() { self.hits.clear(); self.hit(0.0, 0.0, self.w, self.h, Action::No); }
        d.top_alpha = k;
        d.rect(Layer::Top, 0.0, 0.0, self.w, self.h, 0.0, rgba(0x000000, 0.55));
        let w = (self.w - 64.0).min(320.0);
        let lines = d.wrap(14.0, FontW::Medium, if off { tr!("The system shuts down by itself, like a PC when its power button is pressed.") } else { tr!("The imported ISO is deleted from the app. Your own file stays.") }, w - 48.0);
        let h = 124.0 + 20.0 * lines.len() as f32;
        let sc = self.dlg_scale.value();
        let (cx, cy) = (self.w / 2.0, self.h / 2.0);
        let at = |v: f32| cy + (v - h / 2.0) * sc; // from the panel's top
        d.rect(Layer::Top, cx - w * sc / 2.0, at(0.0), w * sc, h * sc, 32.0 * sc, rgba(0x1C1C1E, 1.0));
        d.fit_center(Layer::Top, cx, at(22.0), 17.0 * sc, FontW::Bold, rgba(INK, 1.0), if off { tr!("Shut down?") } else { tr!("Delete this system?") }, (w - 36.0) * sc);
        for (i, l) in lines.iter().enumerate() { d.text_center(Layer::Top, cx, at(52.0 + 20.0 * i as f32), 14.0 * sc, FontW::Medium, rgba(MUTED, 1.0), l); }
        let bw = (w - 48.0) / 2.0;
        for (i, (label, c, a)) in [(tr!("Cancel"), INK, Action::No), (if off { tr!("Shut down") } else { tr!("Delete") }, RED, Action::Yes)].into_iter().enumerate() {
            let bx = cx - w / 2.0 + 18.0 + i as f32 * (bw + 12.0);
            if self.confirm.is_some() { self.hit(bx, cy + h / 2.0 - 64.0, bw, 46.0, a); }
            let g = press_scale(bw, 46.0, self.down(a)) * sc;
            let (mx, my) = (cx + (bx + bw / 2.0 - cx) * sc, at(h - 41.0));
            d.rect(Layer::Top, mx - bw * g / 2.0, my - 23.0 * g, bw * g, 46.0 * g, 23.0 * g, rgba(0x2C2C2E, 1.0));
            d.fit_center(Layer::Top, mx, my - 9.5 * sc, 15.5 * sc, FontW::Bold, rgba(c, 1.0), label, (bw - 16.0) * sc);
        }
        d.top_alpha = 1.0;
    }
}
