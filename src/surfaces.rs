//! What can be opened beside the thread, one letter each. Only what works here
//! and now is listed.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Terminal,
    Files,
    Changes,
    Git,
    Kernel,
    History,
}
use Side::*;
impl Side {
    fn info(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Terminal => ("Terminal", "term", "t"),
            Files => ("Fichiers", "files6", "f"),
            Changes => ("Modifications", "diff", "d"),
            Git => ("Git et branches", "branch6", "g"),
            Kernel => ("Kernel", "kernel6", "k"),
            History => ("Historique du projet", "history", "h"),
        }
    }
}
fn offered(c: &Chat) -> Vec<Side> {
    let git = c.facts.repository;
    [Terminal, Files, Changes, Git, Kernel, History]
        .into_iter()
        .filter(|s| git || !matches!(s, Changes | Git))
        .collect()
}
impl Desk {
    pub fn surfaces(&self, c: &Chat, cx: &mut Context<Self>) -> Div {
        let rows = offered(c).into_iter().enumerate().map(|(i, s)| {
            let (name, icon, key) = s.info();
            let line = row()
                .id(("surface", i))
                .h(px(34.))
                .px(px(9.))
                .gap(px(11.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0xffffff0d)))
                .child(ui::glyph(icon, 16., look::SOFT))
                .child(div().flex_1().text_size(px(13.5)).child(name))
                .child(ui::keycap(key.to_uppercase()))
                .on_click(cx.listener(move |d, _, w, cx| d.open_surface(s, w, cx)));
            motion::appear(
                row().w_full().child(line.flex_1()),
                ("surface-in", i),
                170 + i as u64 * 28,
                9.,
            )
        });
        col().size_full().items_center().justify_center().child(
            col()
                .w(px(250.))
                .child(
                    label("Ouvrir à côté")
                        .mb(px(10.))
                        .text_center()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(TEXT)),
                )
                .children(rows),
        )
    }
    fn open_surface(&mut self, s: Side, w: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.chats.get_mut(self.index) else {
            return;
        };
        c.dock.choosing = false;
        c.dock.zoom = false;
        c.dock.book.cancel_open();
        match s {
            Terminal => {
                c.dock.term_open = false;
                self.toggle_term(w, cx);
                if let Some(c) = self.chats.get_mut(self.index) {
                    c.dock.zoom = true;
                }
            }
            Changes => self.show_review(w, cx),
            Git => self.show_branches(w, cx),
            History => {
                c.show_dock = false;
                self.show_history(w, cx)
            }
            Files | Kernel => {
                c.dock.tab = if s == Files {
                    dock::Tab::Files
                } else {
                    dock::Tab::Kernel
                };
                c.reload();
                w.focus(&c.editor.focus_handle(cx));
            }
        }
        cx.notify()
    }
    /// Letters choose while the list has the focus, never while a field has it.
    pub fn surface_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if k.modifiers.modified() || !self.focus.is_focused(w) || self.overlay.is_some() {
            return false;
        }
        let Some(c) = self
            .chats
            .get(self.index)
            .filter(|c| c.show_dock && c.dock.choosing && !c.browsing)
        else {
            return false;
        };
        let Some(s) = offered(c).into_iter().find(|s| s.info().2 == k.key) else {
            return false;
        };
        cx.stop_propagation();
        w.prevent_default();
        self.open_surface(s, w, cx);
        true
    }
}
