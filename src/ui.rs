use super::*;
use std::borrow::Cow;
pub struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let bytes: &'static [u8] = match path {
            "glacier-veil.webp" => include_bytes!("../assets/glacier/veil.webp"),
            "glacier-core.png" => include_bytes!("../assets/glacier/core.png"),
            "glacier-fjord.webp" => include_bytes!("../assets/glacier/fjord.webp"),
            "wordmark-initial" => include_bytes!("../assets/wordmark-initial.svg"),
            "wordmark-letters" => include_bytes!("../assets/wordmark-letters.svg"),
            "glyph" => include_bytes!("../assets/glyph.svg"),
            _ => {
                return Ok(lunicons::load(path)
                    .or_else(|| icons::load(path))
                    .map(Cow::Borrowed));
            }
        };
        Ok(Some(Cow::Borrowed(bytes)))
    }
    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}
pub fn icon(key: &'static str, sz: f32) -> impl IntoElement {
    glyph(key, sz, 0xb5c1ce)
}
// Shared floating surfaces, with a quiet outline even over the moving field.
pub fn popover() -> Div {
    col()
        .rounded(px(14.))
        .border_1()
        .border_color(rgba(0xffffff1c))
        .bg(motion::glass(0x202022fc))
        .shadow_lg()
        .occlude()
}
pub fn tooltip(text: impl Into<SharedString>) -> Div {
    let text = text.into();
    let text = shortcuts::live(&text).map_or(text, Into::into);
    label(text)
        .max_w(px(430.))
        .rounded(px(7.))
        .shadow_md()
        .border_1()
        .border_color(rgba(0xffffff1c))
        .bg(rgb(0x28282b))
        .text_color(rgb(TEXT))
        .line_height(px(17.))
        .px_2()
        .py_1()
}
pub struct Tip(pub &'static str);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        tooltip(self.0)
    }
}
pub fn toggle(active: bool) -> Stateful<Div> {
    row()
        .id("switch")
        .rounded_full()
        .flex_shrink_0()
        .w(px(35.))
        .h(px(20.))
        .cursor_pointer()
        .child(motion::switch(active))
}
pub fn action(key: &'static str, hint: &'static str) -> Stateful<Div> {
    tinted_action(key, hint, 0x8c8c91)
}
pub fn tinted_action(key: &'static str, hint: &'static str, ink: u32) -> Stateful<Div> {
    let send = matches!(key, "queue" | "send");
    let round = send || matches!(key, "stop" | "plus" | "clip");
    let disabled = send && ink == DIM;
    let primary = ink == 0x06141c;
    let icon = match key {
        "check" if ink == ICE => motion::copied(17.).into_any_element(),
        "send" => glyph("up", 18., 0x161617).into_any_element(),
        "stop" => div()
            .size(px(11.))
            .rounded(px(2.))
            .bg(rgb(0x171719))
            .into_any_element(),
        _ if disabled || primary => glyph(key, 17., ink).into_any_element(),
        _ => lunicons::control(
            key,
            17.,
            if ink == ICE { 0xb5c1ce } else { ink },
            ink == ICE,
        )
        .into_any_element(),
    };
    row()
        .id(key)
        .group(lunicons::GROUP)
        .size(px(32.))
        .flex_shrink_0()
        .rounded_lg()
        .when(round, |d| d.rounded_full())
        .when(send, |d| d.child(motion::send_fill(!disabled)))
        .when(!disabled, |d| {
            d.cursor_pointer().child(motion::surface(
                if round { 20. } else { 8. },
                if primary {
                    0xd7e9f4
                } else if key == "stop" {
                    0xdedee3
                } else {
                    0x28313c
                },
                None,
            ))
        })
        .justify_center()
        .tooltip(move |_, cx| cx.new(|_| Tip(hint)).into())
        .child(icon)
}
/// Unharnessed: the two-stroke U is the first letter, never a separate icon.
/// Both vectors use the same em box, so rounding to device pixels can't shift
/// the first letter relative to the remaining ten. Overused Grotesk 460,
/// tracking −0.025em; the two inks follow the selected appearance.
pub fn brand(sz: f32) -> Div {
    const WIDTH_EM: f32 = 5.4822;
    let mask = |path: &'static str, color| {
        svg()
            .path(path)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .text_color(rgb(color))
    };
    div()
        .relative()
        .flex_shrink_0()
        .w(px(sz * WIDTH_EM))
        // Keep the original line box and the vertical placement of its neighbours.
        .h(px((sz * 1.41).round()))
        .child(mask("wordmark-initial", ICE))
        .child(mask("wordmark-letters", TEXT))
}

