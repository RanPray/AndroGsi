//! Linux key codes: for the app's own key row, and for Android's soft keyboard, whose events carry only Android's codes.
pub const ESC: u16 = 1;
pub const TAB: u16 = 15;
pub const CTRL: u16 = 29;
pub const ALT: u16 = 56;
pub const SUPER: u16 = 125;
pub const LEFT: u16 = 105;
pub const RIGHT: u16 = 106;
pub const UP: u16 = 103;
pub const DOWN: u16 = 108;

/// Android's KEYCODE_* to Linux's KEY_*; 0 for keys a PC does not have.
pub fn from_android(k: i32) -> u16 {
    const LETTERS: [u16; 26] = [30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45, 21, 44];
    match k {
        7 => 11, 8..=16 => k as u16 - 6, // 0 to 9
        29..=54 => LETTERS[k as usize - 29],
        131..=140 => k as u16 - 131 + 59, 141 => 87, 142 => 88, // F1 to F12
        19 => UP, 20 => DOWN, 21 => LEFT, 22 => RIGHT,
        55 => 51, 56 => 52, 57 => ALT, 58 => 100, 59 => 42, 60 => 54, 61 => TAB, 62 => 57, 66 => 28, 67 => 14, 68 => 41, 69 => 12, 70 => 13,
        71 => 26, 72 => 27, 73 => 43, 74 => 39, 75 => 40, 76 => 53, 92 => 104, 93 => 109, 111 => ESC, 112 => 111, 113 => CTRL, 114 => 97, 115 => 58,
        117 => SUPER, 118 => 126, 122 => 102, 123 => 107, 124 => 110, 160 => 96,
        _ => 0,
    }
}

/// The key, and whether Shift goes with it, for signs that Android sends as one key and a PC keyboard has on another.
pub fn sign(k: i32) -> Option<u16> { match k { 77 => Some(3), 17 => Some(9), 18 => Some(4), 81 => Some(13), _ => None } } // @ * # +

#[cfg(test)]
mod tests {
    #[test]
    fn android() {
        assert_eq!("QAZM09".bytes().map(|c| super::from_android(if c.is_ascii_digit() { c as i32 - 48 + 7 } else { c as i32 - 65 + 29 })).collect::<Vec<_>>(), [16, 30, 44, 50, 11, 10]);
        assert_eq!([super::from_android(131), super::from_android(142), super::from_android(4)], [59, 88, 0]);
    }
}
