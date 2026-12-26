//! Native window chrome, independent of the lifetime of ACP conversations.
use super::*;
use std::collections::HashSet;

/// Only the empty part of the title strip initiates a drag. GPUI 0.2
/// implements start_window_move on Linux, but not on macOS.
#[cfg(target_os = "macos")]
pub fn drag_area() -> Div {
    div()
        .h_full()
        .flex_1()
        .on_mouse_down(MouseButton::Left, |e, w, _| {
            if e.click_count == 2 {
                w.titlebar_double_click();
                return;
            }
            if let Some(main) = objc2::MainThreadMarker::new()
                && let Some(event) =
                    objc2_app_kit::NSApplication::sharedApplication(main).currentEvent()
                && event.r#type() == objc2_app_kit::NSEventType::LeftMouseDown
                && let Some(window) = event.window(main)
            {
                window.performWindowDragWithEvent(&event)
            }
        })
}
/// Windows moves, enlarges and snaps the window itself, but only with a press that
/// nothing in the page took. The page takes the focus wherever it is pressed: each
/// area left to Windows has to hide it.
#[cfg(windows)]
pub fn drag_area() -> Div {
    div()
        .h_full()
        .flex_1()
        .occlude()
        .window_control_area(WindowControlArea::Drag)
}
/// The top edge resizes the window. The other three are outside of the page, and
/// macOS has its own.
pub fn edge(w: &Window) -> Option<Div> {
    (sys::WINDOWS && !w.is_maximized()).then(|| {
        div()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(4.))
            .occlude()
    })
}
/// Room taken by the buttons below.
pub const CONTROLS: f32 = if sys::WINDOWS { 3. * 46. } else { 0. };
/// Minimize, maximize and close. macOS draws its own, on the left.
#[cfg(target_os = "macos")]
pub fn controls(_: &Window) -> Option<Div> {
    None
}
#[cfg(windows)]
pub fn controls(w: &Window) -> Option<Div> {
    use WindowControlArea::{Close, Max, Min};
    let restore = w.is_maximized();
    let all = [
        ("window-min", Min, "\u{e921}"),
        (
            "window-max",
            Max,
            if restore { "\u{e923}" } else { "\u{e922}" },
        ),
        ("window-close", Close, "\u{e8bb}"),
    ];
    let buttons = all.into_iter().map(|(id, area, mark)| {
        row()
            .id(id)
            .w(px(46.))
            .h_full()
            .justify_center()
            .font_family("Segoe MDL2 Assets")
            .text_size(px(10.))
            .text_color(rgb(TEXT))
            .hover(move |d| {
                d.bg(if matches!(area, Close) {
                    rgb(0xc42b1c)
                } else {
                    rgba(0xffffff17)
                })
            })
            .occlude()
            .window_control_area(area)
            .child(mark)
    });
    Some(row().h_full().flex_shrink_0().children(buttons))
}
/// GPUI's flex children can be measured with an unbounded line width.
/// Reserve the icon and the close target before shaping the caption.
pub fn caption(title: String, room: f32, size: f32, cx: &App) -> SharedString {
    cx.text_system()
        .line_wrapper(font(".SystemUIFont"), px(size))
        .truncate_line(title.into(), px(room.max(18.)), "…", &mut vec![])
}
pub const STRIP: f32 = 46.;
pub const HEIGHT: f32 = 48.;
pub fn valid_tabs(
    tabs: Vec<usize>,
    current: usize,
    len: usize,
    allowed: impl Fn(usize) -> bool,
) -> Vec<usize> {
    let mut seen = HashSet::new();
    tabs.into_iter()
        .chain([current])
        .filter(|i| *i < len && allowed(*i) && seen.insert(*i))
        .collect()
}
// Chats are append-only and their indices survive workspace snapshots. Store only
// the view and its slot, never a second copy of the draft, transcript or agent.
const CLOSED_LIMIT: usize = 20;
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
struct ClosedTab {
    index: usize,
    slot: usize,
}
#[derive(Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct ClosedTabs(Vec<ClosedTab>);

