//! Personal look: accent, base tone, reading size and width. Every colour of the
//! interface goes through `tone`, so a theme never needs a second palette.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{
        LazyLock, RwLock,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Interface {
    pub accent: String,
    pub base: String,
    pub text: String,
    pub width: String,
    /// Only shortcuts that differ from the defaults, by action.
    pub keys: BTreeMap<String, String>,
}
impl Default for Interface {
    fn default() -> Self {
        Self {
            accent: "glacier".into(),
            base: "graphite".into(),
            text: "normal".into(),
            width: "normal".into(),
            keys: Default::default(),
        }
    }
}
/// id, name, hue, saturation factor in percent. Glacier keeps the original palette.
pub const ACCENTS: [(&str, &str, u32, u32); 7] = [
    ("glacier", "Glacier", 195, 100),
    ("lavande", "Lavande", 258, 92),
    ("menthe", "Menthe", 156, 62),
    ("ambre", "Ambre", 40, 92),
    ("corail", "Corail", 14, 88),
    ("rose", "Rose", 330, 78),
    ("argent", "Argent", 0, 0),
];
/// id, name, hue, saturation in percent, lightness offset in thousandths.
pub const BASES: [(&str, &str, u32, u32, i32); 4] = [
    ("graphite", "Graphite", 0, 0, 0),
    ("noir", "Noir", 0, 0, -58),
    ("nuit", "Nuit", 226, 19, -6),
    ("terre", "Terre", 28, 9, -4),
];
pub const SIZES: [(&str, &str, u32); 3] = [
    ("compact", "Compact", 93),
    ("normal", "Normal", 100),
    ("grand", "Grand", 113),
];
pub const WIDTHS: [(&str, &str, u32); 3] = [
    ("normal", "Lecture", 686),
    ("large", "Large", 860),
    ("maximum", "Très large", 1080),
];
static PICK: [AtomicU32; 4] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(1),
    AtomicU32::new(0),
];
static STATE: LazyLock<RwLock<Interface>> = LazyLock::new(Default::default);
fn file() -> Option<PathBuf> {
    workspace::directory().map(|d| d.join("interface.json"))
}
fn publish(v: Interface) {
    fn at(id: &str, mut ids: impl Iterator<Item = &'static str>, other: u32) -> u32 {
        ids.position(|x| x == id).map_or(other, |i| i as u32)
    }
    PICK[0].store(at(&v.accent, ACCENTS.iter().map(|a| a.0), 0), Relaxed);
    PICK[1].store(at(&v.base, BASES.iter().map(|a| a.0), 0), Relaxed);
    PICK[2].store(at(&v.text, SIZES.iter().map(|a| a.0), 1), Relaxed);
    PICK[3].store(at(&v.width, WIDTHS.iter().map(|a| a.0), 0), Relaxed);
    if let Ok(mut s) = STATE.write() {
        *s = v
    }
}
pub fn load() {
    if let Some(raw) = file().and_then(|p| std::fs::read(p).ok()) {
        match serde_json::from_slice(&raw) {
            Ok(v) => publish(v),
            Err(e) => eprintln!("Apparence illisible, fichier conservé : {e}"),
        }
    }
}
pub fn current() -> Interface {
    STATE.read().map(|s| s.clone()).unwrap_or_default()
}
pub fn change(edit: impl FnOnce(&mut Interface)) -> Result<(), String> {
    let mut v = current();
    edit(&mut v);
    let raw = serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?;
    publish(v);
    let path = file().ok_or("Aucun dossier de préférences")?;
    workspace::atomic(&path, &raw).map_err(|e| e.to_string())
}
/// Factor applied to the text of answers, not to the interface around them.
pub fn scale() -> f32 {
    SIZES[PICK[2].load(Relaxed) as usize].2 as f32 / 100.
}
pub fn tinted() -> bool {
    PICK[1].load(Relaxed) != 0
}
pub fn column() -> f32 {
    WIDTHS[PICK[3].load(Relaxed) as usize].2 as f32
}
fn hsl(hex: u32) -> (f32, f32, f32) {
    let c = |shift: u32| (hex >> shift & 255) as f32 / 255.;
    let (r, g, b) = (c(16), c(8), c(0));
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2., max - min);
    if d == 0. {
        return (0., 0., l);
    }
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.)
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    (h * 60., d / (1. - (2. * l - 1.).abs()), l)
}
fn hex(h: f32, s: f32, l: f32) -> u32 {
    let c = (1. - (2. * l - 1.).abs()) * s;
    let x = c * (1. - ((h / 60.).rem_euclid(2.) - 1.).abs());
    let (r, g, b) = match (h / 60.) as u32 % 6 {
        0 => (c, x, 0.),
        1 => (x, c, 0.),
        2 => (0., c, x),
        3 => (0., x, c),
        4 => (x, 0., c),
        _ => (c, 0., x),
    };
    let m = l - c / 2.;
    let byte = |v: f32| ((v + m).clamp(0., 1.) * 255.).round() as u32;
    byte(r) << 16 | byte(g) << 8 | byte(b)
}
fn mapped(color: u32, accent: usize, base: usize) -> u32 {
    if accent == 0 && base == 0 {
        return color;
    }
    let (h, s, l) = hsl(color);
    // Ice highlights and their dark surfaces. Mid tones of the same hue belong
    // to brand and file icons, which keep their own colour.
    if s > 0.1 && (184. ..=214.).contains(&h) && !(0.3..=0.7).contains(&l) {
        let (_, _, hue, amount) = ACCENTS[accent];
        if accent == 0 {
            return color;
        }
        return hex(hue as f32, s * amount as f32 / 100., l);
    }
    if s < 0.1 && l < 0.26 && base != 0 {
        let (_, _, hue, tint, shift) = BASES[base];
        // Raised surfaces keep their distance from the background.
        let l = (l + shift as f32 / 1000.).max(0.012);
        return hex(hue as f32, tint as f32 / 100., l);
    }
    color
}
pub fn tone(color: u32) -> u32 {
    mapped(
        color,
        PICK[0].load(Relaxed) as usize,
        PICK[1].load(Relaxed) as usize,
    )
}
/// Colours of a choice that is not active yet, for its preview.
pub fn preview_accent(i: usize) -> u32 {
    mapped(look::ACCENT, i, 0)
}
pub fn preview_base(i: usize) -> [u32; 2] {
    [mapped(look::BG, 0, i), mapped(look::RAISED_2, 0, i)]
}
#[cfg(test)]
mod tests {
    use super::{ACCENTS, BASES, hex, hsl, look, mapped};
    #[test]
    fn original_palette_is_untouched() {
        for c in [look::BG, look::ACCENT, look::CLAUDE, 0x212932] {
            assert_eq!(mapped(c, 0, 0), c);
        }
    }
    #[test]
    fn conversion_is_stable() {
        for c in [0x86defc, 0x1a1a1b, 0xd97757, 0xffffff, 0x000000, 0x3f9fec] {
            let (h, s, l) = hsl(c);
            let back = hex(h, s, l);
            for shift in [0, 8, 16] {
                assert!(
                    (c >> shift & 255).abs_diff(back >> shift & 255) <= 1,
                    "{c:x} {back:x}"
                );
            }
        }
    }
    #[test]
    fn themes_keep_contrast_and_leave_brands_alone() {
        for a in 0..ACCENTS.len() {
            for b in 0..BASES.len() {
                let light = |c: u32| hsl(mapped(c, a, b)).2;
                assert!(light(look::ACCENT) - light(look::BG) > 0.55);
                assert!(light(look::RAISED_2) > light(look::BG));
                assert_eq!(mapped(look::CLAUDE, a, b), look::CLAUDE);
                assert_eq!(mapped(look::AZURE, a, b), look::AZURE);
            }
        }
    }
}
