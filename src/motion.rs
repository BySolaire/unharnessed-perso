//! All movement is measured in seconds; no frame count assumptions on ProMotion.
use super::*;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
static REDUCED: AtomicBool = AtomicBool::new(false);
static SOLID: AtomicBool = AtomicBool::new(false);
pub fn glass(tint: u32) -> Rgba {
    if SOLID.load(Ordering::Relaxed) {
        rgb(tint >> 8)
    } else {
        rgba(tint)
    }
}
pub fn solid() -> bool {
    SOLID.load(Ordering::Relaxed)
}
pub fn background() -> WindowBackgroundAppearance {
    WindowBackgroundAppearance::Opaque
}
/// Opaque surfaces, then reduced motion, as set in the system.
#[cfg(target_os = "macos")]
fn wanted() -> (bool, bool) {
    let system = objc2_app_kit::NSWorkspace::sharedWorkspace();
    (
        system.accessibilityDisplayShouldReduceTransparency(),
        system.accessibilityDisplayShouldReduceMotion(),
    )
}
#[cfg(windows)]
use native::preferences as wanted;
pub fn preferences() {
    let (solid, still) = wanted();
    SOLID.store(
        solid || std::env::var_os("UH_REDUCE_TRANSPARENCY").is_some(),
        Ordering::Relaxed,
    );
    REDUCED.store(
        still || std::env::var_os("UH_REDUCE_MOTION").is_some(),
        Ordering::Relaxed,
    );
}
pub fn reduce() -> bool {
    REDUCED.load(Ordering::Relaxed)
}
pub fn active(w: &Window) -> bool {
    !reduce() && w.is_window_active()
}
pub fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(4)
}
pub fn appear<E: Styled + IntoElement + 'static>(
    element: E,
    key: impl Into<ElementId>,
    ms: u64,
    dy: f32,
) -> AnyElement {
    if reduce() {
        return element.into_any_element();
    }
    element
        .with_animation(
            key,
            Animation::new(Duration::from_millis(ms)).with_easing(ease),
            move |el, v| el.relative().top(px(dy * (1. - v))).opacity(v),
        )
        .into_any_element()
}
#[derive(Default)]
pub struct Slide<const MS: u32 = 225> {
    from: f32,
    to: f32,
    start: Option<Instant>,
}
impl<const MS: u32> Slide<MS> {
    fn value(&self, now: Instant) -> f32 {
        if self.from == self.to {
            return self.to;
        }
        let Some(start) = self.start else {
            return self.to;
        };
        let t = now.saturating_duration_since(start).as_secs_f32() * 1000. / MS as f32;
        self.from + (self.to - self.from) * ease(t)
    }
    fn advance(&mut self, visible: bool, now: Instant, instant: bool) -> f32 {
        self.retarget(if visible { 1. } else { 0. }, now, instant)
    }
    fn retarget(&mut self, goal: f32, now: Instant, instant: bool) -> f32 {
        // Preserve the exact endpoint, even when retargeted between two frames.
        if self.start.is_none() || instant {
            self.from = goal;
            self.to = goal;
            self.start = Some(now);
            return goal;
        }
        let current = self.value(now);
        if goal != self.to {
            self.from = current;
            self.to = goal;
            self.start = Some(now)
        }
        if (current - goal).abs() < 0.0005 {
            self.from = goal;
            goal
        } else {
            current
        }
    }
    pub fn sample(&mut self, visible: bool, w: &Window) -> f32 {
        let n = self.advance(visible, Instant::now(), !active(w));
        if n != self.to {
            w.request_animation_frame()
        }
        n
    }
}
/// Debug builds: `UH_SLOW=12` stretches the springs, to look at a transition.
#[cfg(debug_assertions)]
fn slow() -> f32 {
    static SLOW: std::sync::LazyLock<f32> = std::sync::LazyLock::new(|| {
        let set = std::env::var("UH_SLOW").ok().and_then(|v| v.parse().ok());
        set.unwrap_or(1.)
    });
    *SLOW
}
/// A damped spring, integrated in fixed steps: retargeting keeps the speed, so
/// a shape that changes its mind halfway never jumps nor restarts.
#[derive(Clone, Copy, Default)]
pub struct Spring {
    pub at: f32,
    speed: f32,
    /// Time not integrated yet, shorter than a step.
    rest: f32,
    last: Option<Instant>,
}
impl Spring {
    const STEP: f32 = 1. / 240.;
    fn advance(&mut self, goal: f32, dt: f32) -> bool {
        // Slightly under critical damping: about 2 % of overshoot.
        const PULL: f32 = 340.;
        const DRAG: f32 = 29.;
        self.rest += dt.min(0.064);
        while self.rest >= Self::STEP {
            self.rest -= Self::STEP;
            self.speed += (PULL * (goal - self.at) - DRAG * self.speed) * Self::STEP;
            self.at += self.speed * Self::STEP;
        }
        let still = (goal - self.at).abs() < 0.25 && self.speed.abs() < 4.;
        if still {
            (self.at, self.speed) = (goal, 0.);
        }
        !still
    }
    pub fn to(&mut self, goal: f32, w: &Window) -> f32 {
        let now = Instant::now();
        let Some(last) = self.last.filter(|_| !reduce()) else {
            *self = Self {
                at: goal,
                speed: 0.,
                rest: 0.,
                last: Some(now),
            };
            return goal;
        };
        if self.at == goal && self.speed == 0. {
            self.last = Some(now);
            return goal;
        }
        // After a rest the clock is old: the first step must stay small.
        let dt = now.duration_since(last).as_secs_f32();
        let dt = if dt > 0.1 { Self::STEP } else { dt };
        #[cfg(debug_assertions)]
        let dt = dt / slow();
        self.last = Some(now);
        if self.advance(goal, dt) {
            w.request_animation_frame()
        }
        self.at
    }
    pub fn snap(&mut self, value: f32) {
        (self.at, self.speed) = (value, 0.);
        self.last = Some(Instant::now());
    }
}
/// Filled part of a gauge.
pub fn level(ratio: f32, ink: u32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let t = meter(ratio, w);
            let bar = Bounds::new(b.origin, size(b.size.width * t, b.size.height));
            w.paint_quad(fill(bar, rgb(ink)).corner_radii(px(2.)));
        },
    )
    .size_full()
}
/// A background that fades from its previous colour, for controls that change
/// their role in place.
pub fn blend(color: u32, alpha: f32, radius: f32) -> impl IntoElement {
    #[derive(Default)]
    struct Shade {
        from: Option<(u32, f32)>,
        to: Option<(u32, f32)>,
        t: Slide<190>,
    }
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let ink = local(w, "blend", |s: &mut Shade, w| {
                if s.to != Some((color, alpha)) {
                    s.from = s.to.or(Some((color, alpha)));
                    s.to = Some((color, alpha));
                    s.t = Slide::default();
                    s.t.track(0., w);
                }
                let t = s.t.track(1., w);
                let (a, from) = s.from.unwrap_or((color, alpha));
                let mut ink = mix(a, color, t);
                ink.a = from + (alpha - from) * t;
                ink
            });
            w.paint_quad(fill(b, ink).corner_radii(px(radius)));
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}
/// Keep the pane's internal layout at its full width. Only the clip and offset animate.
pub fn rail(content: Div, width: f32, progress: f32, right: bool) -> Div {
    let full = width + 16.;
    div()
        .h_full()
        .relative()
        .flex_shrink_0()
        .overflow_hidden()
        .w(px(full * progress))
        .child(
            div()
                .absolute()
                .h_full()
                .w(px(full))
                .opacity(progress)
                .when(!right, |d| d.right_0())
                .when(right, |d| d.left_0())
                .child(content),
        )
}

