//! AppKit is decoration below GPUI; the window itself stays opaque.
use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;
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
    fn ge_context(
        raw: *mut c_void,
        x: f64,
        y: f64,
        saved: i32,
        visible: i32,
        current: i32,
        can_reopen: i32,
        archived: i32,
        busy: i32,
    ) -> i32;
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
pub fn popup(s: &Desk, id: usize, pos: Point<Pixels>, w: &Window) -> bool {
    let c = &s.chats[id];
    with_view(w, |raw| unsafe {
        ge_context(
            raw,
            f32::from(pos.x) as f64,
            f32::from(pos.y) as f64,
            c.meta.pinned as i32,
            s.tabs.contains(&id) as i32,
            (s.index == id) as i32,
            s.closed_tabs.last().is_some() as i32,
            c.meta.archived as i32,
            c.run.start.is_some() as i32,
        ) != 0
    })
}
pub fn choice(w: &Window) -> i32 {
    with_view(w, |raw| Some(unsafe { ge_choice(raw) })).unwrap_or(-1)
}
