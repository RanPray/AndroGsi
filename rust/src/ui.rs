use crate::draw::*;
pub struct Ui { pub w: f32, pub h: f32, pub top: f32, pub bottom: f32, pub gpu: String, pub refused: Option<String> }
pub fn gb(n: u64) -> String { format!("{:.1} GB", n as f64 / 1e9) }
impl Ui {
    pub fn new() -> Self { Ui { w: 393.0, h: 852.0, top: 0.0, bottom: 0.0, gpu: String::new(), refused: None } }
    pub fn build(&mut self, _d: &mut Draw) {}
    pub fn update(&mut self, _dt: f32) -> bool { false }
    pub fn touch(&mut self, _: u64, _: u8, _: f32, _: f32) {}
    pub fn wheel(&mut self, _: f32) {}
    pub fn back(&mut self) -> bool { false }
    pub fn key(&mut self, _: u16, _: bool) -> bool { false }
    pub fn look_again(&mut self) {}
}