/// Signs of life may last for hours: about 30 frames per second, not the
/// display's 120. `beat` asks for the next one from the main timer.
pub const BEAT: u64 = 33;
static DRAWN: AtomicBool = AtomicBool::new(false);
/// Time for a sign of life. It also runs in a visible window without focus. A
/// covered window is not painted, so it stops asking by itself.
pub fn alive() -> Option<f32> {
    static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    (!reduce()).then(|| {
        DRAWN.store(true, Ordering::Relaxed);
        START.elapsed().as_secs_f32()
    })
}
/// Whether something alive was painted since the last call.
pub fn beat() -> bool {
    DRAWN.swap(false, Ordering::Relaxed)
}
/// A soft light crossing the current step, from left to right.
pub fn sheen(text: String, moving: bool) -> StyledText {
    static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    if !moving || reduce() {
        return StyledText::new(text);
    }
    let count = text.chars().count() as f32;
    // The pause between two passes is the same for a short and a long label.
    let at = (START.elapsed().as_secs_f32() * 15.) % (count + 26.) - 5.;
    let spans: Vec<_> = text
        .char_indices()
        .enumerate()
        .map(|(n, (from, c))| {
            let near = 1. - ((n as f32 - at).abs() / 5.).min(1.);
            let color = mix(look::SOFT, 0xffffff, near * near * (3. - 2. * near));
            let style = HighlightStyle {
                color: Some(color.into()),
                ..Default::default()
            };
            (from..from + c.len_utf8(), style)
        })
        .collect();
    StyledText::new(text).with_highlights(spans)
}