pub fn mono(cx: &App) -> &'static str {
    static FAMILY: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    FAMILY.get_or_init(|| {
        const BEST: &str = if sys::WINDOWS {
            "Cascadia Mono"
        } else {
            "SF Mono"
        };
        if cx
            .text_system()
            .all_font_names()
            .iter()
            .any(|name| name == BEST)
        {
            BEST
        } else {
            sys::MONO
        }
    })
}
pub use crate::motion::orb;
/// Part of a circle, clockwise from the top.
fn arc(center: Point<Pixels>, radius: f32, thick: f32, end: f32, color: Rgba, w: &mut Window) {
    sweep(center, radius, thick, 0., end, color, w)
}
/// Part of a circle from anywhere, in turns.
pub fn sweep(
    center: Point<Pixels>,
    radius: f32,
    thick: f32,
    from: f32,
    length: f32,
    color: Rgba,
    w: &mut Window,
) {
    let at = |turn: f32| {
        let (sn, cs) = ((from + turn) * std::f32::consts::TAU).sin_cos();
        center + point(px(sn * radius), px(-cs * radius))
    };
    let end = length.min(0.9999);
    let mut path = PathBuilder::stroke(px(thick));
    path.move_to(at(0.));
    // Two halves: a full turn has no direction as a single arc.
    let radii = point(px(radius), px(radius));
    path.arc_to(radii, px(0.), false, true, at(end / 2.));
    path.arc_to(radii, px(0.), false, true, at(end));
    if let Ok(path) = path.build() {
        w.paint_path(path, color)
    }
}
/// A thin track and the filled part over it. Several fit in one another: each
/// one needs a parent with its own id, for its animation.
pub fn circle(radius: f32, thick: f32, ratio: f32, ink: u32) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let ratio = motion::meter(ratio, w);
            arc(b.center(), radius, thick, 1., rgba(0xffffff26), w);
            if ratio > 0.004 {
                arc(b.center(), radius, thick, ratio, rgb(ink), w);
            }
        },
    )
}
/// Share of the context in use.
pub fn ring(usage: Option<(u64, u64)>) -> impl IntoElement {
    let ratio = usage
        .map(|(t, w)| t as f32 / w.max(1) as f32)
        .unwrap_or_default()
        .min(1.);
    circle(6.25, 1.75, ratio, if ratio > 0.85 { 0xf6c991 } else { ICE }).size(px(18.))
}
/// Quiet square control of the composer and the pill.
pub fn square(id: &'static str, key: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .size(px(30.))
        .flex_shrink_0()
        .justify_center()
        .rounded(px(9.))
        .cursor_pointer()
        .hover(|d| d.bg(rgba(0xffffff14)))
        .child(glyph(key, 17., look::SOFT))
}
#[derive(Clone, Copy, PartialEq)]
pub enum Press {
    /// Available, without a fill of its own.
    Plain,
    Off,
    Ready,
    Stop,
    /// Stop, next to something else to do.
    Quiet,
}
/// The main button. It stays in place and changes colour with its role.
pub fn press(id: &'static str, key: &'static str, state: Press) -> Stateful<Div> {
    let (fill, alpha, ink) = match state {
        Press::Plain => (0xffffff, 0., look::SOFT),
        Press::Off => (0xffffff, 0.09, look::MUTED),
        Press::Ready => (0xf6f6f7, 1., 0x161617),
        Press::Stop => (0xe5484d, 1., 0xffffff),
        Press::Quiet => (0xe5484d, 0., 0xe5484d),
    };
    let stop = matches!(state, Press::Stop | Press::Quiet);
    row()
        .id(id)
        .relative()
        .size(px(30.))
        .flex_shrink_0()
        .justify_center()
        .rounded(px(9.))
        .when(state != Press::Off, |d| {
            let soft = matches!(state, Press::Plain | Press::Quiet);
            d.cursor_pointer().hover(move |d| {
                if soft {
                    d.bg(rgba(0xffffff17))
                } else {
                    d.opacity(0.88)
                }
            })
        })
        .child(motion::blend(fill, alpha, 9.))
        .child(if stop {
            div()
                .size(px(10.))
                .rounded(px(2.5))
                .bg(gpui::rgb(ink))
                .into_any_element()
        } else {
            glyph(key, 17., ink).into_any_element()
        })
}

/// Quiet shortcut hint. Use the same keycaps in menus and empty states.
pub fn keycap(key: impl Into<SharedString>) -> Div {
    label(shortcuts::hint(key))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(0xc0c1c6))
        .bg(rgba(0xffffff09))
        .border_1()
        .border_color(rgba(0xffffff16))
        .rounded(px(5.))
        .px(px(5.))
        .line_height(px(17.))
        .flex_shrink_0()
}
pub fn glyph(key: &'static str, sz: f32, ink: u32) -> impl IntoElement {
    svg()
        .path(key)
        .text_color(rgb(ink))
        .size(px(sz))
        .flex_shrink_0()
}
