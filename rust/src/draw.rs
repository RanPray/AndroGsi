//! The drawing kit, from the same author's Androi (`ui.rs`): shapes, text and glass in dp, and the springs that move them.
use crate::atlas::{Atlas, FontW};
use crate::gfx::{Frame, Glass, Quad};

pub const BG: u32 = 0x000000;
pub const INK: u32 = 0xFFFFFF;
pub const MUTED: u32 = 0x8E8E93;
pub const GREEN: u32 = 0x3DDC84;
pub const AMBER: u32 = 0xFFB340;
pub const RED: u32 = 0xFF5A5F;

pub fn rgba(hex: u32, a: f32) -> [f32; 4] {
    [((hex >> 16) & 255) as f32 / 255.0, ((hex >> 8) & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0, a]
}

#[derive(Clone, Copy)]
pub enum Layer { Scene, Under, Over, TopUnder, Top }

/// Frame builder in dp.
pub struct Draw<'a> {
    pub f: Frame,
    pub atlas: &'a mut Atlas,
    pub s: f32,
    glyphs: Vec<(f32, f32, crate::atlas::Glyph)>,
    /// Page transition: horizontal offset (dp) and opacity of everything below the top layer.
    pub ox: f32,
    pub alpha: f32,
    /// Opacity of the top layer (the tab bar fades behind a dialog).
    pub top_alpha: f32,
}

impl<'a> Draw<'a> {
    pub fn new(atlas: &'a mut Atlas, s: f32) -> Self {
        Draw { f: Frame { clear: rgba(BG, 1.0), ..Default::default() }, atlas, s, glyphs: Vec::new(), ox: 0.0, alpha: 1.0, top_alpha: 1.0 }
    }
    fn push(&mut self, l: Layer, mut q: Quad) {
        let a = if matches!(l, Layer::Top | Layer::TopUnder) { self.top_alpha } else { self.alpha };
        q.color[3] *= a;
        q.color2[3] *= a;
        self.list(l).push(q);
    }
    fn list(&mut self, l: Layer) -> &mut Vec<Quad> {
        match l { Layer::Scene => &mut self.f.scene, Layer::Under => &mut self.f.under, Layer::Over => &mut self.f.over, Layer::TopUnder => &mut self.f.under2, Layer::Top => &mut self.f.top }
    }
    fn px(&self, x: f32, y: f32, w: f32, h: f32) -> [f32; 4] { [(x + self.ox) * self.s, y * self.s, w * self.s, h * self.s] }

