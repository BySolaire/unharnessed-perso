//! AppKit is decoration below GPUI; the window itself stays opaque.
use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::{CString, c_char, c_void};
const ART: &[u8] = include_bytes!("../assets/Origine.png");
unsafe extern "C" {
    fn gl_sync(
        raw: *mut c_void,
        bytes: *const u8,
        len: usize,
        solid: i32,
        still: i32,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        col: f64,
        tray: f64,
        foot: f64,
        radius: f64,
        show_tab: i32,
        site: i32,
        bg: u32,
        raised: u32,
        text: u32,
    ) -> i32;
    fn gl_tab(raw: *mut c_void, x: f64, y: f64, w: f64, h: f64);
    fn ge_menu(raw: *mut c_void, x: f64, y: f64, lines: *const Line, count: usize) -> i32;
    fn ge_choice(raw: *mut c_void) -> i32;
}
fn with_view<T: Default>(w: &Window, f: impl FnOnce(*mut c_void) -> T) -> T {
    if objc2::MainThreadMarker::new().is_some()
        && let Ok(handle) = HasWindowHandle::window_handle(w)
        && let RawWindowHandle::AppKit(raw) = handle.as_raw()
    {
        f(raw.ns_view.as_ptr())
    } else {
        T::default()
    }
}
// Do not use NSVisualEffectView or a transparent window, even while in Glass mode.

/// Rust borrows the GPUI view on the main thread only. AppKit owns the plane.
pub fn sync(w: &Window, m: look::Page, show_tab: bool, mat: bool) -> bool {
    with_view(w, |raw| unsafe {
        gl_sync(
            raw,
            ART.as_ptr(),
            ART.len(),
            (motion::solid() || mat) as i32,
            motion::reduce() as i32,
            m.x.into(),
            m.top.into(),
            m.width.into(),
            m.height.into(),
            m.column.into(),
            m.tray.into(),
            m.foot.into(),
            look::RADIUS.into(),
            show_tab as i32,
            1,
            theme::tone(look::BG),
            theme::tone(look::RAISED),
            theme::tone(look::TEXT),
        ) != 0
    })
}
/// Always use actual layout bounds. Text width depends on the system font and tab label.
pub fn anchor() -> impl IntoElement {
    canvas(
        |b, w, _| {
            // SAFETY: only called in prepaint on the owning thread, with a live handle.
            with_view(w, |raw| unsafe {
                gl_tab(
                    raw,
                    f32::from(b.origin.x) as f64,
                    f32::from(b.origin.y) as f64,
                    f32::from(b.size.width) as f64,
                    f32::from(b.size.height) as f64,
                )
            })
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
/// A line of the native menu, as `GELine` in Glacier.m.
#[repr(C)]
struct Line {
    label: *const c_char,
    svg: *const u8,
    size: usize,
    key: *const c_char,
    mods: i32,
    depth: i32,
    flags: i32,
}
/// AppKit copies everything before this returns.
pub fn popup(items: &[menu::Item], pos: Point<Pixels>, w: &Window) -> bool {
    let text = |s: &str| CString::new(s.replace('\0', " ")).unwrap_or_default();
    let lines = menu::flat(items);
    let texts: Vec<_> = lines
        .iter()
        .map(|(_, item)| {
            let keys = item.shortcut().and_then(|k| Keystroke::parse(&k).ok());
            let mods = keys.as_ref().map_or(0, |k| {
                let m = k.modifiers;
                let on = [m.platform, m.shift, m.alt, m.control].into_iter();
                on.enumerate().map(|(i, on)| (on as i32) << i).sum()
            });
            // Only a character: arrows and other keys have no plain name here.
            let key = keys.map(|k| k.key).filter(|k| k.chars().count() == 1);
            (text(&item.label), text(&key.unwrap_or_default()), mods)
        })
        .collect();
    let raw: Vec<_> = lines
        .iter()
        .zip(&texts)
        .map(|((depth, item), (label, key, mods))| {
            let svg = lunicons::load(item.icon)
                .or_else(|| icons::load(item.icon))
                .unwrap_or_default();
            let flags = [item.on, item.checked, item.rule].into_iter();
            Line {
                label: label.as_ptr(),
                svg: svg.as_ptr(),
                size: svg.len(),
                key: key.as_ptr(),
                mods: *mods,
                depth: *depth,
                flags: flags.enumerate().map(|(i, on)| (on as i32) << i).sum(),
            }
        })
        .collect();
    with_view(w, |view| unsafe {
        ge_menu(
            view,
            f32::from(pos.x) as f64,
            f32::from(pos.y) as f64,
            raw.as_ptr(),
            raw.len(),
        ) != 0
    })
}
pub fn choice(w: &Window) -> i32 {
    with_view(w, |raw| Some(unsafe { ge_choice(raw) })).unwrap_or(-1)
}
