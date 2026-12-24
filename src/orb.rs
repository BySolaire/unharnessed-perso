//! Working orbs. One set of dots takes a different shape for each kind of step
//! and flows from one to the next. The tint follows the family of the model.
use super::*;
use std::{f32::consts::TAU, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Orb {
    /// Starting or connecting: a slow spiral.
    #[default]
    Wake,
    /// Reasoning: three ribbons around a core.
    Think,
    /// Reading, searching, going through results: a globe swept by a light.
    Search,
    /// Running a command: a fast spinning coil.
    Run,
    /// Writing text or code: a liquid sphere.
    Write,
    /// Condensing the context: a sphere that folds in.
    Fold,
    /// The user's turn: complete and still.
    Hold,
}
const DOTS: usize = 60;
const GOLDEN: f32 = 2.399_963;
const AMBER: u32 = 0xffcc92;
#[derive(Clone, Copy, Debug)]
struct Dot {
    x: f32,
    y: f32,
    /// Distance towards the viewer, from -1 to 1.
    z: f32,
    glow: f32,
}
/// Evenly spread points of a sphere, turned around a leaning axis.
fn globe(i: usize, turn: f32) -> Dot {
    let y = 1. - 2. * (i as f32 + 0.5) / DOTS as f32;
    let ring = (1. - y * y).sqrt();
    let (sn, cs) = (i as f32 * GOLDEN + turn).sin_cos();
    lean(ring * cs, y, ring * sn)
}
fn lean(x: f32, y: f32, z: f32) -> Dot {
    const LEAN: (f32, f32) = (0.389_4, 0.921_1);
    Dot {
        x: x * LEAN.1 - y * LEAN.0,
        y: x * LEAN.0 + y * LEAN.1,
        z,
        glow: 0.,
    }
}
impl Orb {
    /// A tool call only has a title.
    pub fn tool(title: &str) -> Self {
        let title = search::fold(title.trim_start_matches(['↳', ' ']));
        let starts = |list: &[&str]| list.iter().any(|w| title.starts_with(w));
        if starts(&[
            "lire", "chercher", "voir", "web", "read", "grep", "glob", "search", "list",
        ]) {
            Self::Search
        } else if starts(&["ecrire", "modifier", "write", "edit", "file ", "create"]) {
            Self::Write
        } else {
            Self::Run
        }
    }
    /// Position of a dot in a unit sphere at a given time.
    fn dot(self, i: usize, t: f32) -> Dot {
        let share = i as f32 / DOTS as f32;
        match self {
            Self::Wake => {
                let r = ((i as f32 + 0.5) / DOTS as f32).sqrt();
                let breath = 0.86 + 0.12 * (t * 1.9 - r * 2.2).sin();
                let (sn, cs) = (i as f32 * GOLDEN + t * (1.5 - r)).sin_cos();
                Dot {
                    x: r * breath * cs,
                    y: r * breath * sn,
                    z: 0.9 - 1.3 * r,
                    glow: 0.3 * (t * 1.9 - r * 5.).sin().max(0.),
                }
            }
            Self::Think => {
                let band = (i % 3) as f32;
                let tilt = (t * 1.35 + band * TAU / 3.).sin();
                let (sn, cs) = ((i / 3) as f32 * TAU / 20. + t * 0.6).sin_cos();
                let r = 0.9 + 0.07 * (t * 2.6).sin();
                Dot {
                    x: r * (cs * 0.94 - sn * tilt * 0.34),
                    y: r * (cs * 0.34 + sn * tilt * 0.94),
                    z: sn * (1. - tilt * tilt).max(0.).sqrt(),
                    glow: 0.,
                }
            }
            Self::Search => {
                let mut d = globe(i, t * 0.55);
                // A light goes around the globe faster than the globe turns.
                let gap = (d.z.atan2(d.x) - t * 2.7).rem_euclid(TAU) / TAU;
                d.glow = (1. - gap * 2.6).max(0.);
                d
            }
            Self::Run => {
                // Two strands wound around the axis, and a pulse running along.
                let side = (i % 2) as f32;
                let y = 0.94 - 1.88 * (i / 2) as f32 / (DOTS / 2 - 1) as f32;
                let ring = (1. - y * y).max(0.).sqrt();
                let (sn, cs) = (y * 3.3 + side * TAU / 2. + t * 4.2).sin_cos();
                let mut d = lean(ring * cs, y, ring * sn);
                let at = 1. - 2. * (t * 0.8).fract();
                d.glow = (1. - (y - at).abs() * 3.5).max(0.);
                d
            }
            Self::Write => {
                let row = (i / 10) as f32;
                let across = (i % 10) as f32 / 9. * 2. - 1.;
                let level = (row - 2.5) * 0.335;
                let half = (1f32 - level * level).max(0.).sqrt();
                let x = across * half * 0.97;
                let swell = (x * 3.1 + row * 0.9 - t * 4.).sin();
                let y = level + 0.13 * swell * (1. - across * across);
                Dot {
                    x,
                    y,
                    z: 0.75 - 0.9 * across.abs(),
                    glow: 0.45 * swell.max(0.),
                }
            }
            Self::Fold => {
                let beat = 0.5 + 0.5 * (t * 2.3 - share * 1.4).sin();
                let r = 0.34 + 0.62 * beat;
                let d = globe(i, t * 1.1 + (1. - beat) * 1.6);
                Dot {
                    x: d.x * r,
                    y: d.y * r,
                    z: d.z,
                    glow: 0.5 * (1. - beat),
                }
            }
            Self::Hold => globe(i, 0.6),
        }
    }
}
/// The current shape and the one it comes from.
#[derive(Clone, Copy)]
pub struct Morph {
    from: Orb,
    to: Orb,
    since: Option<Instant>,
}
impl Default for Morph {
    fn default() -> Self {
        Self::still(Orb::default())
    }
}
impl Morph {
    pub fn still(orb: Orb) -> Self {
        Self {
            from: orb,
            to: orb,
            since: None,
        }
    }
    pub fn towards(&mut self, orb: Orb) -> Self {
        if self.to != orb {
            // Steps may change faster than a transition: start from the last shape.
            self.from = self.to;
            self.to = orb;
            self.since = Some(Instant::now());
        }
        *self
    }
    fn blend(&self) -> f32 {
        match self.since {
            Some(at) if !motion::reduce() => {
                let t = (at.elapsed().as_secs_f32() / 0.55).min(1.);
                t * t * (3. - 2. * t)
            }
            _ => 1.,
        }
    }
}
fn mixed(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn view(morph: Morph, tint: u32, sz: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let blend = morph.blend();
            // A finished `Hold` needs no more frames: it is the user's turn.
            let t = if morph.to == Orb::Hold && blend >= 1. {
                0.
            } else {
                motion::alive().unwrap_or(0.)
            };
            let ink = |orb: Orb| if orb == Orb::Hold { AMBER } else { tint };
            let color = motion::mix(ink(morph.from), ink(morph.to), blend);
            let radius = sz * 0.42;
            let mut dots: Vec<Dot> = (0..DOTS)
                .map(|i| {
                    let d = morph.to.dot(i, t);
                    if blend >= 1. {
                        return d;
                    }
                    let a = morph.from.dot(i, t);
                    Dot {
                        x: mixed(a.x, d.x, blend),
                        y: mixed(a.y, d.y, blend),
                        z: mixed(a.z, d.z, blend),
                        glow: mixed(a.glow, d.glow, blend),
                    }
                })
                .collect();
            dots.sort_by(|a, b| a.z.total_cmp(&b.z));
            for d in dots {
                let near = (d.z * 0.5 + 0.5).clamp(0., 1.);
                let r = sz * (0.021 + 0.02 * near + 0.016 * d.glow);
                let light = color.blend(Rgba {
                    a: (d.glow * 0.75).min(1.),
                    ..rgb(0xffffff)
                });
                let mut dot: Hsla = light.into();
                dot.a = (0.2 + 0.62 * near + 0.4 * d.glow).min(1.);
                let at = b.center() + point(px(d.x * radius - r), px(d.y * radius - r));
                let rect = Bounds::new(at, size(px(r * 2.), px(r * 2.)));
                w.paint_quad(fill(rect, dot).corner_radii(px(r)));
            }
        },
    )
    .size(px(sz))
    .flex_shrink_0()
}
#[cfg(test)]
mod tests {
    use super::{DOTS, Orb};
    const ALL: [Orb; 7] = [
        Orb::Wake,
        Orb::Think,
        Orb::Search,
        Orb::Run,
        Orb::Write,
        Orb::Fold,
        Orb::Hold,
    ];
    #[test]
    fn dots_stay_inside_and_never_jump() {
        for orb in ALL {
            for step in 0..600 {
                let t = 40. + step as f32 / 30.;
                for i in 0..DOTS {
                    let (a, b) = (orb.dot(i, t), orb.dot(i, t + 1. / 30.));
                    assert!(a.x.hypot(a.y) <= 1.08, "{orb:?} {i} {t}");
                    assert!((a.x - b.x).hypot(a.y - b.y) < 0.2, "{orb:?} {i} {t}");
                    assert!((0. ..=1.).contains(&a.glow) && a.z.abs() <= 1.01, "{orb:?}");
                }
            }
        }
    }
    #[test]
    fn every_tool_title_has_a_shape() {
        for (title, orb) in [
            ("↳ Lire src/main.rs", Orb::Search),
            ("Web · prix", Orb::Search),
            ("Écrire note.txt", Orb::Write),
            ("Edit note.txt", Orb::Write),
            ("Commande", Orb::Run),
            ("Python cell", Orb::Run),
        ] {
            assert_eq!(Orb::tool(title), orb, "{title}");
        }
    }
}