/// Small neutral orb for work that belongs to the app, not to an agent.
pub fn orb() -> impl IntoElement {
    orb::view(orb::Morph::still(orb::Orb::Think), ICE, 20.)
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, Slide, Spring};
    #[test]
    fn spring_settles_quickly_with_little_overshoot_and_survives_a_change() {
        for rate in [30., 60., 120.] {
            let mut s = Spring::default();
            let (mut top, mut frames) = (0f32, 0);
            while s.advance(100., 1. / rate) {
                top = top.max(s.at);
                frames += 1;
                assert!(frames as f32 / rate < 0.7, "{rate}");
            }
            assert!(s.at == 100. && top < 104., "{top}");
        }
        let mut s = Spring::default();
        (0..6).for_each(|_| {
            s.advance(100., 1. / 60.);
        });
        let (at, speed) = (s.at, s.speed);
        s.advance(20., 1. / 240.);
        assert!((s.at - at).abs() < 6. && speed > 0.);
    }

    #[test]
    fn multi_tab_retarget_is_continuous() {
        let t = Instant::now();
        let mut s = Slide::<210>::default();
        assert_eq!(s.retarget(1., t, false), 1.);
        assert_eq!(s.retarget(4., t, false), 1.);
        let mid = t + Duration::from_millis(54);
        let position = s.retarget(4., mid, false);
        assert!(position > 1. && position < 4.);
        assert_eq!(s.retarget(0., mid, false), position);
        let end = mid + Duration::from_millis(210);
        assert_eq!(s.retarget(0., end, false), 0.);
        assert_eq!(s.retarget(2., end, true), 2.);
        assert_eq!(s.retarget(2., end, false), 2.);
    }
    #[test]
    fn meter_has_no_overshoot_or_frame_count_dependency() {
        let t = Instant::now();
        let mut sparse = Slide::<260>::default();
        let mut dense = Slide::<260>::default();
        for s in [&mut sparse, &mut dense] {
            s.retarget(0.1, t, false);
            s.retarget(0.89, t, false);
        }
        let mut prev = 0.1;
        for i in 1..=130 {
            let next = dense.retarget(0.89, t + Duration::from_millis(i), false);
            assert!((prev..=0.89).contains(&next));
            prev = next;
        }
        assert_eq!(
            prev,
            sparse.retarget(0.89, t + Duration::from_millis(130), false)
        );
        assert_eq!(
            sparse.retarget(0.89, t + Duration::from_secs(2), false),
            0.89
        );
    }
    #[test]
    fn color_endpoints_and_clamping() {
        assert_eq!(super::mix(0x212932, super::ICE, -1.), super::rgb(0x212932));
        assert_eq!(super::mix(0x212932, super::ICE, 2.), super::rgb(super::ICE));
    }
    #[test]
    fn icon_first_frame_reversal_and_reduced_motion() {
        let mut s = Slide::<150>::default();
        let t = Instant::now();
        assert_eq!(s.advance(true, t, false), 1.);
        s.advance(false, t, false);
        let mid = t + Duration::from_millis(45);
        let v = s.advance(false, mid, false);
        assert!(v > 0. && v < 1.);
        assert_eq!(s.advance(true, mid, false), v);
        assert_eq!(s.advance(true, mid + Duration::from_millis(150), false), 1.);
        assert_eq!(s.advance(false, mid + Duration::from_millis(151), true), 0.);
    }
    #[test]
    fn reversal_is_continuous() {
        let mut s = Slide::<225>::default();
        let t = Instant::now();
        assert_eq!(s.advance(false, t, false), 0.);
        s.advance(true, t, false);
        let mid = t + Duration::from_millis(45);
        let v = s.advance(true, mid, false);
        assert!(v > 0. && v < 1.);
        assert_eq!(s.advance(false, mid, false), v);
        assert_eq!(s.advance(false, t + Duration::from_secs(1), false), 0.);
        assert_eq!(s.advance(true, t, true), 1.);
    }
}