    pub fn rect(&mut self, l: Layer, x: f32, y: f32, w: f32, h: f32, r: f32, c: [f32; 4]) {
        let q = Quad { rect: self.px(x, y, w, h), color: c, params: [r * self.s, 0.0, 0.0, 0.0], ..Default::default() };
        self.push(l, q);
    }
    pub fn ring(&mut self, l: Layer, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: [f32; 4]) {
        let q = Quad { rect: self.px(x, y, w, h), color: c, params: [r * self.s, 0.0, 0.0, width * self.s], ..Default::default() };
        self.push(l, q);
    }
    pub fn grad(&mut self, l: Layer, x: f32, y: f32, w: f32, h: f32, r: f32, top: [f32; 4], bottom: [f32; 4]) {
        let q = Quad { rect: self.px(x, y, w, h), color: top, color2: bottom, params: [r * self.s, 2.0, 0.0, 0.0], ..Default::default() };
        self.push(l, q);
    }
    pub fn shadow(&mut self, l: Layer, x: f32, y: f32, w: f32, h: f32, r: f32, soft: f32, c: [f32; 4]) {
        let q = Quad { rect: self.px(x, y, w, h), color: c, params: [r * self.s, 3.0, soft * self.s, 0.0], ..Default::default() };
        self.push(l, q);
    }
    /// Where the system's own screen goes.
    pub fn screen(&mut self, [x, y, w, h]: [f32; 4]) { self.f.screen = Some(self.px(x, y, w, h)); }
    pub fn glass(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, g: GlassStyle) { self.glass_in(false, x, y, w, h, r, g) }
    /// Glass above everything else (tab bar, toast).
    pub fn glass_top(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, g: GlassStyle) { self.glass_in(true, x, y, w, h, r, g) }
    fn glass_in(&mut self, top: bool, x: f32, y: f32, w: f32, h: f32, r: f32, g: GlassStyle) {
        let s = self.s;
        let rect = self.px(x, y, w, h);
        let list = if top { &mut self.f.glass2 } else { &mut self.f.glass };
        list.push(Glass {
            rect,
            tint: g.tint,
            params: [r * s, g.refract * s, g.frost, if top { self.top_alpha } else { self.alpha }],
            extra: [g.bevel * s, g.dispersion, g.spec, g.press],
        });
    }
    /// Text with its top-left at (x, y); returns the width in dp.
    pub fn text(&mut self, l: Layer, x: f32, y: f32, px: f32, f: FontW, c: [f32; 4], t: &str) -> f32 {
        let s = self.s;
        let mut g = std::mem::take(&mut self.glyphs);
        g.clear();
        let w = self.atlas.layout(f, px * s, t, (x + self.ox) * s, y * s + self.atlas.ascent(f, px * s), &mut g);
        for (gx, gy, gl) in &g {
            let q = Quad { rect: [gx + gl.ox, gy + gl.oy, gl.w, gl.h], uv: gl.uv, color: c, params: [0.0, 1.0, 0.0, 0.0], ..Default::default() };
            self.push(l, q);
        }
        self.glyphs = g;
        w / s
    }
    pub fn measure(&mut self, px: f32, f: FontW, t: &str) -> f32 { let s = self.s; self.atlas.measure(f, px * s, t) / s }
    /// Text that gets smaller where it has less room than it needs, to 3/4; then it is cut.
    pub fn fit(&mut self, l: Layer, x: f32, y: f32, px: f32, f: FontW, c: [f32; 4], t: &str, max: f32) -> f32 {
        let k = (max / self.measure(px, f, t).max(1.0)).min(1.0);
        if k == 1.0 { return self.text(l, x, y, px, f, c, t); }
        let small = px * k.max(0.75);
        let y = y + (px - small) * 0.6;
        if k >= 0.75 { return self.text(l, x, y, small, f, c, t); }
        let line = self.wrap(small, f, t, max).swap_remove(0);
        self.text(l, x, y, small, f, c, &line)
    }
    pub fn fit_center(&mut self, l: Layer, cx: f32, y: f32, px: f32, f: FontW, c: [f32; 4], t: &str, max: f32) {
        let w = self.measure(px, f, t);
        let w = w.min(max);
        self.fit(l, cx - w / 2.0, y, px, f, c, t, max);
    }
    /// An icon and a label in the middle of a button that is `w` wide.
    pub fn labelled(&mut self, cx: f32, y: f32, w: f32, px: f32, icon: &'static str, size: f32, c: [f32; 4], t: &str) {
        let gap = size + 8.0;
        let tw = self.measure(px, FontW::Bold, t).min(w - 24.0 - gap);
        self.icon(Layer::Over, icon, cx - (tw + gap) / 2.0, y, size, c);
        self.fit(Layer::Over, cx - (tw + gap) / 2.0 + gap, y - 0.5, px, FontW::Bold, c, t, tw + 0.5);
    }
    /// Breaks `t` into lines no wider than `max`, at spaces, and between Chinese and Japanese characters.
    pub fn wrap(&mut self, px: f32, f: FontW, t: &str, max: f32) -> Vec<String> {
        let (s, mut out) = (self.s, Vec::new());
        for para in t.split('\n') {
            let mut line = String::new();
            for piece in pieces(para) {
                let try_ = format!("{line}{piece}");
                if !line.is_empty() && self.atlas.measure(f, px * s, try_.trim_end()) / s > max {
                    out.push(std::mem::take(&mut line).trim_end().to_string());
                    line = piece.to_string();
                } else { line = try_; }
            }
            out.push(line.trim_end().to_string());
        }
        out
    }
    /// Wrapped paragraph; returns its height.
    pub fn para(&mut self, l: Layer, x: f32, y: f32, px: f32, f: FontW, c: [f32; 4], t: &str, max: f32) -> f32 {
        let lh = px * 1.38;
        let lines = self.wrap(px, f, t, max);
        for (i, ln) in lines.iter().enumerate() { self.text(l, x, y + i as f32 * lh, px, f, c, ln); }
        lines.len() as f32 * lh
    }
    pub fn text_center(&mut self, l: Layer, cx: f32, y: f32, px: f32, f: FontW, c: [f32; 4], t: &str) {
        let w = self.measure(px, f, t);
        self.text(l, cx - w / 2.0, y, px, f, c, t);
    }
    pub fn icon(&mut self, l: Layer, name: &'static str, x: f32, y: f32, size: f32, c: [f32; 4]) {
        let g = self.atlas.icon(name, size * self.s);
        let q = Quad { rect: [((x + self.ox) * self.s).round(), (y * self.s).round(), g.w, g.h], uv: g.uv, color: c, params: [0.0, 1.0, 0.0, 0.0], ..Default::default() };
        self.push(l, q);
    }
    /// The AndroGsi logo (a phone in a phone), `size` dp square.
    pub fn logo(&mut self, l: Layer, x: f32, y: f32, size: f32) {
        self.rect(l, x, y, size, size, size * 0.223, rgba(0x1C1C1E, 1.0));
        self.icon(l, "logo-body", x, y, size, rgba(GREEN, 1.0));
        self.icon(l, "logo-screen", x, y, size, rgba(INK, 1.0));
    }
}

