//! The app's language. The code holds English; assets/i18n/en.txt lists its texts, and the same line of another file is the
//! translation. The app follows the phone unless Settings say otherwise.
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

pub struct Lang { pub tag: &'static str, pub name: &'static str, texts: &'static str }
macro_rules! langs { ($($tag:literal $name:literal),* $(,)?) => { &[$(Lang { tag: $tag, name: $name, texts: include_str!(concat!("../assets/i18n/", $tag, ".txt")) }),*] }; }
pub static LANGS: &[Lang] = langs!("en" "English", "id" "Bahasa Indonesia", "ms" "Bahasa Melayu", "de" "Deutsch", "es" "Español", "fr" "Français", "it" "Italiano",
    "pt" "Português (Brasil)", "ru" "Русский", "tr" "Türkçe", "vi" "Tiếng Việt", "ja" "日本語", "ko" "한국어", "zh-Hans" "简体中文", "zh-Hant" "繁體中文");

/// The phone's language, and the one that is shown.
static PHONE: AtomicUsize = AtomicUsize::new(0);
static NOW: AtomicUsize = AtomicUsize::new(0);
static LINES: OnceLock<Vec<Vec<&'static str>>> = OnceLock::new();

/// Java's tags: "id-ID", "in" in old versions; "zh-Hant-TW", "zh-TW".
fn find(tag: &str) -> usize {
    let all: Vec<&str> = tag.split(['-', '_']).collect();
    let want = match all[0] {
        "in" => "id",
        "zh" if all.iter().any(|p| ["Hant", "TW", "HK", "MO"].contains(p)) => "zh-Hant",
        "zh" => "zh-Hans",
        l => l,
    };
    LANGS.iter().position(|l| l.tag == want).unwrap_or(0)
}

/// The face of a font for Chinese, Japanese and Korean (Noto's collection), which draws the same letter in each one's own way.
pub fn face() -> u32 { match LANGS[NOW.load(Relaxed)].tag { "ko" => 1, "zh-Hans" => 2, "zh-Hant" => 3, _ => 0 } }

/// `phone`: the phone's language.
pub fn set(phone: &str) { PHONE.store(find(phone), Relaxed); NOW.store(chosen().checked_sub(1).unwrap_or(find(phone)), Relaxed); }

/// 0: as the phone, or one more than the place in `LANGS`.
pub fn chosen() -> usize { crate::settings::get("language").and_then(|t| LANGS.iter().position(|l| l.tag == t)).map_or(0, |i| i + 1) }
pub fn choose(i: usize) {
    crate::settings::set("language", if i == 0 { "" } else { LANGS[i - 1].tag });
    NOW.store(i.checked_sub(1).unwrap_or(PHONE.load(Relaxed)), Relaxed);
}
pub fn name() -> &'static str { if chosen() == 0 { text("As the phone") } else { LANGS[NOW.load(Relaxed)].name } }

fn lookup(t: &str) -> Option<&'static str> {
    let l = NOW.load(Relaxed);
    if l == 0 { return None; }
    let all = LINES.get_or_init(|| LANGS.iter().map(|l| l.texts.lines().collect()).collect());
    all[l].get(all[0].iter().position(|e| *e == t)?).copied()
}
pub fn text(t: &'static str) -> &'static str { lookup(t).unwrap_or(t) }
/// A `msg!` that came as an error, or anything else, as it is.
pub fn translated(t: &str) -> &str { lookup(t).unwrap_or(t) }

/// A text in the app's language. Macros, so that the test below finds each one.
#[macro_export]
macro_rules! tr { ($t:literal) => { $crate::i18n::text($t) }; }
/// A text that a log gets in English and the screen translated.
#[macro_export]
macro_rules! msg { ($t:literal) => { $t }; }

#[cfg(test)]
mod tests {
    use super::*;
    /// Every text of the source is in en.txt, none is left over, and every language has them all.
    #[test]
    fn every_text_in_every_language() {
        let mut used = std::collections::BTreeSet::new();
        for src in [include_str!("ui.rs"), include_str!("system.rs"), include_str!("androbios.rs"), include_str!("lib.rs"), include_str!("apk.rs"), include_str!("rom.rs"), include_str!("machine.rs"), include_str!("payload.rs"), include_str!("root.rs"), include_str!("speed.rs")] {
            for m in ["tr!(\"", "msg!(\""] { for part in src.split(m).skip(1) { used.insert(part.split("\")").next().unwrap().replace("\\\"", "\"")); } }
        }
        let en: Vec<&str> = LANGS[0].texts.lines().collect();
        for u in &used { assert!(en.contains(&u.as_str()), "not in en.txt: {u}"); }
        for e in &en { assert!(used.contains(*e), "not in the source: {e}"); }
        for l in LANGS {
            let t: Vec<&str> = l.texts.lines().collect();
            assert_eq!(t.len(), en.len(), "{}", l.tag);
            assert!(t.iter().all(|x| !x.trim().is_empty()), "{}: an empty line", l.tag);
        }
    }
    #[test]
    fn tags() {
assert_eq!(["in-ID", "id_ID", "pt-BR", "zh-TW", "zh-Hans-CN", "nl-NL"].map(|t| LANGS[find(t)].tag), ["id", "id", "pt", "zh-Hant", "zh-Hans", "en"]);
    }
}
