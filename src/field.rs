//! Native version of the unscrolled wave on https://unharnessed.dev/fr.
//! All distances are logical points; only the final glyph positions snap to pixels.
use super::*;
use std::{sync::LazyLock, time::Instant};

const RAMP: &str = " .:-=+*#%";
const ROW: f32 = 13.;
const FONT: f32 = 11.;
const INTRO: f32 = 0.9;
const BG: u32 = 0x1a1a1b;

// The site uses two nine-character sprite strips, with a nonlinear alpha ramp.
fn palette(rgb24: u32, base: f32, gain: f32) -> [Hsla; 9] {
    std::array::from_fn(|i| {
        let mut ink: Hsla = rgb(rgb24).into();
        ink.a = ((base + gain * (i as f32 / 8.).powf(1.4)) * 1000.).round() / 1000.;
        ink
    })
}
static INK: LazyLock<[[Hsla; 9]; 2]> =
    LazyLock::new(|| [palette(0xececee, 0.04, 0.30), palette(ICE, 0.24, 0.72)]);

// Relative displacement from the centre, not the raw pointer. The three filters
// have the same response on a 60 Hz monitor and on a ProMotion display.
#[derive(Default, Clone, Copy)]
struct Wave {
    time: f32,
    dx: f32,
    dy: f32,
    strength: f32,
}
impl Wave {
    fn advance(&mut self, dt: f32, target: Option<(f32, f32)>) {
        self.time += dt;
        let frames = 60. * dt.min(0.05);
        let follow = 1. - 0.94_f32.powf(frames);
        let (x, y) = target.unwrap_or_default();
        self.dx += (x - self.dx) * follow;
        self.dy += (y - self.dy) * follow;
        let on = if target.is_some() { 1. } else { 0. };
        self.strength += (on - self.strength) * (1. - 0.92_f32.powf(frames));
    }

    fn sample(self, x: f32, y: f32, width: f32, height: f32, band: f32) -> (f32, bool) {
        let (u, v) = (x + 36. * self.dx, y + 36. * self.dy);
        let radial = (u - width * 0.5).powi(2) + (v - height * 0.5).powi(2);
        let mut value = 0.42
            + 0.22 * (u * 0.021 + self.time * 0.6).sin() * band
            + 0.18 * ((u * 0.7 - v) * 0.011 + self.time * 0.32).sin()
            + 0.10 * (radial.sqrt() * 0.03 - self.time * 0.9).sin();
        let mut glow = 0.;
        if self.strength > 0.004 {
            let distance2 =
                (x - (self.dx + 0.5) * width).powi(2) + (y - (self.dy + 0.5) * height).powi(2);
            if distance2 < 320. * 320. {
                glow = (-distance2 / 12800.).exp() * self.strength;
                value += glow * (0.4 + 0.18 * (distance2.sqrt() * 0.08 - self.time * 4.).sin());
            }
        }
        (value, glow > 0.3)
    }

    fn band(self, y: f32) -> f32 {
        ((y + self.dy * 36.) * 0.017 - self.time * 0.45).cos()
    }
}

// Stable per-cell reveal times, without allocating a noise texture on resize.
fn delay(col: usize, row: usize) -> f32 {
    let mut h = (col as u32).wrapping_mul(0x9e3779b1) ^ (row as u32).wrapping_mul(0x85ebca77);
    h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
    (h >> 8) as f32 * (0.85 / 16777216.)
}

fn level(value: f32, radius2: f32) -> usize {
    // Same soft quiet zone as data-quiet="0.9" on the site's central lockup.
    let fade = if radius2 < 2.25 {
        1. - 0.9 * (-radius2 * radius2).exp()
    } else {
        1.
    };
    ((value * fade * 9.) as usize).min(8)
}

// GPUI 0.2 keeps the last in-window position, even on MouseExited, and only
// installs an AppKit tracking area on pop-ups. Read the actual window-relative
// position on the frames we already draw. No global monitor or event interception.
#[cfg(windows)]
use native::pointer;
#[cfg(target_os = "macos")]
fn pointer(w: &Window) -> Option<Point<Pixels>> {
    let main = objc2::MainThreadMarker::new()?;
    let window = objc2_app_kit::NSApplication::sharedApplication(main).keyWindow()?;
    let p = window.mouseLocationOutsideOfEventStream();
    Some(point(
        px(p.x as f32),
        w.viewport_size().height - px(p.y as f32),
    ))
}