impl ClosedTabs {
    pub fn validated(self, open: &[usize], allowed: impl Fn(usize) -> bool) -> Self {
        let mut seen: HashSet<_> = open.iter().copied().collect();
        let mut valid: Vec<_> = self
            .0
            .into_iter()
            .rev()
            .filter(|t| allowed(t.index) && seen.insert(t.index))
            .take(CLOSED_LIMIT)
            .collect();
        valid.reverse();
        Self(valid)
    }
    pub fn renumber(&mut self, place: impl Fn(usize) -> Option<usize>) {
        self.0.retain_mut(|t| {
            let to = place(t.index);
            t.index = to.unwrap_or(t.index);
            to.is_some()
        });
    }
    pub fn last(&self) -> Option<usize> {
        self.0.last().map(|t| t.index)
    }
    pub fn forget(&mut self, index: usize) {
        self.0.retain(|t| t.index != index);
    }
    fn hide(&mut self, open: &mut Vec<usize>, index: usize) -> Option<usize> {
        let slot = open.iter().position(|&i| i == index)?;
        open.remove(slot);
        self.forget(index);
        if self.0.len() == CLOSED_LIMIT {
            self.0.remove(0);
        }
        self.0.push(ClosedTab { index, slot });
        Some(slot)
    }
    fn reopen(&mut self, open: &mut Vec<usize>) -> Option<usize> {
        let tab = self.0.pop()?;
        open.insert(tab.slot.min(open.len()), tab.index);
        Some(tab.index)
    }
}

fn portion(len: usize, selected: Option<usize>, room: f32) -> std::ops::Range<usize> {
    let n = ((room / 118.).floor() as usize).max(1).min(len);
    let end = selected.map_or(len, |q| (q + 1).max(n).min(len));
    end - n..end
}
pub fn small(w: &Window) -> bool {
    w.viewport_size().width < px(960.) || w.viewport_size().height < px(675.)
}
pub fn rail_width(w: &Window) -> f32 {
    if small(w) { 43. } else { STRIP }
}
#[derive(Copy, Clone)]
struct DragTab(usize);
struct Lift(SharedString, f32);
impl Render for Lift {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .rounded_full()
            .bg(rgb(0x363638))
            .shadow_md()
            .h(px(31.))
            .px_3()
            .w(px(self.1))
            .child(label(self.0.clone()).text_color(rgb(TEXT)).truncate())
    }
}
fn icon(id: &'static str, tip: &'static str, selected: bool) -> Stateful<Div> {
    row()
        .id(id)
        .group(lunicons::GROUP)
        .size(px(35.))
        .justify_center()
        .flex_shrink_0()
        .cursor_pointer()
        .rounded(px(10.))
        .child(motion::surface(10., 0x272729, selected.then_some(0x313133)))
        .child(lunicons::control(
            id,
            18.,
            if selected { ICE } else { look::SOFT },
            false,
        ))
        .tooltip(move |_, cx| cx.new(|_| ui::Tip(tip)).into())
}
impl Desk {
    // Closing a tab hides a view. No archiving, discarding drafts, waking
    // background sessions or implicit cancellation of a running job.
    pub fn hide_tab(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(cx) {
            return;
        }
        if self.solo && self.tabs == [ix] {
            self.leave(w, cx);
            return;
        }
        let Some(n) = self.closed_tabs.hide(&mut self.tabs, ix) else {
            return;
        };
        if self.index == ix {
            let next = self
                .tabs
                .get(n.min(self.tabs.len().saturating_sub(1)))
                .copied();
            if let Some(i) = next.filter(|&j| !self.chats[j].dormant) {
                self.activate(i, w, cx)
            } else {
                self.home(w, cx)
            }
        }
        cx.notify()
    }
    pub fn reopen_tab(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(cx) {
            return;
        }
        let Some(index) = self.closed_tabs.reopen(&mut self.tabs) else {
            return;
        };
        self.close_overlay(w, cx);
        self.reveal_tab(index, w, cx);
    }

