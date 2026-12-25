//! Speak instead of typing. Words arrive in the draft while you talk; nothing is
//! sent by itself.
use super::*;
#[cfg(windows)]
use absent::*;
use std::{ffi::CStr, os::raw::c_char};
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn dt_available() -> i32;
    fn dt_start();
    fn dt_finish();
    fn dt_cancel();
    fn dt_poll(text: *mut c_char, size: i32, volume: *mut f32) -> i32;
}
/// Windows has its own dictation: this app only opens it, and hears nothing.
#[cfg(windows)]
mod absent {
    use super::c_char;
    pub unsafe fn dt_available() -> i32 {
        0
    }
    pub unsafe fn dt_start() {
        crate::native::dictate()
    }
    pub unsafe fn dt_finish() {}
    pub unsafe fn dt_cancel() {}
    pub unsafe fn dt_poll(_: *mut c_char, _: i32, _: *mut f32) -> i32 {
        0
    }
}
const BARS: usize = 34;
pub struct Session {
    chat: usize,
    /// What was already written before speaking.
    before: String,
    heard: String,
    finishing: bool,
    pub levels: Vec<f32>,
}
impl Session {
    pub fn finishing(&self) -> bool {
        self.finishing
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: main thread only, like every call in this file.
        unsafe { dt_cancel() }
    }
}
fn joined(before: &str, heard: &str) -> String {
    match (before.trim_end(), heard) {
        ("", h) => h.to_owned(),
        (b, "") => b.to_owned(),
        (b, h) => format!("{b} {h}"),
    }
}
/// The last words may still change: they are written, but look tentative.
fn settled(text: &str, heard: &str) -> usize {
    let words = heard.split_whitespace().rev().take(2);
    let loose: usize = words.map(|w| w.len() + 1).sum();
    let mut at = text.len().saturating_sub(loose.saturating_sub(1));
    while !text.is_char_boundary(at) {
        at -= 1
    }
    at
}
impl Desk {
    pub fn toggle_voice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = &mut self.voice {
            if !v.finishing {
                v.finishing = true;
                unsafe { dt_finish() }
            }
            cx.notify();
            return;
        }
        let index = self.index;
        let Some(c) = self
            .chats
            .get_mut(index)
            .filter(|c| !c.dormant && !c.browsing)
        else {
            return;
        };
        if sys::WINDOWS {
            w.focus(&c.editor.focus_handle(cx));
            unsafe { dt_start() }
            return;
        }
        // SAFETY: reads the main bundle only.
        if unsafe { dt_available() } == 0 {
            c.draft.error =
                "La dictée fonctionne dans l’app installée, pas dans la version de dev.".into();
            cx.notify();
            return;
        }
        c.draft.error.clear();
        w.focus(&c.editor.focus_handle(cx));
        self.voice = Some(Session {
            chat: index,
            before: c.editor.read(cx).content.to_string(),
            heard: String::new(),
            finishing: false,
            levels: vec![0.; BARS],
        });
        unsafe { dt_start() }
        cx.notify()
    }
    /// Keep what was heard so far and stop at once, before sending.
    pub fn end_voice(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = self.voice.take()
            && let Some(c) = self.chats.get(v.chat)
        {
            c.editor.update(cx, |e, _| e.tentative(None));
        }
    }
    pub fn poll_voice(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(v) = &mut self.voice else {
            return false;
        };
        let mut text = vec![0 as c_char; 32 * 1024];
        let mut volume = 0f32;
        // SAFETY: the buffer outlives the call, which always writes a final zero.
        let (state, heard) = unsafe {
            let state = dt_poll(text.as_mut_ptr(), text.len() as i32, &mut volume);
            (
                state,
                CStr::from_ptr(text.as_ptr()).to_string_lossy().into_owned(),
            )
        };
        let gone = v.chat != self.index;
        let Some(c) = self.chats.get_mut(v.chat) else {
            self.voice = None;
            return true;
        };
        if state == 5 {
            c.draft.error = heard;
            c.editor.update(cx, |e, _| e.tentative(None));
            self.voice = None;
            return true;
        }
        v.levels.rotate_left(1);
        if let Some(last) = v.levels.last_mut() {
            // Speech is mostly between 0.005 and 0.2: show it on a log scale.
            *last = ((volume.max(1e-4).log10() + 2.6) / 2.).clamp(0., 1.);
        }
        if heard != v.heard {
            v.heard = heard;
            let all = joined(&v.before, &v.heard);
            let from = settled(&all, &v.heard);
            c.editor.update(cx, |e, cx| {
                e.dictate(all, cx);
                e.tentative(Some(from));
            });
        }
        if state == 4 || state == 0 && v.finishing || gone {
            c.editor.update(cx, |e, _| e.tentative(None));
            self.voice = None;
        }
        true
    }
}
/// Volume of the last seconds, newest on the right.
pub fn meter(levels: Vec<f32>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let step = f32::from(b.size.width) / levels.len().max(1) as f32;
            for (i, v) in levels.iter().enumerate() {
                let edge = (i as f32 / levels.len() as f32 * std::f32::consts::PI).sin();
                let h = 2. + 15. * v * (0.35 + 0.65 * edge);
                let x = b.origin.x + px(i as f32 * step + step / 2. - 0.75);
                let rect = Bounds::new(point(x, b.center().y - px(h / 2.)), size(px(1.5), px(h)));
                w.paint_quad(
                    fill(rect, rgba(0xffffff66 + (0x88 as f32 * v) as u32)).corner_radii(px(0.75)),
                );
            }
        },
    )
    .w(px(118.))
    .h(px(18.))
}
#[cfg(test)]
mod tests {
    use super::{joined, settled};
    #[test]
    fn dictated_words_follow_the_draft_and_only_the_last_ones_are_tentative() {
        assert_eq!(joined("Corrige ", "le titre"), "Corrige le titre");
        assert_eq!(joined("", "été"), "été");
        assert_eq!(joined("Déjà", ""), "Déjà");
        let all = joined("", "rends le graphique lisible");
        assert_eq!(&all[settled(&all, &all)..], "graphique lisible");
        assert_eq!(settled("été", "été"), 0);
    }
}