fn target(bounds: Bounds<Pixels>, p: Point<Pixels>) -> Option<(f32, f32)> {
    if bounds.is_empty() || !bounds.contains(&p) {
        return None;
    }
    let local = p - bounds.origin;
    Some((
        f32::from(local.x) / f32::from(bounds.size.width) - 0.5,
        f32::from(local.y) / f32::from(bounds.size.height) - 0.5,
    ))
}

#[derive(Default)]
struct Stage {
    last: Option<Instant>,
    wave: Wave,
    revealed: bool,
}
impl Stage {
    fn frame(&mut self, bounds: Bounds<Pixels>, paused: bool, w: &Window) {
        if paused || !motion::active(w) {
            self.last = None;
            self.wave.strength = 0.;
            // Never replay the entrance after a pause or a focus change.
            self.revealed |= paused || motion::reduce() || self.wave.time > 0.;
            return;
        }
        w.request_animation_frame();
        let now = Instant::now();
        let dt = self
            .last
            .replace(now)
            .map_or(0., |prev| now.duration_since(prev).as_secs_f32());
        self.wave
            .advance(dt, pointer(w).and_then(|p| target(bounds, p)));
        self.revealed |= self.wave.time >= INTRO;
    }
}

/// Rounded area kept free of glyphs, relative to the field. The native material
/// of the composer lies below GPUI: anything painted there would cover it.
#[derive(Clone, Copy, Debug)]
pub struct Hole {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}
impl Hole {
    /// Whether a glyph centred here would touch the area or its edge.
    fn covers(&self, x: f32, y: f32) -> bool {
        let far = |p: f32, start: f32, len: f32| {
            let half = len / 2. - self.radius;
            ((p - start - len / 2.).abs() - half).max(0.)
        };
        let (dx, dy) = (far(x, self.x, self.width), far(y, self.y, self.height));
        dx.hypot(dy) < self.radius + 8.
    }
}
fn paint(
    bounds: Bounds<Pixels>,
    wave: Wave,
    reveal: bool,
    center: f32,
    hole: Option<Hole>,
    w: &mut Window,
) {
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    let line = w.text_system().shape_line(
        RAMP.into(),
        px(FONT),
        &[TextRun {
            len: RAMP.len(),
            font: font(sys::MONO),
            color: rgb(ICE).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }],
        None,
    );
    let Some(run) = line.runs.first().filter(|r| r.glyphs.len() == RAMP.len()) else {
        return;
    };
    let step = f32::from(line.width) / RAMP.len() as f32;
    if step <= 0. {
        return;
    }
    let scale = w.scale_factor();
    let snap = |p: f32| px((p * scale).round() / scale);
    let cols = (width / step).ceil() as usize;
    let rows = (height / ROW).ceil() as usize;
    let radius_x = (width * 0.60).clamp(360., 660.) * 0.54 + 20.;
    let radius_y = (height * 0.36).clamp(160., 425.) * 0.5 + 14.;
    let intro = if reveal { wave.time / INTRO } else { 1. };
    let ink = &*INK;
    // One layer and one shaped alphabet. The atlas is shared by all cells.
    w.paint_layer(bounds, |w| {
        for row in 0..rows {
            let y = row as f32 * ROW;
            let band = wave.band(y);
            // Canvas top baseline: 1 pt inset + 8.36 pt Menlo ascent at 11 pt.
            let baseline = snap(y + 9.36);
            let ry2 = ((y + ROW * 0.5 - height * center) / radius_y).powi(2);
            for col in 0..cols {
                let x = col as f32 * step;
                if hole.is_some_and(|h| h.covers(x + step * 0.5, y + ROW * 0.5)) {
                    continue;
                }
                let (mut value, mut blue) = wave.sample(x, y, width, height, band);
                if intro < 1. {
                    let age = intro - delay(col, row);
                    if age < 0. {
                        continue;
                    }
                    if age < 0.06 {
                        value = 1.;
                        blue = true;
                    }
                }
                let rx = (x + step * 0.5 - width * 0.5) / radius_x;
                let index = level(value, rx * rx + ry2);
                if index == 0 {
                    continue;
                }
                let _ = w.paint_glyph(
                    bounds.origin + point(snap(x), baseline),
                    run.font_id,
                    run.glyphs[index].id,
                    px(FONT),
                    ink[blue as usize][index],
                );
            }
        }
    });
}