    /// Room kept on the left: a detached thread has no rail.
    pub fn rail_room(&self, w: &Window) -> f32 {
        if self.solo { 0. } else { rail_width(w) }
    }
    pub fn strip(&self, rail: f32, cx: &mut Context<Self>) -> Div {
        let current = self.chats.get(self.index).filter(|c| !c.dormant);
        let waiting = self.chats.iter().any(|c| c.run.permission.is_some());
        let busy = self.chats.iter().any(|c| c.run.start.is_some());
        col()
            .w(px(rail))
            .h_full()
            .items_center()
            .pt(px(6.))
            .pb(px(10.))
            .gap(px(5.))
            .flex_shrink_0()
            .child(
                icon("home", "Accueil", self.index == usize::MAX)
                    .on_click(cx.listener(|s, _, w, cx| s.home(w, cx))),
            )
            .child(
                icon("search", "Rechercher  ⌘ F", false)
                    .on_click(cx.listener(|s, _, w, cx| s.find_chats(false, w, cx))),
            )
            .child(
                icon("pin", "Favoris", false)
                    .on_click(cx.listener(|s, _, w, cx| s.find_chats(true, w, cx))),
            )
            .child(div().w(px(20.)).my_1().h(px(1.)).bg(rgba(0xffffff16)))
            .child(
                icon("layers", "Mission Control  ⇧ ⌘ M", self.in_control())
                    .relative()
                    .when(waiting || busy, |d| {
                        d.child(
                            div()
                                .absolute()
                                .right_0()
                                .top_0()
                                .size(px(6.))
                                .rounded_full()
                                .bg(rgb(if waiting { 0xffbf89 } else { ICE })),
                        )
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.missions(w, cx))),
            )
            .child(div().flex_1())
            .children(self.quota_dials(cx))
            .when(
                !motion::reduce() && current.is_none_or(|c| !c.browsing && c.log.is_empty()),
                |d| {
                    let button = if self.field_paused {
                        icon("play", "Animer le fond ASCII  ⇧ ⌘ P", false)
                    } else {
                        icon("pause", "Mettre le fond ASCII en pause  ⇧ ⌘ P", false)
                    };
                    d.child(button.on_click(cx.listener(|s, _, _, cx| {
                        s.field_paused = !s.field_paused;
                        cx.notify()
                    })))
                },
            )
            .when(!self.sidebar, |d| d.children(self.update_icon(cx)))
            .child(
                icon("adjust", "Réglages  ⌘ ,", false)
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_settings(w, cx))),
            )
    }
    pub fn title_strip(
        &self,
        m: look::Page,
        open: bool,
        width: f32,
        controls: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let current = self.chats.get(self.index).filter(|c| !c.dormant);
        let offset = m.x.max(190.);
        let mut lead = row()
            .w(px(offset))
            .pl(px(if sys::WINDOWS { 10. } else { 87. }))
            .flex_shrink_0()
            .when(!self.solo, |d| {
                d.child(
                    ui::tinted_action("sidebar", "Projets  ⌘ B", if open { TEXT } else { DIM })
                        .on_click(cx.listener(|s, _, w, cx| s.toggle_nav(w, cx))),
                )
            });
        if self.route.available(true) || self.route.available(false) {
            for back in [true, false] {
                lead = lead.child(
                    ui::tinted_action(
                        if back { "back" } else { "right" },
                        if back {
                            "Précédent  ⌘ ["
                        } else {
                            "Suivant  ⌘ ]"
                        },
                        look::SOFT,
                    )
                    .opacity(if self.route.available(back) { 1. } else { 0.3 })
                    .on_click(cx.listener(move |s, _, w, cx| s.travel(back, w, cx))),
                )
            }
        }
        let mut bar = row()
            .id("title-strip")
            .h(px(m.top))
            .flex_shrink_0()
            .when(!sys::WINDOWS, |d| d.pr(px(12.)))
            .child(lead.child(drag_area()));
        let tools = if current.is_some() { 198. } else { 112. };
        let room = (width - offset - tools - CONTROLS).max(100.);
        let range = portion(
            self.tabs.len(),
            self.tabs.iter().position(|&i| i == self.index),
            room,
        );
        let stride = (room / range.len().max(1) as f32).min(172.).floor();
        let tab_w = stride - 4.;
        for &i in &self.tabs[range] {
            let c = &self.chats[i];
            let selected = i == self.index;
            let group = SharedString::from(format!("top-{i}"));
            let full = c.title();
            let hint = format!(
                "{} · {}{}",
                navigation::project(&c.path),
                full,
                if c.dormant { " · En veille" } else { "" }
            );
            let status = if c.run.permission.is_some() {
                Some(0xffbf89)
            } else if c.run.start.is_some() || c.unread {
                Some(ICE)
            } else {
                None
            };
            let pt = if tab_w < 132. { 12. } else { 12.65 };
            let title = caption(
                full,
                tab_w - if status.is_some() { 54. } else { 41. },
                pt,
                cx,
            );
            let drag_title = title.clone();
            let tab = row()
                .relative()
                .id(("strip", i))
                .group(group.clone())
                .h(px(31.))
                .w(px(tab_w))
                .mr(px(4.))
                .pr(px(5.))
                .rounded_full()
                .flex_shrink_0()
                .when(selected && m.native, |d| d.child(glass::anchor()))
                .when(selected && !m.native, |d| d.bg(rgb(0x39393b)))
                .when(!selected, |d| d.hover(|h| h.bg(rgba(0xffffff0e))))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                        s.context(i, true, e.position, w, cx)
                    }),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                        if sys::context_click(&e.modifiers) {
                            s.context(i, true, e.position, w, cx)
                        }
                    }),
                )
                .drag_over::<DragTab>(move |d, drag, _, _| {
                    if drag.0 != i {
                        d.bg(rgba(0xffffff1f))
                    } else {
                        d
                    }
                })
                .on_drop(cx.listener(move |s, drag: &DragTab, _, cx| {
                    if !s.composing(cx) && s.overlay.is_none() {
                        switching::reorder(&mut s.tabs, drag.0, i);
                        cx.notify()
                    }
                }))
                .child(
                    row()
                        .id(("tab-name", i))
                        .h_full()
                        .flex_1()
                        .min_w_0()
                        .pl(px(12.))
                        .pr_1()
                        .gap(px(6.))
                        .justify_center()
                        .cursor_pointer()
                        .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(hint.clone())).into())
                        .when_some(status, |d, ink| {
                            d.child(
                                div()
                                    .size(px(6.))
                                    .rounded_full()
                                    .bg(rgb(ink))
                                    .flex_shrink_0(),
                            )
                        })
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(pt))
                                .text_color(rgb(if selected { TEXT } else { look::SOFT }))
                                .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
                                .truncate()
                                .child(title),
                        )
                        .on_drag(DragTab(i), move |_, _, _, cx| {
                            cx.new(|_| Lift(drag_title.clone(), tab_w))
                        })
                        .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                            if !sys::context_click(&e.modifiers()) && !s.composing(cx) {
                                s.activate(i, w, cx)
                            }
                        })),
                )
                .child(
                    ui::action("close", "Fermer l’onglet")
                        .id(("tab-close", i))
                        .size(px(19.))
                        .opacity(if selected { 0.8 } else { 0. })
                        .group_hover(group, |d| d.opacity(1.))
                        .on_click(cx.listener(move |s, _, w, cx| s.hide_tab(i, w, cx))),
                );
            bar = bar.child(tab);
        }
        bar = bar
            .child(
                ui::tinted_action("plus", "Nouveau fil  ⌘ N", look::SOFT)
                    .id("new-tab")
                    .on_click(cx.listener(|s, _, w, cx| s.new_chat(&NewChat, w, cx))),
            )
            .child(drag_area())
            .child(
                ui::tinted_action("command-key", "Commandes  ⌘ K", look::SOFT)
                    .on_click(cx.listener(|s, _, w, cx| s.palette(w, cx))),
            );
        if let Some(c) = current {
            bar = bar
                .when(c.inspecting() || c.inspectable(), |d| {
                    d.child(
                        ui::tinted_action(
                            "split",
                            if c.inspecting() {
                                "Retour au fil  ⌘ J"
                            } else {
                                "Inspecter  ⌘ J"
                            },
                            if c.inspecting() { ICE } else { look::SOFT },
                        )
                        .on_click(cx.listener(|s, _, w, cx| s.toggle_peek(w, cx))),
                    )
                })
                .child(
                    row()
                        .id("details-toggle")
                        .size(px(32.))
                        .justify_center()
                        .rounded_lg()
                        .cursor_pointer()
                        .hover(|d| d.bg(rgba(0xffffff12)))
                        .child(ui::ring(c.draft.usage))
                        .tooltip(|_, cx| cx.new(|_| ui::Tip("Projet et contexte")).into())
                        .on_click(cx.listener(|s, _, _, cx| {
                            let show = !s.card_shown.get();
                            (s.details, s.details_over) = (show, show);
                            cx.notify()
                        })),
                )
                .child(
                    ui::tinted_action(
                        "history",
                        "Historique du projet  ⇧ ⌘ H",
                        if c.browsing { ICE } else { look::SOFT },
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.show_history(w, cx))),
                )
                .child(
                    ui::tinted_action(
                        "dock",
                        "Fichiers, Git et Kernel  ⇧ ⌘ B",
                        if c.show_dock && !c.browsing {
                            ICE
                        } else {
                            look::SOFT
                        },
                    )
                    .on_click(cx.listener(|s, _, w, cx| {
                        if let Some(c) = s.chats.get_mut(s.index) {
                            c.browsing = false;
                        }
                        s.toggle_dock(w, cx)
                    })),
                );
        }
        bar.children(controls)
    }
}
#[cfg(test)]
mod tests {
    use super::{CLOSED_LIMIT, ClosedTab, ClosedTabs, portion, valid_tabs};
    #[test]
    fn closing_and_reopening_restores_positions_not_creation_order() {
        let mut closed = ClosedTabs::default();
        let mut tabs = vec![2, 0, 3, 1];
        assert_eq!(closed.hide(&mut tabs, 0), Some(1));
        assert_eq!(closed.hide(&mut tabs, 0), None);
        assert_eq!(closed.hide(&mut tabs, 3), Some(1));
        assert_eq!(closed.hide(&mut tabs, 2), Some(0));
        assert_eq!(closed.last(), Some(2));
        assert_eq!(closed.reopen(&mut tabs), Some(2));
        assert_eq!(closed.reopen(&mut tabs), Some(3));
        assert_eq!(closed.reopen(&mut tabs), Some(0));
        assert_eq!(closed.reopen(&mut tabs), None);
        assert_eq!(tabs, [2, 0, 3, 1]);
    }
    #[test]
    fn sidebar_or_archive_consumes_only_the_corresponding_item() {
        let mut closed = ClosedTabs::default();
        let mut tabs = vec![2, 3, 1, 0];
        closed.hide(&mut tabs, 0);
        closed.hide(&mut tabs, 2);
        closed.forget(2);
        tabs.push(2);
        closed.hide(&mut tabs, 3);
        closed.forget(3);
        assert_eq!(closed.reopen(&mut tabs), Some(0));
        assert_eq!(tabs, [1, 2, 0]);
        assert_eq!(closed.last(), None);
    }
    #[test]
    fn restored_history_ignores_open_archived_out_of_range_and_duplicate_tabs() {
        let mut tabs = vec![4, 0];
        let mut closed = ClosedTabs(vec![
            ClosedTab { index: 1, slot: 0 },
            ClosedTab { index: 2, slot: 1 },
            ClosedTab {
                index: 1,
                slot: usize::MAX,
            },
            ClosedTab { index: 3, slot: 1 },
            ClosedTab { index: 0, slot: 1 },
            ClosedTab { index: 4, slot: 1 },
            ClosedTab {
                index: usize::MAX,
                slot: 0,
            },
        ])
        .validated(&tabs, |i| i < 5 && i != 3);
        assert_eq!(closed.reopen(&mut tabs), Some(1));
        assert_eq!(closed.reopen(&mut tabs), Some(2));
        assert_eq!(closed.reopen(&mut tabs), None);
        assert_eq!(tabs, [4, 2, 0, 1]);
    }
    #[test]
    fn only_the_last_twenty_closures_survive_restart() {
        let mut closed = ClosedTabs::default();
        let mut tabs = (0..CLOSED_LIMIT + 3).collect::<Vec<_>>();
        for i in 0..CLOSED_LIMIT + 3 {
            closed.hide(&mut tabs, i);
        }
        assert_eq!(closed.0.len(), CLOSED_LIMIT);
        let raw = serde_json::to_vec(&closed).unwrap();
        let mut restored: ClosedTabs = serde_json::from_slice(&raw).unwrap();
        while restored.reopen(&mut tabs).is_some() {}
        assert_eq!(tabs, (3..CLOSED_LIMIT + 3).collect::<Vec<_>>());
    }
    #[test]
    fn validate_restored_tabs() {
        assert_eq!(
            valid_tabs(vec![2, 4, 0, 1, 1, usize::MAX], 3, 4, |i| i != 0),
            [2, 1, 3]
        );
        assert!(valid_tabs(vec![], usize::MAX, 0, |_| true).is_empty());
    }
    #[test]
    fn narrow_windows_keep_selection() {
        for n in 1..60 {
            for i in 0..n {
                for width in [130., 250., 800., 1800.] {
                    let r = portion(n, Some(i), width);
                    assert!(r.contains(&i) && r.end <= n);
                }
            }
        }
    }
}