/// Clamp both rails together during crossover (including interrupted transitions).
pub fn columns(space: f32, left: f32, nav: f32, right: f32, dock: f32) -> (f32, f32, f32) {
    let used = (left + 16.) * nav + (right + 16.) * dock;
    let scale = if used > 0. {
        ((space - 448.) / used).clamp(0., 1.)
    } else {
        1.
    };
    (
        nav * scale,
        dock * scale,
        ((space - used * scale - 878.) * 0.5).max(0.),
    )
}
/// Expand the tools pane in place; direct manipulation always follows the cursor.
#[derive(Default)]
pub struct Width {
    from: f32,
    to: f32,
    start: Option<Instant>,
    viewport: Pixels,
    visible: bool,
}
impl Width {
    pub fn sample(&mut self, width: f32, visible: bool, drag: bool, w: &Window) -> f32 {
        let viewport = w.viewport_size().width;
        let direct = drag || !active(w) || viewport != self.viewport || !self.visible;
        self.viewport = viewport;
        self.visible = visible;
        if !visible {
            return if self.to > 0. { self.to } else { width };
        }
        if direct {
            self.to = width;
            self.start = None;
            return width;
        }
        let now = Instant::now();
        let progress = self
            .start
            .map_or(1., |t| ease(now.duration_since(t).as_secs_f32() / 0.205));
        let current = self.from + (self.to - self.from) * progress;
        if width != self.to {
            self.from = current;
            self.to = width;
            self.start = Some(now)
        }
        if (current - width).abs() > 0.25 {
            w.request_animation_frame();
            current
        } else {
            self.start = None;
            width
        }
    }
}

#[cfg(test)]
mod layout_tests {
    use super::columns;
    #[test]
    fn crossovers_keep_center() {
        for width in [860., 1010., 1200., 1440., 2560.] {
            for i in 0..=20 {
                for j in 0..=20 {
                    let (l, r, g) = columns(width, 410., i as f32 / 20., 720., j as f32 / 20.);
                    let center = width - l * 426. - r * 736. - 2. * g;
                    assert!((447.99..=878.01).contains(&center));
                }
            }
        }
    }
    #[test]
    fn stable_layout_does_not_move_rails() {
        assert_eq!(columns(1200., 248., 1., 360., 1.), (1., 1., 0.));
        assert_eq!(columns(1610., 248., 1., 360., 0.), (1., 0., 234.));
    }
}

