//! Workspace conversation picker. Only an explicit resume can wake a sleeping agent.
use super::*;
use crate::search::{self, Batch, Found, Passage, Results, Source};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub(super) struct Panel {
    pub(super) results: Results,
    favorites: bool,
    pub(super) busy: bool,
    invalid: bool,
}

fn matches_scope(chat: &Chat, favorites: bool) -> bool {
    !chat.meta.archived && (!favorites || chat.meta.pinned)
}

fn styled(p: &Passage) -> StyledText {
    StyledText::new(p.text.clone()).with_highlights(p.spans.iter().cloned().map(|range| {
        (
            range,
            HighlightStyle {
                color: Some(rgb(0xbdeeff).into()),
                background_color: Some(rgb(0x285065).into()),
                font_weight: Some(FontWeight::MEDIUM),
                ..Default::default()
            },
        )
    }))
}

pub(super) fn sleeping_match(p: &Passage) -> Div {
    col()
        .max_w(relative(0.82))
        .px_3()
        .py_2()
        .rounded_lg()
        .gap_1()
        .bg(motion::glass(0x1d242acc))
        .child(label(format!("{}  ·  Extrait", p.author.label())).text_color(rgb(ICE)))
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(rgb(0xd0d5da))
                .child(styled(p)),
        )
}

