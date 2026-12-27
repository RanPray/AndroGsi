//! The drawing kit: shapes, text and pictures in dp, and the springs that move them. The look is One UI's, after the app OneOS
//! (docs/app/redesign-2.md there), in green.
use crate::atlas::{Atlas, FontW};
use crate::gfx::{Frame, Quad, COVER};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The colours of a mode. Text on every surface has a contrast of 4.5 or more.
pub struct Theme {
    pub bg: u32, pub card: u32, pub ink: u32, pub muted: u32, pub line: u32, pub icon: u32,
    /// Text, icons and switches in AndroGsi's green, and the filled button under white text.
    pub green: u32, pub button: u32,
    pub amber: u32, pub red: u32,
    pub tile_ok: u32, pub tile_warn: u32, pub track: u32,
}
static DARK: Theme = Theme { bg: 0x000000, card: 0x171719, ink: 0xFAFAFA, muted: 0xA6A6A6, line: 0x2F2F32, icon: 0xD0D0D0, green: 0x3DDC84, button: 0x17804B, amber: 0xFFB74D, red: 0xFF7A75, tile_ok: 0x203A2C, tile_warn: 0x47352A, track: 0x4A4A4E };
static LIGHT: Theme = Theme { bg: 0xF1F2F4, card: 0xFFFFFF, ink: 0x101012, muted: 0x5E5E5E, line: 0xE3E3E6, icon: 0x3D3D3D, green: 0x0F7440, button: 0x17804B, amber: 0x8F5200, red: 0xC4261D, tile_ok: 0xE4F4EA, tile_warn: 0xFBEBDD, track: 0xB9B9BE };
/// The phone's mode.
pub static NIGHT: AtomicBool = AtomicBool::new(true);
pub fn theme() -> &'static Theme { if NIGHT.load(Relaxed) { &DARK } else { &LIGHT } }
/// The green of the logo and of what lies on a picture, in both modes.
pub const GREEN: u32 = 0x3DDC84;
pub const WHITE: u32 = 0xFFFFFF;

pub fn rgba(hex: u32, a: f32) -> [f32; 4] {
    [((hex >> 16) & 255) as f32 / 255.0, ((hex >> 8) & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0, a]
}

/// Top: sheets and dialogs, over the page.
#[derive(Clone, Copy)]
pub enum Layer { Scene, Top }

/// Frame builder in dp.
pub struct Draw<'a> {
    pub f: Frame,
    pub atlas: &'a mut Atlas,
    pub s: f32,
    glyphs: Vec<(f32, f32, crate::atlas::Glyph)>,
    /// Page transition: horizontal offset (dp) and opacity of everything below the top layer.
    pub ox: f32,
    pub alpha: f32,
    pub top_alpha: f32,
}

impl<'a> Draw<'a> {
    pub fn new(atlas: &'a mut Atlas, s: f32) -> Self {
        atlas.set_face(crate::i18n::face());
        Draw { f: Frame { clear: rgba(theme().bg, 1.0), ..Default::default() }, atlas, s, glyphs: Vec::new(), ox: 0.0, alpha: 1.0, top_alpha: 1.0 }
    }
    fn push(&mut self, l: Layer, mut q: Quad) {
        let a = if matches!(l, Layer::Top) { self.top_alpha } else { self.alpha };
        q.color[3] *= a;
        q.color2[3] *= a;
        self.list(l).push(q);
    }
    fn list(&mut self, l: Layer) -> &mut Vec<Quad> {
        match l { Layer::Scene => &mut self.f.scene, Layer::Top => &mut self.f.top }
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
    /// Over all of a picture, but only from `from` (0 to 1) downwards does it darken.
    #[allow(clippy::too_many_arguments)]
    pub fn shade(&mut self, l: Layer, x: f32, y: f32, w: f32, h: f32, r: f32, from: f32, a: f32) {
        let q = Quad { rect: self.px(x, y, w, h), color: rgba(0x000000, 0.0), color2: rgba(0x000000, a), params: [r * self.s, 2.0, from, 0.0], ..Default::default() };
        self.push(l, q);
    }
    pub fn shadow(&mut self, l: Layer, x: f32, y: f32, w: f32, h: f32, r: f32, soft: f32, c: [f32; 4]) {
        let q = Quad { rect: self.px(x, y, w, h), color: c, params: [r * self.s, 3.0, soft * self.s, 0.0], ..Default::default() };
        self.push(l, q);
    }
    /// Where the system's own screen goes.
    pub fn screen(&mut self, [x, y, w, h]: [f32; 4]) { self.f.screen = Some(self.px(x, y, w, h)); }
    /// The picture at place `i` of the pictures, cut to fill the box; `light` below 1 darkens it.
    #[allow(clippy::too_many_arguments)]
    pub fn cover(&mut self, l: Layer, i: usize, x: f32, y: f32, w: f32, h: f32, r: f32, light: f32) {
        let (cw, ch) = (COVER.0 as f32, COVER.1 as f32);
        // A flat box shows the upper middle: there the drawn ones have their number, and photos their subject.
        let (kw, kh) = if w / h > cw / ch { (1.0, (h / w) * (cw / ch)) } else { ((w / h) * (ch / cw), 1.0) };
        let (u, v) = ((i % 4) as f32 + (1.0 - kw) / 2.0, (i / 4 % 2) as f32 + (1.0 - kh) * 0.18);
        let q = Quad { rect: self.px(x, y, w, h), uv: [u / 4.0, v / 2.0, (u + kw) / 4.0, (v + kh) / 2.0], color: [light, light, light, 1.0], params: [r * self.s, 4.0, 0.0, 0.0], ..Default::default() };
        self.push(l, q);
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
    #[allow(clippy::too_many_arguments)]
    pub fn labelled(&mut self, l: Layer, cx: f32, y: f32, w: f32, px: f32, icon: &'static str, size: f32, c: [f32; 4], t: &str) {
        let gap = size + 8.0;
        let tw = self.measure(px, FontW::Bold, t).min(w - 24.0 - gap);
        self.icon(l, icon, cx - (tw + gap) / 2.0, y, size, c);
        self.fit(l, cx - (tw + gap) / 2.0 + gap, y - 0.5, px, FontW::Bold, c, t, tw + 0.5);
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
        self.icon(l, "logo-screen", x, y, size, rgba(WHITE, 1.0));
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

pub fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) }