/// Where a line may break: after spaces, and after a CJK character unless closing punctuation follows. Korean has spaces.
fn pieces(t: &str) -> Vec<&str> {
    let cjk = |c: char| matches!(c, '\u{3000}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{FF00}'..='\u{FFEF}');
    let (mut out, mut from) = (vec![], 0);
    let mut it = t.char_indices().peekable();
    while let Some((_, c)) = it.next() {
        let Some(&(at, next)) = it.peek() else { break };
        let after = c == ' ' && next != ' ' || (cjk(c) || cjk(next)) && !"、。，．！？：；）」』”％ーっゃゅょッャュョ".contains(next) && !"（「『“".contains(c) && next != ' ';
        if after { out.push(&t[from..at]); from = at; }
    }
    out.push(&t[from..]);
    out
}

#[derive(Clone, Copy)]
pub struct GlassStyle { pub tint: [f32; 4], pub refract: f32, pub frost: f32, pub bevel: f32, pub dispersion: f32, pub spec: f32, pub press: f32 }

impl GlassStyle {
    /// Cards and bars: the regular material, frosted with a lens rim.
    pub fn card() -> Self { GlassStyle { tint: rgba(0x1C1C1E, 0.55), refract: 14.0, frost: 0.92, bevel: 20.0, dispersion: 0.35, spec: 1.0, press: 0.0 } }
    /// Tab bar: darker, so the content scrolling under it stays quiet.
    pub fn bar() -> Self { GlassStyle { tint: rgba(0x1C1C1E, 0.6), ..Self::card() } }
    /// Buttons tinted with a colour.
    pub fn tinted(c: u32, a: f32) -> Self { GlassStyle { tint: rgba(c, a), refract: 10.0, frost: 0.85, bevel: 14.0, dispersion: 0.3, spec: 1.1, press: 0.0 } }
    /// The moving selection lens in the tab bar: clearer, stronger bend.
    pub fn lens(press: f32) -> Self { GlassStyle { tint: rgba(0x3A3A3C, 0.72 - 0.2 * press), refract: 16.0, frost: 0.85 - 0.4 * press, bevel: 16.0, dispersion: 0.6, spec: 1.3, press } }
}

// ---------- Animation ----------

#[derive(Clone, Copy)]
pub struct Spring { pub x: f32, pub v: f32, pub target: f32, pub k: f32, pub c: f32 }