pub fn backdrop(center: f32, paused: bool, hole: Option<Hole>) -> Div {
    let layer = canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            if bounds.is_empty() {
                return;
            }
            w.with_global_id("ascii-wave".into(), |id, w| {
                w.with_element_state(id, |prev: Option<Stage>, w| {
                    let mut stage = prev.unwrap_or_default();
                    stage.frame(bounds, paused, w);
                    let wave = if motion::reduce() {
                        Wave::default()
                    } else {
                        stage.wave
                    };
                    paint(
                        bounds,
                        wave,
                        !stage.revealed && stage.last.is_some(),
                        center,
                        hole,
                        w,
                    );
                    ((), stage)
                })
            });
        },
    )
    .size_full();
    div()
        .absolute()
        .inset_0()
        .size_full()
        .overflow_hidden()
        // The panel behind has the same colour, and the composer its own.
        .when(hole.is_none(), |d| d.bg(rgb(BG)))
        .child(layer)
}

#[cfg(test)]
mod tests {
    #[test]
    fn composer_stays_clear_but_its_corners_follow_the_shape() {
        let hole = super::Hole {
            x: 100.,
            y: 500.,
            width: 600.,
            height: 94.,
            radius: 25.,
        };
        assert!(hole.covers(400., 540.) && hole.covers(104., 547.) && hole.covers(400., 495.));
        assert!(!hole.covers(400., 480.) && !hole.covers(80., 547.) && !hole.covers(400., 610.));
        assert!(!hole.covers(99., 499.));
    }
    use super::{INK, RAMP, ROW, Wave, level, target};
    use gpui::{Bounds, point, px, size};

    #[test]
    fn site_samples_at_rest_and_under_the_cursor() {
        // 1300 × 862 viewport, Menlo 11 px, before the central quiet mask.
        let x = 34. * 6.6225586;
        let y = 25. * ROW;
        let idle = Wave {
            time: 2.4,
            ..Wave::default()
        };
        let hover = Wave {
            dx: -0.32,
            dy: -0.12,
            strength: 1.,
            ..idle
        };
        for (frame, expected, hot, glyph) in
            [(idle, 0.168498, false, b'.'), (hover, 0.492359, true, b'=')]
        {
            let (value, blue) = frame.sample(x, y, 1300., 862., frame.band(y));
            assert!((value - expected).abs() < 0.00001);
            assert_eq!(blue, hot);
            assert_eq!(RAMP.as_bytes()[level(value, 3.)], glyph);
        }
        assert_eq!(level(1., 0.), 0);
        assert_eq!(level(1.25, 3.), 8);
        assert_eq!(INK[0][8].a, 0.34);
        assert_eq!(INK[1][8].a, 0.96);
    }

    #[test]
    fn follows_at_the_same_speed_on_promotion_and_fades_on_exit() {
        let simulate = |hz: u32| {
            let mut wave = Wave::default();
            for _ in 0..hz / 4 {
                wave.advance(1. / hz as f32, Some((-0.32, 0.12)));
            }
            wave
        };
        let mut a = simulate(60);
        let b = simulate(120);
        assert!((a.dx - b.dx).abs() < 0.00001 && (a.dy - b.dy).abs() < 0.00001);
        assert!((a.strength - b.strength).abs() < 0.00001 && a.strength > 0.3);
        for _ in 0..90 {
            a.advance(1. / 60., None);
        }
        assert!(a.strength < 0.004 && a.dx.abs() < 0.002 && a.dy.abs() < 0.002);
    }

    #[test]
    fn pointer_is_relative_to_the_panel_not_the_screen() {
        let panel = Bounds::new(point(px(314.), px(42.)), size(px(886.), px(748.)));
        assert_eq!(target(panel, point(px(757.), px(416.))), Some((0., 0.)));
        for (x, y) in [
            (200., 120.),
            (640., 20.),
            (1201., 250.),
            (700., 791.),
            (-3., 600.),
        ] {
            assert!(target(panel, point(px(x), px(y))).is_none());
        }
    }
}
