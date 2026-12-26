//! Live editor buffers belong to their conversation, not to the current panel.
use super::*;
use std::path::Path;
type InputView = Entity<editor::TextInput>;
pub struct Doc {
    path: PathBuf,
    pub input: InputView,
    base: String,
    crlf: bool,
    saving: bool,
    error: Option<String>,
    styled: SharedString,
    /// Windows where taking the focus selects this file.
    windows: Vec<WindowId>,
}
fn decode(text: &str) -> Result<(String, bool), String> {
    let crlf = text.contains("\r\n");
    let clean = text.replace("\r\n", "\n");
    if clean.contains('\r') || crlf && text.split("\r\n").any(|s| s.contains('\n')) {
        return Err("Fins de lignes mixtes ou non prises en charge".into());
    }
    Ok((clean, crlf))
}
impl Doc {
    fn dirty(&self, cx: &App) -> bool {
        self.input.read(cx).content.as_ref() != self.base.as_str()
    }
    fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string()
    }
    fn encoded(&self, text: &str) -> String {
        if self.crlf {
            text.replace('\n', "\r\n")
        } else {
            text.to_string()
        }
    }
}
#[derive(Default)]
pub struct Book {
    deferred: Option<Layout>,
    other: Option<PathBuf>,
    vertical: bool,
    map: bool,
    primary_second: bool,
    pub docs: Vec<Doc>,
    pub active: Option<usize>,
    pub notice: Option<String>,
    pub loading: bool,
    pub generation: u64,
    scroll: ScrollHandle,
}
impl Book {
    pub fn current(&self) -> Option<&Doc> {
        self.docs.get(self.active?)
    }
    pub fn dirty(&self, cx: &App) -> bool {
        self.docs.iter().any(|d| d.dirty(cx) || d.saving)
    }
    pub fn protects(&self, p: &Path, cx: &App) -> bool {
        self.docs
            .iter()
            .any(|d| d.path == p && (d.dirty(cx) || d.saving))
    }
    pub fn restored(&mut self, p: &Path, value: &str, cx: &mut Context<Desk>) {
        self.cancel_open();
        for d in &mut self.docs {
            if d.path != p {
                continue;
            }
            if d.dirty(cx) || d.saving {
                d.error = Some("Le disque a changé · brouillon conservé.".into());
                continue;
            }
            if let Ok((text, crlf)) = decode(value) {
                d.base = text.clone();
                d.styled = text.clone().into();
                d.crlf = crlf;
                d.error = None;
                d.input.update(cx, |v, cx| v.reload_code(text, cx));
                syntax(&d.input, &d.path, cx)
            } else {
                d.error = Some("Version restaurée sur disque · recharge l’onglet.".into())
            }
        }
    }
    pub fn cancel_open(&mut self) {
        self.deferred = None;
        self.generation += 1;
        self.loading = false;
        self.notice = None
    }
}
fn syntax(e: &InputView, path: &Path, cx: &mut Context<Desk>) {
    let text = e.read(cx).content.clone();
    if text.len() > 32000 {
        return;
    }
    let lang = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let target = e.downgrade();
    let bg = cx.background_executor().clone();
    cx.spawn(async move |_, cx| {
        bg.timer(Duration::from_millis(100)).await;
        if !target
            .read_with(cx, |v, _| v.content == text)
            .unwrap_or(false)
        {
            return;
        }
        let src = text.to_string();
        let spans = bg
            .spawn(async move { markdown::highlight(&lang, &src) })
            .await;
        let _ = target.update(cx, |v, cx| {
            if v.content == text {
                v.syntax(spans, cx)
            }
        });
    })
    .detach()
}
impl Desk {
    pub fn open_code(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        self.open_at(path, 0, w, cx)
    }
    pub fn open_at(&mut self, path: PathBuf, line: usize, w: &mut Window, cx: &mut Context<Self>) {
        let idx = self.index;
        let c = &mut self.chats[idx];
        let root = c.path.clone();
        c.show_dock = true;
        c.dock.choosing = false;
        c.browsing = false;
        c.dock.zoom = false;
        c.dock.tab = dock::Tab::Files;
        c.dock.wide = true;
        let b = &mut c.dock.book;
        b.cancel_open();
        let generation = b.generation;
        if let Some(i) = b.docs.iter().position(|v| v.path == path) {
            b.select(i);
            b.docs[i].input.update(cx, |v, cx| v.jump_line(line, cx));
            w.focus(&b.docs[i].input.focus_handle(cx));
            cx.notify();
            return;
        }
        if b.docs.len() >= 12 {
            b.notice = Some("Ferme un onglet · 12 fichiers maximum".into());
            cx.notify();
            return;
        }
        b.loading = true;
        let p = path.clone();
        let job = cx
            .background_executor()
            .spawn(async move { disk::load(&root, &p).and_then(|s| decode(&s)) });
        cx.notify();
        cx.spawn_in(w, async move |desk, cx| {
            let data = job.await;
            let _ = desk.update_in(cx, |s, w, cx| {
                let c = &mut s.chats[idx];
                let b = &mut c.dock.book;
                if b.generation != generation {
                    return;
                }
                b.loading = false;
                cx.notify();
                let (base, crlf) = match data {
                    Ok(a) => a,
                    Err(e) => {
                        b.notice = Some(e);
                        return;
                    }
                };
                let input = watch(idx, &path, &base, w, cx);
                input.update(cx, |v, cx| v.jump_line(line, cx));
                if s.index == idx
                    && s.overlay.is_none()
                    && s.settings.is_none()
                    && c.show_dock
                    && !c.browsing
                    && c.dock.tab == dock::Tab::Files
                    && !c.dock.zoom
                    && !c
                        .dock
                        .terminal
                        .as_ref()
                        .is_some_and(|t| t.read(cx).focus.is_focused(w))
                {
                    w.focus(&input.focus_handle(cx))
                }
                b.active = Some(b.docs.len());
                b.scroll.scroll_to_item(b.docs.len());
                b.docs.push(Doc {
                    path,
                    input,
                    styled: base.clone().into(),
                    base,
                    crlf,
                    saving: false,
                    error: None,
                    windows: vec![w.window_handle().window_id()],
                });
            });
        })
        .detach()
    }
    pub fn reload_code(&mut self, cx: &mut Context<Self>) {
        let idx = self.index;
        let c = &mut self.chats[idx];
        let b = &mut c.dock.book;
        let Some(i) = b.active else { return };
        let doc = &b.docs[i];
        if doc.saving {
            return;
        }
        let e = doc.input.clone();
        let root = c.path.clone();
        let p = doc.path.clone();
        let baseline = doc.base.clone();
        let newline = doc.crlf;
        b.cancel_open();
        let generation = b.generation;
        let read = cx
            .background_executor()
            .spawn(async move { disk::load(&root, &p).and_then(|s| decode(&s)) });
        cx.spawn(async move |desk, cx| {
            let data = read.await;
            let _ = desk.update(cx, |s, cx| {
                let b = &mut s.chats[idx].dock.book;
                if b.generation != generation || b.active != Some(i) {
                    return;
                }
                let Some(d) = b.docs.get_mut(i) else { return };
                if d.input != e || d.saving || d.base != baseline || d.crlf != newline {
                    return;
                }
                match data {
                    Err(msg) => d.error = Some(msg),
                    Ok((text, crlf)) => {
                        if text == d.base && crlf == d.crlf {
                            d.error = None
                        } else if d.dirty(cx) {
                            d.error = Some(
                                "Le fichier a changé sur disque. Ton brouillon est conservé."
                                    .into(),
                            )
                        } else {
                            d.error = None;
                            d.base = text.clone();
                            d.crlf = crlf;
                            e.update(cx, |v, cx| v.reload_code(text, cx));
                        }
                    }
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub fn save_code(&mut self, cx: &mut Context<Self>) {
        if self.overlay.is_some() || self.chats.iter().any(|c| c.review.busy) {
            return;
        }
        let idx = self.index;
        let Some(c) = self.chats.get_mut(idx) else {
            return;
        };
        if c.browsing || !c.show_dock || c.dock.tab != dock::Tab::Files || c.dock.zoom {
            return;
        }
        let b = &mut c.dock.book;
        let Some(i) = b.active else { return };
        let doc = &mut b.docs[i];
        if doc.saving || !doc.dirty(cx) {
            return;
        }
        doc.saving = true;
        doc.error = None;
        let root = c.path.clone();
        let p = doc.path.clone();
        let e = doc.input.clone();
        let text = e.read(cx).content.to_string();
        let base = doc.encoded(&doc.base);
        let data = doc.encoded(&text);
        let result = cx
            .background_executor()
            .spawn(async move { disk::save(&root, &p, &base, &data) });
        cx.notify();
        cx.spawn(async move |desk, cx| {
            let result = result.await;
            let _ = desk.update(cx, |s, cx| {
                let c = &mut s.chats[idx];
                if let Some(d) = c.dock.book.docs.iter_mut().find(|d| d.input == e) {
                    d.saving = false;
                    match result {
                        Ok(()) => {
                            d.base = text;
                            c.refresh()
                        }
                        Err(msg) => d.error = Some(msg),
                    }
                    cx.notify()
                }
            });
        })
        .detach()
    }
    fn close_doc(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let idx = self.index;
        let c = &mut self.chats[idx];
        let b = &mut c.dock.book;
        let Some(d) = b.current() else { return };
        if d.saving {
            return;
        }
        let input = d.input.clone();
        let before = input.read(cx).content.clone();
        let confirm = if d.dirty(cx) {
            Some(w.prompt(
                PromptLevel::Warning,
                &format!("Fermer {} sans enregistrer ?", d.name()),
                Some("Les modifications locales de cet onglet seront perdues."),
                &[
                    PromptButton::cancel("Annuler"),
                    PromptButton::new("Abandonner"),
                ],
                cx,
            ))
        } else {
            None
        };
        cx.spawn_in(w, async move |desk, cx| {
            if let Some(answer) = confirm {
                if answer.await != Ok(1) {
                    return;
                }
            }
            let _ = desk.update_in(cx, |s, w, cx| {
                let c = &mut s.chats[idx];
                let b = &mut c.dock.book;
                if let Some(i) = b.active {
                    if b.docs[i].input != input
                        || input.read(cx).content != before
                        || b.docs[i].saving
                    {
                        return;
                    }
                    b.docs.remove(i);
                    b.other = None;
                    b.primary_second = false;
                    b.active = if b.docs.is_empty() {
                        None
                    } else {
                        Some(i.min(b.docs.len() - 1))
                    };
                    if b.active.is_none() {
                        c.reload()
                    }
                    if idx == s.index {
                        w.focus(&c.editor.focus_handle(cx))
                    }
                    cx.notify()
                }
            });
        })
        .detach()
    }
    pub fn closing_blocked(&self) -> bool {
        self.settings
            .as_ref()
            .is_some_and(preferences::Panel::editing)
            || self
                .chats
                .iter()
                .any(|c| c.review.busy || c.dock.book.docs.iter().any(|d| d.saving))
    }
    pub fn allow_quit(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.confirming || self.closing_blocked() {
            return false;
        }
        self.persist(cx, true);
        let failed = self.store.warning.is_some()
            && (!self.chats.is_empty() || !self.welcome.read(cx).content.is_empty());
        let dirty = self.chats.iter().any(|c| c.dock.book.dirty(cx));
        let running = self
            .chats
            .iter()
            .any(|c| c.run.start.is_some() || c.queue.automatic());
        let terminals = self.chats.iter().any(|c| {
            c.dock
                .terminal
                .as_ref()
                .is_some_and(|t| t.read(cx).running())
        });
        let files = self.chats.iter().any(|c| !c.draft.files.is_empty());
        let mut risks = Vec::new();
        if self.chats.iter().any(|c| c.review.annotated(cx)) {
            risks.push("Les commentaires non joints au brouillon seront perdus.")
        }
        if failed {
            risks.push("La sauvegarde locale est indisponible. Des brouillons et des messages en file pourraient être perdus.")
        }
        if dirty {
            risks.push("Les modifications non enregistrées des fichiers seront perdues.")
        }
        if running {
            risks.push("Les tours en cours seront interrompus. Vérifie leur résultat avant de les relancer.")
        }
        if terminals {
            risks.push("Les terminaux ouverts seront fermés. Vérifie les commandes en cours.")
        }
        if files {
            risks.push("Les pièces jointes non envoyées ne sont pas sauvegardées.")
        }
        if risks.is_empty() {
            return true;
        }
        for c in &mut self.chats {
            c.queue.pause()
        }
        self.confirming = true;
        let message = risks.join("\n\n");
        let answer = w.prompt(
            PromptLevel::Warning,
            "Quitter Unharnessed Perso ?",
            Some(&message),
            &[
                PromptButton::cancel("Revenir"),
                PromptButton::new("Quitter quand même"),
            ],
            cx,
        );
        cx.spawn(async move |desk, cx| {
            let result = answer.await;
            let _ = desk.update(cx, |s, cx| {
                s.confirming = false;
                if result != Ok(1) {
                    Self::update_later()
                }
                if result == Ok(1) && !s.closing_blocked() {
                    s.persist(cx, true);
                    if failed || s.store.warning.is_none() {
                        cx.quit()
                    }
                }
                cx.notify()
            });
        })
        .detach();
        false
    }
    pub fn file_page(&self, c: &Chat, width: f32, cx: &mut Context<Self>) -> Div {
        let b = &c.dock.book;
        let mut body = col().flex_1().min_h_0().gap_1();
        if !b.docs.is_empty() {
            let mut tabs = row()
                .id("docs")
                .flex_1()
                .min_w_0()
                .track_scroll(&b.scroll)
                .overflow_x_scroll()
                .gap_1();
            for (i, d) in b.docs.iter().enumerate() {
                let path = d.path.clone();
                let index = self.index;
                tabs = tabs.child(
                    row()
                        .id(("doc", i))
                        .on_drag(DragTab(index, path.clone()), |drag, _, _, cx| {
                            cx.new(|_| TabBadge(drag.1.display().to_string()))
                        })
                        .on_drop(cx.listener(move |s, t: &DragTab, _, cx| {
                            if t.0 == s.index && s.index == index {
                                s.chats[index].dock.book.reorder(&t.1, i);
                                cx.notify()
                            }
                        }))
                        .flex_shrink_0()
                        .px_2()
                        .h(px(28.))
                        .gap_1()
                        .rounded_md()
                        .cursor_pointer()
                        .group(lunicons::GROUP)
                        .child(motion::surface(
                            6.,
                            0x29323d,
                            (b.active == Some(i)).then_some(SELECT),
                        ))
                        .child(icons::path(&d.path, 14.))
                        .child(
                            label(d.name())
                                .max_w(px(130.))
                                .truncate()
                                .text_color(rgb(if b.active == Some(i) { ICE } else { 0xb3b3b8 })),
                        )
                        .when(d.dirty(cx), |d| {
                            d.child(label("●").text_color(rgb(0xecc087)))
                        })
                        .on_click(cx.listener(move |s, _, w, cx| s.open_code(path.clone(), w, cx))),
                )
            }
            body = body.child(
                row()
                    .id("doc-controls")
                    .gap_1()
                    .child(
                        ui::tinted_action(
                            "folder",
                            "Explorer le projet",
                            if b.active.is_none() { ICE } else { 0xbababe },
                        )
                        .on_click(cx.listener(|s, _, w, cx| {
                            let c = &mut s.chats[s.index];
                            c.dock.book.cancel_open();
                            c.dock.book.active = None;
                            c.reload();
                            w.focus(&c.editor.focus_handle(cx));
                            cx.notify()
                        })),
                    )
                    .child(tabs)
                    .when(b.active.is_some(), |d| {
                        d.child(
                            ui::action("close", "Fermer cet onglet")
                                .on_click(cx.listener(|s, _, w, cx| s.close_doc(w, cx))),
                        )
                    }),
            )
        }
        if let Some(e) = &b.notice {
            body = body.child(label(e.clone()).text_color(rgb(0xf1ba99)))
        }
        if b.loading {
            body = body.child(label("Ouverture…"))
        }
        let Some(d) = b.current() else {
            return body.child(self.tree(c, cx));
        };
        let val = d.input.read(cx);
        let position = val.position();
        let path = d.path.display().to_string();
        let dirty = d.dirty(cx);
        let name = path.clone();
        let content = val.content.clone();
        body = body.child(
            row()
                .gap_1()
                .child(
                    label(name.replace("/", "  ›  "))
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .child(ui::action("at", "Mentionner").px_2().on_click(cx.listener(
                    move |s, _, w, cx| {
                        let e = &s.chats[s.index].editor;
                        e.update(cx, |v, cx| {
                            v.replace_text_in_range(None, &format!("@{path} "), w, cx)
                        });
                        w.focus(&e.focus_handle(cx))
                    },
                )))
                .child(
                    ui::action("copy", "Copier le texte").on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(content.to_string()))
                    }),
                )
                .child(
                    ui::tinted_action(
                        "save6",
                        "Enregistrer  ⌘ S",
                        if dirty { ICE } else { 0x818188 },
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.save_code(cx))),
                ),
        );
        if let Some(msg) = &d.error {
            body = body.child(
                label(msg.clone())
                    .text_color(rgb(0xffbf93))
                    .bg(rgb(0x382d26))
                    .p_2()
                    .rounded_md(),
            )
        }
        let mut panes = div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_1()
            .when(!b.vertical || width < 575., |d| d.flex_col());
        let primary = code_pane(d, true, b.map && width >= 440., cx);
        if let Some(other) = b
            .docs
            .iter()
            .find(|o| Some(&o.path) == b.other.as_ref() && o.path != d.path)
        {
            let second = code_pane(other, false, b.map && width >= 440., cx);
            panes = if b.primary_second {
                panes.child(second).child(primary)
            } else {
                panes.child(primary).child(second)
            }
        } else {
            panes = panes.child(primary)
        }
        body.child(panes).child(
            row()
                .h(px(24.))
                .gap_2()
                .child(label(position).flex_1().truncate())
                .child(
                    ui::tinted_action(
                        "sidebar",
                        "Partager côte à côte",
                        if b.other.is_some() && b.vertical {
                            ICE
                        } else {
                            DIM
                        },
                    )
                    .size(px(23.))
                    .on_click(cx.listener(|s, _, _, cx| s.split_code(true, cx))),
                )
                .child(
                    ui::tinted_action(
                        "term",
                        "Partager haut / bas",
                        if b.other.is_some() && !b.vertical {
                            ICE
                        } else {
                            DIM
                        },
                    )
                    .size(px(23.))
                    .on_click(cx.listener(|s, _, _, cx| s.split_code(false, cx))),
                )
                .child(
                    ui::tinted_action("layers", "Minicarte", if b.map { ICE } else { DIM })
                        .size(px(23.))
                        .on_click(cx.listener(|s, _, _, cx| {
                            let b = &mut s.chats[s.index].dock.book;
                            b.map = !b.map;
                            cx.notify()
                        })),
                )
                .child(label(if d.crlf { "CRLF" } else { "LF" }))
                .child(
                    label(shortcuts::hint(if d.error.is_some() {
                        "À vérifier"
                    } else if d.saving {
                        "Écriture…"
                    } else if dirty {
                        "Modifié  ⌘ S"
                    } else {
                        "Enregistré"
                    }))
                    .text_color(rgb(if dirty || d.error.is_some() {
                        0xecc087
                    } else {
                        0x90dcb9
                    })),
                ),
        )
    }
}
#[cfg(test)]
#[::core::prelude::v1::test]
fn line_endings() {
    assert_eq!(decode("a\r\nb\r\n").unwrap(), ("a\nb\n".to_string(), true));
    assert!(decode("a\r\nb\n").is_err());
}

#[derive(Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Layout {
    paths: Vec<PathBuf>,
    active: Option<PathBuf>,
    other: Option<PathBuf>,
    vertical: bool,
    map: bool,
    wide: bool,
    width: Option<f32>,
}
impl Book {
    pub fn layout(&self, wide: bool, width: Option<f32>) -> Layout {
        if let Some(l) = &self.deferred {
            return l.clone();
        }
        Layout {
            paths: self.docs.iter().map(|d| d.path.clone()).collect(),
            active: self.current().map(|d| d.path.clone()),
            other: self.other.clone(),
            vertical: self.vertical,
            map: self.map,
            wide,
            width,
        }
    }
    pub fn defer(&mut self, layout: Layout) -> (bool, Option<f32>) {
        let size = (
            layout.wide,
            layout
                .width
                .filter(|w| w.is_finite() && *w >= 280. && *w <= 8000.),
        );
        self.map = layout.map;
        self.vertical = layout.vertical;
        if !layout.paths.is_empty() {
            self.deferred = Some(layout)
        }
        size
    }
    fn select(&mut self, i: usize) {
        if self.other.as_ref() == Some(&self.docs[i].path) {
            self.other = self.current().map(|d| d.path.clone())
        }
        self.active = Some(i);
        self.scroll.scroll_to_item(i)
    }
    fn reorder(&mut self, path: &Path, to: usize) {
        let Some(i) = self.docs.iter().position(|d| d.path == path) else {
            return;
        };
        if i == to || to >= self.docs.len() || self.loading {
            return;
        }
        let path = self.current().map(|d| d.path.clone());
        let d = self.docs.remove(i);
        self.docs.insert(to, d);
        self.active = path.and_then(|p| self.docs.iter().position(|d| d.path == p));
        self.scroll.scroll_to_item(to)
    }
}
struct DragTab(usize, PathBuf);
struct TabBadge(String);
impl Render for TabBadge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        label(self.0.clone())
            .text_color(rgb(ICE))
            .bg(rgb(SELECT))
            .rounded_md()
            .p_2()
    }
}
impl Desk {
    pub fn restore_tabs(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.chats[index];
        // A thread that changed window: its open files listen to the new one too.
        let here = w.window_handle().window_id();
        for d in &mut c.dock.book.docs {
            if !d.windows.contains(&here) {
                d.windows.push(here);
                follow(index, &d.path, &d.input, w, cx)
            }
        }
        let Some(layout) = c.dock.book.deferred.clone() else {
            return;
        };
        let root = c.path.clone();
        let b = &mut c.dock.book;
        b.generation += 1;
        let ticket = b.generation;
        b.loading = true;
        let task = cx.background_executor().spawn(async move {
            let mut files = vec![];
            for p in layout.paths.iter().take(12) {
                if !files.iter().any(|(path, _, _)| path == p)
                    && let Ok((text, crlf)) = disk::load(&root, p).and_then(|s| decode(&s))
                {
                    files.push((p.clone(), text, crlf))
                }
            }
            (layout, files)
        });
        cx.spawn_in(w, async move |desk, cx| {
            let (layout, files) = task.await;
            let _ = desk.update_in(cx, |s, w, cx| {
                let b = &mut s.chats[index].dock.book;
                if b.generation != ticket || !b.docs.is_empty() {
                    return;
                }
                b.loading = false;
                b.deferred = None;
                if files.len() != layout.paths.len() {
                    b.notice = Some("Certains onglets n’ont pas pu être rouverts.".into())
                }
                for (path, text, crlf) in files {
                    let input = watch(index, &path, &text, w, cx);
                    b.docs.push(Doc {
                        path,
                        input,
                        styled: text.clone().into(),
                        base: text,
                        crlf,
                        saving: false,
                        error: None,
                        windows: vec![w.window_handle().window_id()],
                    })
                }
                b.active = b
                    .docs
                    .iter()
                    .position(|d| Some(&d.path) == layout.active.as_ref());
                b.other = layout.other.filter(|p| {
                    Some(p) != layout.active.as_ref() && b.docs.iter().any(|d| d.path == *p)
                });
                if let Some(i) = b.active {
                    b.scroll.scroll_to_item(i)
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn split_code(&mut self, vertical: bool, cx: &mut Context<Self>) {
        let b = &mut self.chats[self.index].dock.book;
        if b.other.is_some() && b.vertical == vertical {
            b.other = None
        } else {
            b.vertical = vertical;
            b.other = b
                .docs
                .iter()
                .enumerate()
                .find(|(i, _)| Some(*i) != b.active)
                .map(|(_, d)| d.path.clone());
            if b.other.is_none() {
                let text = "Ouvre un deuxième fichier avec ⌘P pour partager la vue.";
                b.notice = Some(shortcuts::hint(text).to_string())
            }
        }
        cx.notify()
    }
}
fn watch(idx: usize, path: &Path, base: &str, w: &mut Window, cx: &mut Context<Desk>) -> InputView {
    let input = editor::code(cx, base.to_owned());
    syntax(&input, path, cx);
    follow(idx, path, &input, w, cx);
    cx.observe(&input, move |s, e, cx| {
        if let Some(doc) = s.chats[idx]
            .dock
            .book
            .docs
            .iter_mut()
            .find(|d| d.input == e)
        {
            let text = e.read(cx).content.clone();
            if doc.styled != text {
                doc.styled = text;
                syntax(&e, &doc.path, cx)
            }
            cx.notify()
        }
    })
    .detach();
    input
}
/// The pane that takes the focus becomes the active one.
fn follow(idx: usize, path: &Path, input: &InputView, w: &mut Window, cx: &mut Context<Desk>) {
    let p = path.to_owned();
    cx.on_focus(&input.focus_handle(cx), w, move |s, _, cx| {
        let b = &mut s.chats[idx].dock.book;
        if b.other.as_ref() == Some(&p)
            && let Some(i) = b.docs.iter().position(|d| d.path == p)
        {
            b.primary_second = !b.primary_second;
            b.select(i);
            cx.notify()
        }
    })
    .detach()
}
fn code_pane(d: &Doc, active: bool, map: bool, cx: &mut Context<Desk>) -> Div {
    let input = d.input.clone();
    let mut pane = col()
        .min_w_0()
        .min_h_0()
        .flex_1()
        .rounded_lg()
        .overflow_hidden()
        .bg(rgb(0x0e1115))
        .border_1()
        .border_color(rgb(if active { 0x35434a } else { 0x303034 }));
    if !active {
        pane = pane.child(
            label(format!(
                "{}{}",
                d.name(),
                if d.dirty(cx) { " ●" } else { "" }
            ))
            .px_2()
            .py_1()
            .truncate(),
        )
    }
    let mut line = row()
        .flex_1()
        .min_h_0()
        .items_start()
        .child(div().size_full().min_w_0().flex_1().child(input.clone()));
    if map {
        let text = input.read(cx).content.clone();
        let pos = input.read(cx).line_number();
        let handle = input.clone();
        line = line.child(
            div()
                .id(if active { "minimap" } else { "other-map" })
                .h_full()
                .w(px(42.))
                .flex_shrink_0()
                .bg(rgb(0x11161b))
                .cursor_pointer()
                .child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, w, _| {
                            let height = f32::from(bounds.size.height);
                            let count = text.bytes().filter(|&b| b == 10).count() + 1;
                            let step = (height / count as f32).min(3.);
                            let stride = (count / 400).max(1);
                            for (i, l) in text.lines().enumerate().step_by(stride) {
                                let x = (l.len() - l.trim_start().len()).min(18) as f32;
                                let len = (l.trim().len() as f32 * 0.52).min(39. - x);
                                if len > 0. {
                                    w.paint_quad(fill(
                                        Bounds::new(
                                            bounds.origin + point(px(x + 1.), px(i as f32 * step)),
                                            size(px(len), px(1.)),
                                        ),
                                        rgb(0x56636e),
                                    ))
                                }
                            }
                            w.paint_quad(fill(
                                Bounds::new(
                                    bounds.origin + point(px(0.), px(pos as f32 * step)),
                                    size(px(41.), px(2.)),
                                ),
                                rgb(ICE),
                            ));
                            let e = handle.clone();
                            w.on_mouse_event(move |event: &MouseDownEvent, phase, w, cx| {
                                if phase.bubble()
                                    && bounds.contains(&event.position)
                                    && event.button == MouseButton::Left
                                    && step > 0.
                                {
                                    let n = (f32::from(event.position.y - bounds.origin.y) / step)
                                        as usize;
                                    w.focus(&e.focus_handle(cx));
                                    e.update(cx, |v, cx| v.jump_line(n.min(count - 1) + 1, cx));
                                }
                            })
                        },
                    )
                    .size_full(),
                ),
        )
    }
    pane.child(line)
}