impl Desk {
    pub fn find_chats(&mut self, favorites: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .overlay
            .as_ref()
            .is_some_and(|p| matches!(p.kind, Kind::Finder))
        {
            if self
                .overlay
                .as_ref()
                .is_some_and(|p| p.finder.favorites != favorites)
            {
                self.finder_filter(favorites, w, cx);
            } else if let Some(p) = &self.overlay {
                w.focus(&p.input.focus_handle(cx));
            }
            return;
        }
        self.close_overlay(w, cx);
        self.open_overlay(Kind::Finder, w, cx);
        self.finder_filter(favorites, w, cx);
    }
    fn finder_filter(&mut self, favorites: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self
            .overlay
            .as_mut()
            .filter(|p| matches!(p.kind, Kind::Finder))
        else {
            return;
        };
        if p.finder.favorites != favorites {
            p.finder.results = Results::default();
        }
        p.finder.favorites = favorites;
        w.focus(&p.input.focus_handle(cx));
        self.search_threads(cx);
        cx.notify();
    }
    pub fn toggle_favorite(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match &self.overlay {
            Some(p) if matches!(p.kind, Kind::Finder) => {
                if let Some(found) = p.finder.results.rows.get(p.selected) {
                    self.pin_found(found.index, w, cx);
                }
            }
            None
            | Some(Overlay {
                kind: Kind::Search, ..
            }) => {
                if let Some(chat) = self.chats.get_mut(self.index).filter(|c| !c.meta.archived) {
                    chat.meta.pinned = !chat.meta.pinned;
                    cx.notify();
                }
            }
            _ => {}
        }
    }
    fn pin_found(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self
            .overlay
            .as_mut()
            .filter(|p| matches!(p.kind, Kind::Finder))
        else {
            return;
        };
        if p.finder.busy || p.input.read(cx).composing() || p.input.read(cx).content != p.query {
            return;
        }
        let list = &mut p.finder.results.rows;
        let Some(pos) = list.iter().position(|f| f.index == index) else {
            return;
        };
        let chat = &mut self.chats[index];
        chat.meta.pinned = !chat.meta.pinned;
        w.focus(&p.input.focus_handle(cx));
        // Keep the user's place. Reorder favorites only when the picker is reopened.
        if p.finder.favorites && !chat.meta.pinned {
            list.remove(pos);
            let next = if pos < p.selected {
                p.selected - 1
            } else {
                p.selected
            };
            p.selected = next.min(list.len().saturating_sub(1));
            if !list.is_empty() {
                p.scroll.scroll_to_item(p.selected);
            }
            if p.finder.results.more {
                self.search_threads(cx);
            }
        }
        cx.notify();
    }
    pub(super) fn choose_found(&mut self, pos: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(pop) = self
            .overlay
            .as_ref()
            .filter(|p| matches!(p.kind, Kind::Finder))
        else {
            return;
        };
        if pop.finder.busy
            || pop.input.read(cx).composing()
            || pop.input.read(cx).content != pop.query
        {
            return;
        }
        let Some(found) = pop.finder.results.rows.get(pos) else {
            return;
        };
        let index = found.index;
        let Some(chat) = self
            .chats
            .get_mut(index)
            .filter(|c| matches_scope(c, pop.finder.favorites))
        else {
            return;
        };
        chat.search_passage = None;
        chat.located = None;
        if let Some(p) = &found.passage {
            if chat.dormant || chat.status == "Reprise…" {
                chat.search_passage = Some(p.clone());
            } else {
                chat.seek_passage(p);
            }
        }
        self.close_overlay(w, cx);
        self.reveal_tab(index, w, cx);
    }
    fn conversation_batch(&self, favorites: bool) -> Batch {
        let mut batch = Batch::default();
        for (index, c) in self
            .chats
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, c)| matches_scope(c, favorites))
        {
            let mut source = Source::new(index, c.title(), project(&c.path), c.meta.pinned);
            if !c.shared() && (c.dormant || c.status == "Reprise…") {
                source.needs_file = c.meta.has_messages;
                if let Some(path) = &c.meta.file {
                    source.saved = Some(search::Saved {
                        path: path.clone(),
                        id: c.saved_id.clone(),
                        project: c.path.clone(),
                    });
                }
            }
            batch.push(source, &c.log);
        }
        batch
    }
    pub(super) fn search_threads(&mut self, cx: &mut Context<Self>) {
        let Some(pop) = self
            .overlay
            .as_mut()
            .filter(|p| matches!(p.kind, Kind::Finder))
        else {
            return;
        };
        pop.cancel.store(true, Ordering::Relaxed);
        pop.cancel = Arc::new(AtomicBool::new(false));
        pop.scroll = ScrollHandle::new();
        pop.selected = 0;
        let favorites = pop.finder.favorites;
        let panel = &mut pop.finder;
        panel.busy = false;
        let query = pop.query.trim();
        panel.invalid = query.len() > 512 || query.split_whitespace().count() > 24;
        if panel.invalid || query.is_empty() {
            panel.results = Results::default();
        }
        if panel.invalid {
            return;
        }
        if query.is_empty() {
            // No disk access and no transcript snapshot on entry.
            let mut ids: Vec<_> = self
                .chats
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, c)| matches_scope(c, favorites))
                .map(|(i, _)| i)
                .collect();
            ids.sort_by_key(|&i| !self.chats[i].meta.pinned);
            panel.results.more = ids.len() > search::LIMIT;
            panel.results.rows = ids
                .into_iter()
                .take(search::LIMIT)
                .map(|index| Found {
                    index,
                    passage: None,
                })
                .collect();
            return;
        }
        // Keep the list geometry during debounce; neither selection nor pin
        // actions may act on the old items while the new query is pending.
        panel.busy = true;
        let q = query.to_owned();
        let cancel = Arc::clone(&pop.cancel);
        let bg = cx.background_executor().clone();
        cx.spawn(async move |desk, cx| {
            bg.timer(Duration::from_millis(100)).await;
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let Ok(batch) = desk.update(cx, |s, _| s.conversation_batch(favorites)) else {
                return;
            };
            let token = cancel.clone();
            let result = bg
                .spawn(async move { search::run(batch, &q, &token) })
                .await;
            let _ = desk.update(cx, |s, cx| {
                if let Some(pop) = s
                    .overlay
                    .as_mut()
                    .filter(|p| Arc::ptr_eq(&p.cancel, &cancel))
                {
                    pop.finder.busy = false;
                    pop.finder.results = result;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn finder_layer(&self, pop: &Overlay, w: &Window, cx: &mut Context<Self>) -> Div {
        let compact = f32::from(w.viewport_size().height) < 690.;
        let panel = &pop.finder;
        let query = !pop.query.trim().is_empty();
        let hits = &panel.results;
        let mut header = row()
            .h(px(47.))
            .gap_3()
            .px_3()
            .flex_shrink_0()
            .child(ui::glyph("search", 19., 0xb5c1ce))
            .child(div().flex_1().min_w_0().child(pop.input.clone()));
        if !pop.query.is_empty() {
            header = header.child(
                ui::action("close", "Effacer la recherche")
                    .id("clear-finder")
                    .size(px(23.))
                    .on_click(cx.listener(|s, _, w, cx| {
                        if let Some(p) = &s.overlay {
                            let input = p.input.clone();
                            input.update(cx, |v, cx| v.clear(cx));
                            w.focus(&input.focus_handle(cx));
                        }
                    })),
            );
        }
        header = header.child(ui::keycap("Échap"));
        let available = self.chats.iter().filter(|c| !c.meta.archived).count();
        let pinned = self.chats.iter().filter(|c| matches_scope(c, true)).count();
        let mut filters = row()
            .h(px(43.))
            .gap_1()
            .px_2()
            .flex_shrink_0()
            .border_t_1()
            .border_color(rgba(0xffffff0e));
        for (star, key, title, n) in [
            (false, "thread", "Toutes", available),
            (true, "pin", "Favoris", pinned),
        ] {
            let active = panel.favorites == star;
            filters = filters.child(
                row()
                    .id(("finder-filter", usize::from(star)))
                    .group(lunicons::GROUP)
                    .cursor_pointer()
                    .gap_2()
                    .px_2()
                    .rounded_md()
                    .h(px(27.))
                    .child(motion::surface(7., 0x2a2a2e, active.then_some(0x29343b)))
                    .child(lunicons::control(key, 14., DIM, active))
                    .child(
                        label(title)
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(if active { 0xd7f0ff } else { 0xb3b4ba })),
                    )
                    .child(
                        label(n.to_string())
                            .text_size(px(11.))
                            .text_color(rgb(if active { ICE } else { DIM })),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.finder_filter(star, w, cx))),
            );
        }
        filters = filters
            .child(div().flex_1())
            .child(label("Tous les projets").pr_2().text_size(px(12.)));
        let row_height = if compact { 54. } else { 60. };
        let mut body = col()
            .id("found-conversations")
            .when(panel.busy && !hits.rows.is_empty(), |d| d.opacity(0.65))
            .track_scroll(&pop.scroll)
            .overflow_y_scroll()
            .min_h_0()
            .mx(px(7.))
            .max_h(px(row_height * if compact { 5. } else { 7. }));
        for (pos, hit) in hits.rows.iter().enumerate() {
            let i = hit.index;
            let c = &self.chats[i];
            let active = pos == pop.selected;
            let pin = c.meta.pinned;
            let title = c.title();
            let tip = format!("{} · {}", short_path(&c.path), title);
            let folder = project(&c.path);
            let mut room = if folder.chars().count() <= 12 {
                395.
            } else {
                335.
            };
            let sleeping = c.dormant && hit.passage.is_some();
            if sleeping {
                room -= 56.;
            }
            let title = chrome::caption(title, room, 14.5, cx);
            let mut first = row().gap_2().min_w_0().child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(14.))
                    .line_height(px(19.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(if active { 0xe4f6ff } else { TEXT }))
                    .child(title),
            );
            if sleeping {
                first = first.child(
                    label("En veille   ·")
                        .text_size(px(11.))
                        .text_color(rgb(0x9caab1)),
                );
            }
            first = first.child(
                label(chrome::caption(folder, 144., 12., cx))
                    .flex_shrink_0()
                    .text_color(rgb(if active { 0xb4ccd6 } else { DIM })),
            );
            let mut second = row()
                .gap_2()
                .min_w_0()
                .text_size(px(12.5))
                .line_height(px(18.))
                .text_color(rgb(if active { 0xc3cdd5 } else { 0xa4a5ab }));
            second = if let Some(passage) = &hit.passage {
                second
                    .child(
                        label(passage.author.label())
                            .text_color(rgb(if active { 0x9ec6d5 } else { DIM }))
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .h(px(2.))
                            .w(px(2.))
                            .bg(rgb(DIM))
                            .rounded_full()
                            .flex_shrink_0(),
                    )
                    .child(div().min_w_0().flex_1().truncate().child(styled(passage)))
            } else {
                let status = if c.run.permission.is_some() {
                    "Autorisation demandée"
                } else if i == self.index && !c.dormant {
                    "Conversation actuelle"
                } else if c.dormant && !c.editor.read(cx).content.is_empty() {
                    "En veille · brouillon"
                } else if self.tabs.contains(&i) && !c.dormant && c.status == "Prêt" {
                    "Onglet ouvert"
                } else {
                    c.status
                };
                second.child(div().truncate().min_w_0().flex_1().child(status))
            };
            let target = row()
                .id(("found-target", i))
                .group(lunicons::GROUP)
                .cursor_pointer()
                .flex_1()
                .min_w_0()
                .h_full()
                .gap_3()
                .pl_3()
                .pr_2()
                .child(if c.run.start.is_some() {
                    ui::orb().into_any_element()
                } else {
                    lunicons::control(if c.dormant { "clock" } else { "thread" }, 17., DIM, active)
                        .into_any_element()
                })
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(first)
                        .child(second),
                )
                .tooltip(move |_, cx| cx.new(|_| PathTip(tip.clone())).into())
                .on_click(cx.listener(move |s, _, w, cx| {
                    // The background search may have replaced the old mouse target.
                    if s.overlay
                        .as_ref()
                        .and_then(|p| p.finder.results.rows.get(pos))
                        .is_some_and(|h| h.index == i)
                    {
                        s.choose_found(pos, w, cx)
                    }
                }));
            body = body.child(
                row()
                    .id(("found-line", i))
                    .group("found-line-hover")
                    .relative()
                    .pr_2()
                    .w_full()
                    .h(px(row_height))
                    .flex_shrink_0()
                    .rounded_lg()
                    .child(motion::menu_cursor(active))
                    .on_mouse_move(cx.listener(move |s, _, _, cx| {
                        if let Some(p) = s.overlay.as_mut()
                            && !p.finder.busy
                            && p.selected != pos
                            && matches!(p.kind, Kind::Finder)
                        {
                            p.selected = pos;
                            cx.notify();
                        }
                    }))
                    .child(target)
                    .child(
                        ui::tinted_action(
                            "pin",
                            if pin {
                                "Retirer des favoris  ⌘ D"
                            } else {
                                "Ajouter aux favoris  ⌘ D"
                            },
                            if pin { ICE } else { DIM },
                        )
                        .id(("toggle-pin", i))
                        .size(px(27.))
                        .opacity(if pin || active { 1. } else { 0.25 })
                        .group_hover("found-line-hover", |d| d.opacity(1.))
                        .on_click(cx.listener(move |s, _, w, cx| s.pin_found(i, w, cx))),
                    ),
            );
        }
        if hits.rows.is_empty() {
            let (icon, title, sub) = if panel.invalid {
                (
                    "alert",
                    "Recherche trop longue",
                    "Essaie une expression plus courte, avec 24 mots au maximum.",
                )
            } else if panel.busy {
                (
                    "search",
                    "Recherche en cours…",
                    "Conversations de cet espace uniquement.",
                )
            } else if hits.partial {
                (
                    "alert",
                    "Aucun résultat dans les messages disponibles",
                    "Certaines sessions sont absentes, illisibles ou trop volumineuses.",
                )
            } else if panel.favorites && pinned == 0 {
                (
                    "pin",
                    "Aucun favori",
                    "Utilise ⌘ D dans une conversation pour l’ajouter ici.",
                )
            } else if available == 0 {
                (
                    "thread",
                    "Aucune conversation",
                    "Ouvre un projet avec ⌘ O pour commencer.",
                )
            } else if panel.favorites {
                (
                    "pin",
                    "Aucun résultat dans les favoris",
                    "Choisis « Toutes » pour élargir la recherche.",
                )
            } else {
                (
                    "search",
                    "Aucun résultat",
                    "Essaie d’autres mots du message, du projet ou du titre.",
                )
            };
            body = body.child(
                col()
                    .w_full()
                    .h(px(147.))
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(ui::glyph(icon, 23., ICE))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(title),
                    )
                    .child(label(shortcuts::hint(sub)).text_size(px(13.))),
            );
        }
        let n = hits.rows.len();
        let counts = if panel.busy {
            "Recherche locale…".into()
        } else if hits.partial {
            format!(
                "{n}{} · résultats partiels",
                if hits.more { "+" } else { "" }
            )
        } else if hits.more {
            format!("{n}+ · affine la recherche")
        } else if query {
            format!("{n} résultat{}", if n > 1 { "s" } else { "" })
        } else {
            "Conversations de cet espace".into()
        };
        let mut footer = row()
            .mt(px(7.))
            .border_t_1()
            .border_color(rgba(0xffffff10))
            .h(px(42.))
            .px_3()
            .gap_1()
            .flex_shrink_0()
            .child(label(counts).flex_1().min_w_0().truncate());
        if !panel.busy
            && let Some(hit) = hits.rows.get(pop.selected)
        {
            let c = &self.chats[hit.index];
            footer = footer
                .child(ui::keycap("⌘ D"))
                .child(
                    label(if c.meta.pinned {
                        "Retirer des favoris"
                    } else {
                        "Ajouter aux favoris"
                    })
                    .mr_2(),
                )
                .child(ui::keycap("↑"))
                .child(ui::keycap("↓"))
                .child(label("Naviguer").mr_2())
                .child(ui::keycap("↵"))
                .child(label(if c.dormant { "Aperçu" } else { "Ouvrir" }));
        }
        let contents = ui::popover()
            .w(px(636.))
            .child(header)
            .child(filters)
            .child(body)
            .child(footer);
        self.overlay_shell(pop, contents, w, cx)
    }
}
