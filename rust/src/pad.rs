//! The phone's screen as the touchpad of a laptop: drag to move, tap to click, two fingers to right-click and to scroll, and a tap
//! followed at once by a drag to hold the button.
use crate::input::{self, LEFT, RIGHT};
use std::time::{Duration, Instant};

const TAP: Duration = Duration::from_millis(220);

#[derive(Default)]
pub struct Pad {
    fingers: Vec<(u64, f32, f32)>,
    /// When the first finger came down, how far the fingers went since, and how many there were at most.
    began: Option<Instant>,
    moved: f32,
    most: usize,
    tapped: Option<Instant>,
    held: bool,
    /// What is left of a motion after whole steps were sent.
    rest: (f32, f32, f32),
}

impl Pad {
    /// `phase`: 0 down, 1 move, 2 up. In dp.
    pub fn touch(&mut self, id: u64, phase: u8, x: f32, y: f32) {
        let now = Instant::now();
        match phase {
            0 => {
                if self.fingers.is_empty() {
                    (self.began, self.moved, self.most) = (Some(now), 0.0, 0);
                    if self.tapped.take().is_some_and(|t| now - t < TAP) { self.held = true; input::button(LEFT, true); }
                }
                self.fingers.push((id, x, y));
                self.most = self.most.max(self.fingers.len());
            }
            1 => {
                let n = self.fingers.len() as f32;
                let Some(f) = self.fingers.iter_mut().find(|f| f.0 == id) else { return };
                let (dx, dy) = (x - f.1, y - f.2);
                (f.1, f.2) = (x, y);
                self.moved += dx.abs() + dy.abs();
                if self.moved < 6.0 { return; }
                if self.most >= 2 {
                    self.rest.2 += dy / n / 14.0;
                    let k = self.rest.2.trunc();
                    if k != 0.0 { input::wheel(k as i32); self.rest.2 -= k; }
                    return;
                }
                // Slow is exact, fast goes far.
                let k = (1.2 + (dx.hypot(dy) / 6.0).min(2.0)) * crate::settings::speed();
                self.rest = (self.rest.0 + dx * k, self.rest.1 + dy * k, self.rest.2);
                let (ix, iy) = (self.rest.0.trunc(), self.rest.1.trunc());
                input::motion(ix as i32, iy as i32);
                (self.rest.0, self.rest.1) = (self.rest.0 - ix, self.rest.1 - iy);
            }
            _ => {
                self.fingers.retain(|f| f.0 != id);
                if !self.fingers.is_empty() { return; }
                let tap = self.moved < 6.0 && self.began.is_some_and(|b| now - b < TAP);
                if std::mem::take(&mut self.held) { input::button(LEFT, false); }
                else if tap && self.most == 1 { input::button(LEFT, true); input::button(LEFT, false); self.tapped = Some(now); }
                else if tap && self.most == 2 { input::button(RIGHT, true); input::button(RIGHT, false); }
            }
        }
    }
}
