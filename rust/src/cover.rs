//! A ROM's picture: its owner's own (`cover.png` in its folder), or one drawn here from its name and its Android's number.
use crate::gfx::{COVER, COVERS, NEW_COVERS};
use crate::system::Os;
use ab_glyph::{Font, FontRef, ScaleFont};

/// The picture that a ROM's owner gave it.
fn own(p: &std::path::Path) -> Option<Vec<u8>> {
    let mut r = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(p).ok()?)).read_info().ok()?;
    if (r.info().width, r.info().height) != COVER || r.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight) { return None; }
    let mut px = vec![0; r.output_buffer_size()];
    r.next_frame(&mut px).ok()?;
    Some(px)
}

/// Hands the pictures of all ROMs to the graphics card, each at the place of its ROM's number.
// shortcut: the ninth ROM shows the first one's place, until someone has nine of them.
pub fn load(oses: &[Os]) {
    let new: Vec<_> = oses.iter().enumerate().map(|(i, o)| (i % COVERS, own(&o.path().join("cover.png")).unwrap_or_else(|| draw(&o.name, o.version())))).collect();
    NEW_COVERS.lock().unwrap().extend(new);
}

fn hsl(h: f32, s: f32, l: f32) -> [f32; 3] {
    let f = |n: f32| { let k = (n + h / 30.0) % 12.0; l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0) };
    [f(0.0), f(8.0), f(4.0)]
}

/// Layers of waves in greens that the name picks, and the number of the Android in front.
pub fn draw(name: &str, version: &str) -> Vec<u8> {
    let seed = name.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    let r = |i: u32| (seed.wrapping_mul(2 * i + 1).rotate_left(i * 7 + 3) & 0xFFFF) as f32 / 65535.0;
    let hue = 128.0 + 52.0 * r(1);
    let (w, h) = COVER;
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) };
    let (top, low) = (hsl(hue + 18.0, 0.62, 0.13), hsl(hue, 0.55, 0.36));
    // Each wave: how high it stands, how it moves, its colour at the crest and below.
    let waves: [_; 4] = std::array::from_fn(|k| {
        let n = k as f32;
        (0.40 + 0.15 * n + 0.06 * r(10 + k as u32), 0.07 + 0.06 * r(20 + k as u32), 2.2 + 2.4 * r(30 + k as u32), 6.28 * r(40 + k as u32), hsl(hue - 14.0 * n, 0.70, 0.62 - 0.09 * n), hsl(hue + 22.0 - 12.0 * n, 0.72, 0.27 - 0.04 * n))
    });
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let v = y as f32 / h as f32;
        for x in 0..w {
            let u = x as f32 / w as f32;
            let mut c = mix(top, low, v);
            for (at, high, freq, phase, crest, deep) in waves {
                let d = v - (at + high * (u * freq + phase).sin() - 0.10 * u);
                let edge = (d * h as f32).clamp(0.0, 1.0);
                if edge > 0.0 { c = mix(c, mix(crest, deep, 1.0 - (-d * 7.0).exp()), edge * 0.92); }
            }
            px.extend(c.map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
            px.push(255);
        }
    }
    number(&mut px, version);
    px
}

/// `t` in white, fading downwards, in the upper middle.
fn number(px: &mut [u8], t: &str) {
    let font = FontRef::try_from_slice(crate::atlas::INTER_BOLD).unwrap();
    let wide = |s: f32| { let f = font.as_scaled(s); t.chars().map(|c| f.h_advance(f.glyph_id(c)) - s * 0.03).sum::<f32>() };
    let size = (430.0f32).min(430.0 * COVER.0 as f32 * 0.8 / wide(430.0).max(1.0));
    let f = font.as_scaled(size);
    let (mut x, base) = ((COVER.0 as f32 - wide(size)) / 2.0, COVER.1 as f32 * 0.29 + f.ascent() * 0.36);
    for c in t.chars() {
        let g = f.glyph_id(c);
        if let Some(o) = font.outline_glyph(g.with_scale_and_position(size, ab_glyph::point(x, base))) {
            let b = o.px_bounds();
            o.draw(|gx, gy, a| {
                let (ix, iy) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if ix < 0 || iy < 0 || ix >= COVER.0 as i32 || iy >= COVER.1 as i32 { return; }
                let a = a.min(1.0) * (0.98 - 0.5 * gy as f32 / b.height());
                let i = (iy as usize * COVER.0 as usize + ix as usize) * 4;
                for p in &mut px[i..i + 3] { *p = (*p as f32 + (255.0 - *p as f32) * a) as u8; }
            });
        }
        x += f.h_advance(g) - size * 0.03;
    }
}