// Local paint-only tracks. No timers, invalidation of the text layout, or size changes.
// A reversal starts at the currently drawn value, not at the previous endpoint.
impl<const MS: u32> Slide<MS> {
    pub fn towards(&mut self, goal: f32, snap: bool, w: &Window) -> f32 {
        if snap {
            self.retarget(goal, Instant::now(), true)
        } else {
            self.track(goal, w)
        }
    }
    fn track(&mut self, goal: f32, w: &Window) -> f32 {
        let n = self.retarget(goal, Instant::now(), !active(w));
        if n != self.to {
            w.request_animation_frame()
        }
        n
    }
}
fn local<S: Default + 'static, R>(
    w: &mut Window,
    key: &'static str,
    f: impl FnOnce(&mut S, &Window) -> R,
) -> R {
    w.with_global_id(key.into(), |id, w| {
        w.with_element_state(id, |prev: Option<S>, w| {
            let mut state = prev.unwrap_or_default();
            (f(&mut state, w), state)
        })
    })
}
pub fn mix(a: u32, b: u32, t: f32) -> Rgba {
    rgb(a).blend(Rgba {
        a: t.clamp(0., 1.),
        ..rgb(b)
    })
}
pub fn send_fill(ready: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let t = local(w, "send-ready", |s: &mut Slide<145>, w| s.sample(ready, w));
            w.paint_quad(fill(b, mix(0x414143, 0xf6f6f7, t)).corner_radii(px(16.)));
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}
pub fn meter(value: f32, w: &mut Window) -> f32 {
    local(w, "meter", |s: &mut Slide<260>, w| {
        s.track(value.clamp(0., 1.), w)
    })
}
#[derive(Default)]
struct Surface {
    hover: Slide<145>,
    press: Slide<95>,
    selected: Slide<165>,
    tint: u32,
}
// A menu has one cursor. Pointer movement and keyboard navigation both move it;
// a stationary pointer must not paint a second highlight under a keyboard choice.
pub fn menu_cursor(selected: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let t = local(w, "menu-cursor", |s: &mut Slide<95>, w| {
                s.sample(selected, w)
            });
            if t > 0. {
                w.paint_quad(fill(b, Hsla::from(rgb(SELECT)).opacity(t)).corner_radii(px(7.)));
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}
// A non-occluding first child, under the label. GPUI resolves hover against the
// parent group, including clipping, menus and the entire padded hit target.
pub fn surface(radius: f32, hover: u32, selected: Option<u32>) -> Stateful<Div> {
    group_surface(lunicons::GROUP.into(), radius, hover, selected)
}
pub fn group_surface(
    group: SharedString,
    radius: f32,
    hover: u32,
    selected: Option<u32>,
) -> Stateful<Div> {
    div()
        .id("feedback")
        .absolute()
        .inset_0()
        .size_full()
        .text_color(rgb(PANEL))
        // Only this empty layer inherits the group signal, never its siblings.
        .group_hover(group.clone(), |d| d.text_color(rgb(ICE)))
        .group_active(group, |d| d.text_color(rgb(0xffffff)))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    let signal = w.text_style().color;
                    let pressed = signal == Hsla::from(rgb(0xffffff));
                    let over = pressed || signal == Hsla::from(rgb(ICE));
                    let (h, p, s, tint) = local(w, "surface", |state: &mut Surface, w| {
                        if let Some(tint) = selected {
                            state.tint = tint;
                        }
                        (
                            state.hover.sample(over, w),
                            state.press.sample(pressed, w),
                            state.selected.sample(selected.is_some(), w),
                            state.tint,
                        )
                    });
                    let r = px(radius.min(f32::from(bounds.size.height) * 0.5));
                    if h > 0. {
                        w.paint_quad(
                            fill(bounds, Hsla::from(rgb(hover)).opacity(h * (1. - s)))
                                .corner_radii(r),
                        )
                    }
                    if s > 0. {
                        w.paint_quad(fill(bounds, Hsla::from(rgb(tint)).opacity(s)).corner_radii(r))
                    }
                    if p > 0. {
                        w.paint_quad(
                            fill(bounds, Hsla::from(rgb(0xffffff)).opacity(p * 0.095))
                                .corner_radii(r),
                        )
                    }
                },
            )
            .size_full(),
        )
}
// A single moving well instead of independently blinking tab backgrounds.
#[derive(Clone, Copy)]
pub enum Strip {
    Dock,
}
pub fn indicator(strip: Strip, index: usize) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let slot = local(w, "tab-position", |s: &mut Slide<210>, w| {
                s.track(index as f32, w)
            });
            let Strip::Dock = strip;
            let (offset, sz) = (point(px(slot * 36.), px(0.)), size(px(32.), px(32.)));
            let rect = Bounds::new(b.origin + offset, sz);
            w.paint_quad(fill(rect, rgb(SELECT)).corner_radii(px(8.)));
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}
pub fn switch(on: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let t = local(w, "toggle-track", |s: &mut Slide<180>, w| s.sample(on, w));
            w.paint_quad(fill(b, mix(0x3c3c41, ICE, t)).corner_radii(px(10.)));
            let dot = Bounds::new(
                b.origin + point(px(3. + 15. * t), px(3.)),
                size(px(14.), px(14.)),
            );
            w.paint_quad(fill(dot, mix(0xd7d7da, 0x19323d, t)).corner_radii(px(7.)))
        },
    )
    .size_full()
}
fn transform(b: Bounds<Pixels>, w: &Window, angle: f32, scale: f32) -> TransformationMatrix {
    let center = b.center().scale(w.scale_factor());
    TransformationMatrix::unit()
        .translate(center)
        .rotate(Radians(angle))
        .scale(size(scale, scale))
        .translate(
            point(px(-f32::from(b.center().x)), px(-f32::from(b.center().y)))
                .scale(w.scale_factor()),
        )
}
/// Rotate one cached sprite rather than rasterizing at every intermediate angle.
pub fn chevron(open: bool, up: bool, sz: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, cx| {
            let t = local(w, "chevron", |s: &mut Slide<175>, w| s.sample(open, w));
            let (key, angle) = if up {
                ("down", -std::f32::consts::PI * t)
            } else {
                ("right", std::f32::consts::FRAC_PI_2 * t)
            };
            let mat = transform(b, w, angle, 1.);
            let _ = w.paint_svg(
                b,
                key.into(),
                mat,
                mix(0xb5c1ce, if up { ICE } else { 0xd6d6d8 }, t).into(),
                cx,
            );
        },
    )
    .size(px(sz))
    .flex_shrink_0()
}
#[derive(Default)]
struct Confirmation {
    start: Option<Instant>,
    finished: bool,
}
/// Shared feedback for copying a message, code snippet or tool result.
pub fn copied(sz: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, cx| {
            let t = local(w, "copied", |state: &mut Confirmation, w| {
                if !active(w) {
                    state.finished = true;
                    return 1.;
                }
                if state.finished {
                    return 1.;
                }
                let start = state.start.get_or_insert_with(Instant::now);
                let t = (start.elapsed().as_secs_f32() / 0.26).min(1.);
                if t < 1. {
                    w.request_animation_frame()
                }
                t
            });
            let scale = 1. - 0.32 * (1. - ease(t * 1.7)) + 0.09 * (t * std::f32::consts::PI).sin();
            let mat = transform(b, w, 0., scale);
            let _ = w.paint_svg(b, "check".into(), mat, rgb(ICE).into(), cx);
        },
    )
    .size(px(sz))
    .flex_shrink_0()
}
