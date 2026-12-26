use super::*;
#[derive(Default)]
pub struct Menu {
    rail: bool,
    index: usize,
    dismissed: Option<(usize, String)>,
    scroll: ScrollHandle,
}
const ROW: f32 = 36.;
const VISIBLE: usize = 6;
// GPUI reads the scroll handle's previous bounds before the first prepaint.
// Seed a pixel offset on open; subsequent arrow keys use native scroll-to-item.
fn initial_row(selected: usize, count: usize) -> usize {
    selected
        .saturating_sub(VISIBLE / 2)
        .min(count.saturating_sub(VISIBLE))
}
impl Menu {
    fn open_at(&mut self, selected: usize, count: usize) {
        self.index = selected;
        self.scroll = ScrollHandle::new();
        self.scroll.set_offset(point(
            px(0.),
            px(-(initial_row(selected, count) as f32) * ROW),
        ));
    }
}
struct OptionRow {
    mark: icons::Mark,
    key: String,
    title: String,
    detail: String,
    active: bool,
}
struct Choices {
    title: &'static str,
    replace: Option<usize>,
    rows: Vec<OptionRow>,
}
impl Chat {
    fn choices(&self, cx: &App) -> Option<Choices> {
        if self.browsing {
            return None;
        }
        if self.picker == Some("voice") {
            let now = self.speaker();
            return Some(Choices {
                title: "Interlocuteur",
                replace: None,
                rows: team::everyone()
                    .into_iter()
                    .map(|r| OptionRow {
                        mark: models::mark(&r.model),
                        active: r.id == now.id,
                        detail: r.detail(),
                        title: r.name,
                        key: r.id,
                    })
                    .collect(),
            });
        }
        let token = self.editor.read(cx).token()?;
        if Some(&token) == self.menu.dismissed.as_ref() {
            return None;
        }
        let (start, word) = token;
        let agents = word.strip_prefix('@').map(|q| {
            let q = search::fold(q);
            team::everyone()
                .into_iter()
                .filter(|r| r.id.starts_with(&q))
                .take(if q.is_empty() { 4 } else { 6 })
                .map(|r| OptionRow {
                    mark: models::mark(&r.model),
                    key: format!("@{}", r.id),
                    title: format!("@{}", r.id),
                    detail: r.detail(),
                    active: false,
                })
                .collect::<Vec<_>>()
        });
        let named = agents.as_ref().is_some_and(|a| !a.is_empty());
        let files = self
            .draft
            .suggestions(&word)
            .into_iter()
            .map(|(key, detail)| OptionRow {
                mark: if let Some(file) = key.strip_prefix('@') {
                    icons::file(file)
                } else {
                    icons::skill(&key)
                },
                title: key.clone(),
                key,
                detail,
                active: false,
            });
        let rows: Vec<_> = agents.into_iter().flatten().chain(files).collect();
        (!rows.is_empty()).then_some(Choices {
            rows,
            replace: Some(start),
            title: if named {
                "Rôles et fichiers"
            } else if word.starts_with('@') {
                "Fichiers"
            } else {
                "Commandes"
            },
        })
    }
    pub fn menu_open(&self, cx: &App) -> bool {
        self.choices(cx).is_some()
    }
    pub fn dismiss(&mut self, cx: &App) {
        self.picker = None;
        self.menu.dismissed = self.editor.read(cx).token();
        self.menu.index = 0;
    }
}
pub fn effort(s: &str) -> &str {
    match s {
        "off" => "Désactivé",
        "minimal" => "Minimal",
        "low" => "Faible",
        "medium" => "Moyen",
        "high" => "Élevé",
        "xhigh" => "Très élevé",
        "max" => "Max",
        "ultra" => "Ultra",
        "persistent" => "Continu",
        "default" => "Auto",
        _ => s,
    }
}
fn shifted(index: usize, len: usize, step: isize) -> usize {
    if len == 0 {
        0
    } else {
        (index.min(len - 1) as isize + step).rem_euclid(len as isize) as usize
    }
}
impl Chat {
    fn can_choose(&self, key: &str) -> bool {
        self.status == "Prêt" || key == "voice" && self.status == "Déconnecté"
    }
}
impl Desk {
    pub fn move_choice(&mut self, step: isize, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            cx.stop_propagation();
            self.shift_overlay(step, cx);
            return;
        }
        let Some(c) = self.chats.get_mut(self.index) else {
            return;
        };
        if let Some(menu) = c.choices(cx) {
            c.menu.index = shifted(c.menu.index, menu.rows.len(), step);
            c.menu.scroll.scroll_to_item(c.menu.index);
            cx.stop_propagation();
            cx.notify()
        }
    }
    pub fn pick(&mut self, index: Option<usize>, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(c) = self.chats.get_mut(self.index) else {
            return false;
        };
        let Some(menu) = c.choices(cx) else {
            return false;
        };
        let i = index.unwrap_or_else(|| c.menu.index.min(menu.rows.len().saturating_sub(1)));
        if let Some(choice) = menu.rows.get(i) {
            if let Some(start) = menu.replace {
                c.editor.update(cx, |v, cx| {
                    v.complete(start, &format!("{} ", choice.key), w, cx)
                });
            } else if c.picker == Some("voice") {
                if let Some(role) = team::find(&choice.key) {
                    c.dismiss(cx);
                    c.choose_voice(role);
                    c.refresh();
                }
            }
        }
        c.dismiss(cx);
        w.focus(&c.editor.focus_handle(cx));
        cx.notify();
        true
    }
    // Completion follows the text field; config popovers follow their own button,
    // even while a pane resizes. Keep the menu out of the trigger's hit target.
    pub fn suggestions(&self, c: &Chat, short: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = c.choices(cx)?;
        // A multiline draft plus six attachments can leave less than 220 pt.
        // Keep completion reachable even with a warning or a queue above it.
        let panel = self.menu_panel(c, menu, if short { 4 } else { VISIBLE }, cx);
        let anchor = anchored()
            .anchor(Corner::BottomLeft)
            .offset(point(px(0.), px(-8.)))
            .snap_to_window_with_margin(Edges {
                top: px(chrome::HEIGHT + 8.),
                left: px(10.),
                right: px(10.),
                bottom: px(10.),
            })
            .child(div().w(px(408.)).flex_shrink_0().child(panel));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size(px(0.))
                .child(deferred(anchor))
                .into_any_element(),
        )
    }
    pub fn config_control(
        &self,
        c: &Chat,
        key: &'static str,
        rail: bool,
        button: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let shown = c.picker == Some(key) && c.menu.rail == rail;
        let ready = c.can_choose(key);
        let mut parent = row()
            .relative()
            .min_w_0()
            .when(rail, |d| d.mb_2().flex_shrink_0())
            .when(matches!(key, "voice" | "access"), |d| d.flex_shrink_0())
            .when(!rail && matches!(key, "model" | "thought_level"), |d| {
                d.max_w(relative(if key == "model" { 0.5 } else { 0.29 }))
            })
            .child(button.when(!ready, |d| d.opacity(0.65)).when(ready, |d| {
                d.cursor_pointer().on_click(cx.listener(move |s, _, w, cx| {
                    // Outside mouse-down already closed this popup. A second click
                    // on the same trigger must not immediately reopen it.
                    if !shown {
                        s.open_choice(key, rail, w, cx);
                    }
                }))
            }));
        if shown && let Some(menu) = c.choices(cx) {
            let width = if matches!(key, "model" | "voice" | "access") {
                352.
            } else {
                254.
            };
            let panel = self.menu_panel(c, menu, VISIBLE, cx);
            let anchor = anchored()
                .anchor(if rail || key == "voice" {
                    Corner::BottomLeft
                } else {
                    Corner::BottomRight
                })
                .offset(if rail {
                    point(px(7.), px(0.))
                } else {
                    point(px(0.), px(-7.))
                })
                .snap_to_window_with_margin(px(10.))
                .child(div().w(px(width)).flex_shrink_0().child(panel));
            parent = parent.child(
                div()
                    .absolute()
                    .map(|d| {
                        if key == "voice" {
                            d.left_0()
                        } else {
                            d.right_0()
                        }
                    })
                    .top_0()
                    .when(rail, |d| d.top_full())
                    .size(px(0.))
                    .child(deferred(anchor)),
            );
        }
        parent
    }
    fn menu_panel(
        &self,
        c: &Chat,
        menu: Choices,
        capacity: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chosen = c.menu.index.min(menu.rows.len().saturating_sub(1));
        let mut list = col()
            .id("menu-list")
            .track_scroll(&c.menu.scroll)
            .overflow_y_scroll()
            .max_h(px(ROW * capacity as f32));
        if menu.rows.is_empty() {
            list = list.child(label("Aucune option disponible").p_3());
        }
        let count = menu.rows.len();
        let wide = if c.picker == Some("voice") {
            0.56
        } else {
            0.38
        };
        for (i, item) in menu.rows.into_iter().enumerate() {
            let hint = if item.detail.is_empty() {
                item.title.clone()
            } else {
                format!("{} · {}", item.title, item.detail)
            };
            let (title, detail): (SharedString, SharedString) =
                (item.title.into(), item.detail.into());
            list = list.child(
                row()
                    .id(("option", i))
                    .group(lunicons::GROUP)
                    .cursor_pointer()
                    .flex_shrink_0()
                    .h(px(ROW))
                    .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(hint.clone())).into())
                    .rounded_md()
                    .px_2()
                    .gap_2()
                    .child(motion::menu_cursor(i == chosen))
                    .on_mouse_move(cx.listener(move |s, _, _, cx| {
                        if let Some(c) = s.chats.get_mut(s.index)
                            && c.menu.index != i
                        {
                            c.menu.index = i;
                            cx.notify();
                        }
                    }))
                    .child(item.mark.small(16.))
                    .child(div().min_w_0().text_size(px(13.5)).truncate().child(title))
                    .child(div().flex_1())
                    .when(!detail.is_empty(), |d| {
                        d.child(label(detail).max_w(relative(wide)).min_w_0().truncate())
                    })
                    .when(item.active, |d| d.child(ui::glyph("check", 15., ICE)))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.pick(Some(i), w, cx);
                    })),
            )
        }
        let panel = ui::popover()
            .p(px(6.))
            .gap_1()
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                if let Some(c) = s.chats.get_mut(s.index) {
                    c.dismiss(cx);
                    cx.notify()
                }
            }))
            .child(
                row()
                    .px_2()
                    .h(px(26.))
                    .gap_1()
                    .child(label(menu.title).font_weight(FontWeight::MEDIUM))
                    .when(count > capacity, |d| {
                        d.child(
                            label(format!("{} / {count}", chosen + 1))
                                .ml_1()
                                .text_size(px(11.)),
                        )
                    })
                    .child(div().flex_1())
                    .child(ui::keycap("↑"))
                    .child(ui::keycap("↓"))
                    .child(ui::keycap("↵")),
            )
            .child(list);
        motion::appear(panel, menu.title, 150, 4.)
    }
    pub fn open_choice(
        &mut self,
        key: &'static str,
        rail: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(c) = self.chats.get_mut(self.index) else {
            return;
        };
        let shown = c.picker == Some(key) && c.menu.rail == rail;
        if c.can_choose(key) {
            c.dismiss(cx);
            if !shown {
                c.picker = Some(key);
                c.menu.rail = rail;
                if let Some(menu) = c.choices(cx) {
                    let selected = menu.rows.iter().position(|o| o.active).unwrap_or(0);
                    c.menu.open_at(selected, menu.rows.len());
                }
            }
            w.focus(&c.editor.focus_handle(cx));
            cx.notify()
        }
    }
    fn voice_button(&self, c: &Chat, compact: bool, cx: &mut Context<Self>) -> Div {
        let role = c.speaker();
        let shown = c.picker == Some("voice");
        let hint = format!("Interlocuteur · {} · {}", role.name, role.detail());
        let button = row()
            .id("composer-voice")
            .group(lunicons::GROUP)
            .min_w_0()
            .gap(px(6.))
            .px_2()
            .h(px(29.))
            .child(motion::surface(8., 0x262a30, shown.then_some(SELECT)))
            .child(models::mark(&role.model).small(15.))
            .flex_shrink_0()
            .when(!compact, |d| {
                d.child(
                    label(chrome::caption(role.name, 112., 13., cx))
                        .text_size(px(13.))
                        .whitespace_nowrap()
                        .text_color(rgb(if shown { ICE } else { TEXT })),
                )
            })
            .child(ui::icon("down", 11.))
            .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(hint.clone())).into());
        self.config_control(c, "voice", false, button, cx)
    }
    /// Dictation, then the action of Enter. Stop turns red in the same place, and
    /// steps aside as soon as there is something to send.
    pub fn send_controls(&self, c: &Chat, cx: &mut Context<Self>) -> Div {
        use ui::Press;
        let busy = matches!(c.status, "En cours" | "Arrêt…");
        let text = !c.editor.read(cx).content.trim().is_empty();
        let speaking = self.voice.is_some();
        let steer = c.steerable(&c.editor.read(cx).content);
        let queue = !steer && (busy || c.queue.waiting() || c.queue.editing());
        let ok = text && c.status != "Arrêt…";
        let mut group = row()
            .mb(px(7.))
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(11.))
            .bg(rgba(0xffffff0d));
        if busy && text {
            group = group.child(
                ui::press("stop-aside", "stop", Press::Quiet)
                    .tooltip(|_, cx| cx.new(|_| ui::Tip("Arrêter l’agent")).into())
                    .on_click(cx.listener(|s, _, _, cx| s.stop_turn(cx))),
            )
        }
        if steer && text {
            group = group.child(
                ui::square("send-later", "queue")
                    .tooltip(|_, cx| cx.new(|_| ui::Tip("Envoyer après ce tour  ⌘ ↵")).into())
                    .on_click(cx.listener(|s, _, w, cx| s.submit(true, w, cx))),
            )
        } else if !(busy && text) {
            group = group.child(
                ui::press(
                    "voice",
                    if speaking { "stop" } else { "mic" },
                    if speaking { Press::Quiet } else { Press::Plain },
                )
                .tooltip(move |_, cx| {
                    cx.new(|_| {
                        ui::Tip(if speaking {
                            "Terminer la dictée"
                        } else {
                            "Dicter le message"
                        })
                    })
                    .into()
                })
                .on_click(cx.listener(|s, _, w, cx| s.toggle_voice(w, cx))),
            )
        }
        let main = if busy && !text {
            ui::press("main-action", "stop", Press::Stop)
                .tooltip(|_, cx| cx.new(|_| ui::Tip("Arrêter l’agent")).into())
                .on_click(cx.listener(|s, _, _, cx| s.stop_turn(cx)))
        } else {
            let hint = if steer {
                "Envoyer maintenant à l’agent  ↵"
            } else if queue {
                "Envoyer après ce tour  ↵"
            } else {
                "Envoyer  ↵"
            };
            let icon = if queue { "queue" } else { "up" };
            ui::press(
                "main-action",
                icon,
                if ok { Press::Ready } else { Press::Off },
            )
            .tooltip(move |_, cx| cx.new(|_| ui::Tip(hint)).into())
            .when(ok, |d| {
                d.on_click(cx.listener(|s, _, w, cx| s.send(&SendPrompt, w, cx)))
            })
        };
        row().flex_shrink_0().child(group.child(main))
    }
    /// Lower storey: where the agent works, then what answers.
    /// Where the thread works, then the model and the access. `room`: the whole
    /// line. Its texts are measured, so that nothing leaves it.
    pub fn strip_controls(
        &self,
        c: &Chat,
        room: f32,
        compact: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let git = c.facts.repository;
        let path = c.path.display().to_string();
        let place = if git && !c.facts.branch.is_empty() {
            c.facts.branch.clone()
        } else {
            navigation::project(&c.path)
        };
        let wide = |t: &str| pill::measure(t, 12.5, FontWeight::NORMAL, w);
        // Padding, icon and gap of a button.
        const FRAME: f32 = 32.;
        let access = if compact {
            0.
        } else {
            wide(c.meta.access.label()) + 6.
        };
        let voice = if c.shared() {
            48. + if compact {
                0.
            } else {
                wide(&c.speaker().name).min(112.)
            }
        } else {
            0.
        };
        let left = room - FRAME * 2. - 8. - self.models_width(c, compact, w) - voice;
        let most = wide(&place).min(if compact { 110. } else { 220. }) + 1.;
        // The name of the place shrinks first, then the access is only an icon.
        let short = compact || left - access < most.min(92.);
        let room = (if short { left } else { left - access }).clamp(24., most.max(24.));
        row()
            .gap(px(4.))
            .child(
                row()
                    .id("composer-place")
                    .h(px(25.))
                    .px(px(6.))
                    .ml(px(-4.))
                    .gap(px(6.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(0xffffff0f)))
                    .child(ui::glyph(if git { "branch6" } else { "folder" }, 14., DIM))
                    .child(label(chrome::caption(place, room, 12.5, cx)).text_size(px(12.5)))
                    .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(path.clone())).into())
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if git {
                            s.show_branches(w, cx)
                        } else {
                            s.palette(w, cx)
                        }
                    })),
            )
            .when(c.shared(), |d| d.child(self.voice_button(c, compact, cx)))
            .child(div().flex_1())
            .child(self.models_button(c, compact, cx))
            .child(self.access_button(c, short, cx))
    }
}
#[cfg(test)]
mod tests {
    use super::{VISIBLE, initial_row, shifted};
    #[test]
    fn opens_with_the_current_option_in_view() {
        assert_eq!(initial_row(0, 0), 0);
        assert_eq!(initial_row(18, 23), 15);
        for count in 1..128 {
            for i in 0..count {
                let top = initial_row(i, count);
                assert!(top <= i && i < top + VISIBLE && top <= count.saturating_sub(VISIBLE));
            }
        }
    }
    #[test]
    fn menu_navigation() {
        assert_eq!(shifted(0, 0, 1), 0);
        assert_eq!(shifted(0, 3, -1), 2);
        assert_eq!(shifted(2, 3, 1), 0);
    }
}