impl Spring {
    pub fn new(x: f32, k: f32, c: f32) -> Self { Spring { x, v: 0.0, target: x, k, c } }
    /// UIKit spring from damping ratio and response (s): omega = 2*pi/response, unit mass.
    pub fn ios(x: f32, ratio: f32, response: f32) -> Self { let mut s = Self::new(x, 0.0, 0.0); s.spec(ratio, response); s }
    /// Compose-style spring from damping ratio and stiffness.
    pub fn stiff(x: f32, ratio: f32, k: f32) -> Self { let mut s = Self::new(x, 0.0, 0.0); s.spec_k(ratio, k); s }
    pub fn spec(&mut self, ratio: f32, response: f32) { let w = std::f32::consts::TAU / response; self.spec_k(ratio, w * w); }
    pub fn spec_k(&mut self, ratio: f32, k: f32) { self.k = k; self.c = 2.0 * ratio * k.sqrt(); }
    pub fn step(&mut self, dt: f32) -> bool {
        // Semi-implicit Euler in small steps keeps stiff springs stable at any frame rate.
        let n = (dt / 0.004).ceil().max(1.0) as usize;
        let h = dt / n as f32;
        for _ in 0..n {
            let a = -self.k * (self.x - self.target) - self.c * self.v;
            self.v += a * h;
            self.x += self.v * h;
        }
        let moving = (self.x - self.target).abs() > 0.0005 || self.v.abs() > 0.002;
        if !moving { self.x = self.target; self.v = 0.0; }
        moving
    }
}

/// iOS 27 alert timeline (UIAlertControllerVisualStyleAlert, from Glasmio's IosAlertMotion):
/// a 0.404 s critically damped curve, (1 + w t) e^(-w t) settles to 0.001 at the end.
#[derive(Clone, Copy)]
pub struct Fade { from: f32, to: f32, t: f32 }

impl Fade {
    const DUR: f32 = 0.404;
    const OMEGA: f32 = 22.854_984;
    pub fn new(x: f32) -> Self { Fade { from: x, to: x, t: Self::DUR } }
    pub fn value(&self) -> f32 {
        let p = if self.t >= Self::DUR { 1.0 } else { let q = Self::OMEGA * self.t; 1.0 - (1.0 + q) * (-q).exp() };
        self.from + (self.to - self.from) * p
    }
    /// Begins from the current value, like UIKit's "begin from current state".
    pub fn set(&mut self, to: f32) { if to != self.to { self.from = self.value(); self.to = to; self.t = 0.0; } }
    pub fn snap(&mut self, x: f32) { *self = Fade::new(x); }
    pub fn step(&mut self, dt: f32) -> bool { let was = self.t < Self::DUR; self.t += dt; was }
}

/// Press growth of glass (Glasmio `navigationPressScale` with UIKit's lift points).
pub fn press_scale(w: f32, h: f32, press: f32) -> f32 {
    let (short, long) = (w.min(h), w.max(h));
    let lift = if long < 120.0 { 16.0 } else { 16.0 - 12.0 * ((short - 44.0) / 116.0).clamp(0.0, 1.0) };
    1.0 + lift * press / long.max(1.0)
}

#[derive(Default, Clone, Copy)]
pub struct Scroll { pub y: f32, pub vel: f32, pub max: f32, pub dragging: bool }

impl Scroll {
    pub fn step(&mut self, dt: f32) -> bool {
        if self.dragging { return false; }
        let mut moving = false;
        if self.vel.abs() > 1.0 {
            self.y += self.vel * dt;
            self.vel *= (-dt * 2.2).exp(); // iOS-like deceleration
            moving = true;
        } else { self.vel = 0.0; }
        // Rubber band back inside the bounds.
        let hi = self.max.max(0.0);
        if self.y < 0.0 || self.y > hi {
            let t = self.y.clamp(0.0, hi);
            self.y += (t - self.y) * (1.0 - (-dt * 14.0).exp());
            self.vel *= 0.6;
            if (self.y - t).abs() < 0.3 { self.y = t; } else { moving = true; }
        }
        moving
    }
}

/// A solid control (buttons inside cards): darker while pressed.
pub fn pill(d: &mut Draw, x: f32, y: f32, w: f32, h: f32, r: f32, c: u32, p: f32) {
    d.rect(Layer::Under, x, y, w, h, r, mix(rgba(c, 1.0), rgba(0x000000, 1.0), 0.18 * p.clamp(0.0, 1.0)));
}

pub fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) }

/// Plain black, as iOS's dark system background.
pub fn wallpaper(d: &mut Draw, w: f32, h: f32) {
    d.rect(Layer::Scene, 0.0, 0.0, w, h, 0.0, rgba(BG, 1.0));
}
