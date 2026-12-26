//! The sidebar: a new thread, the projects and their threads, then the
//! discussions, which belong to no project.
use super::*;
use navigation::{PathTip, project};
use std::{
    path::Path,
    sync::mpsc::{Receiver, Sender, channel},
};

/// Where discussions run: a private folder of this app, never a project.
pub fn discussions() -> Option<&'static Path> {
    static DIR: std::sync::LazyLock<Option<PathBuf>> =
        std::sync::LazyLock::new(|| Some(workspace::directory()?.join("discussions")));
    DIR.as_deref()
}
pub fn loose(path: &Path) -> bool {
    discussions().is_some_and(|d| d == path)
}

/// Model families read in the session files of older threads.
pub struct Origins(Sender<(usize, Vec<String>)>, Receiver<(usize, Vec<String>)>);
impl Default for Origins {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self(tx, rx)
    }
}
impl Origins {
    pub fn read(&self, files: Vec<(usize, PathBuf)>) {
        if files.is_empty() {
            return;
        }
        let tx = self.0.clone();
        std::thread::spawn(move || {
            for (i, file) in files {
                let Ok(file) = std::fs::File::open(file) else {
                    continue;
                };
                let found = families(std::io::BufReader::new(file));
                if !found.is_empty() && tx.send((i, found)).is_err() {
                    return;
                }
            }
        });
    }
}
/// Only a model that was asked something counts, not one that was passed over.
fn families(mut file: impl std::io::BufRead) -> Vec<String> {
    let (mut now, mut out, mut line) = (None, vec![], vec![]);
    while {
        line.clear();
        file.read_until(b'\n', &mut line).is_ok_and(|n| n > 0)
    } {
        if line.starts_with(br#"{"type":"model_change""#) {
            let v: serde_json::Value = serde_json::from_slice(&line).unwrap_or_default();
            now = v["modelId"].as_str().and_then(icons::family);
        } else if line.starts_with(br#"{"type":"message","message":{"role":"user""#)
            && let Some(brand) = now
        {
            latest(&mut out, brand);
        }
    }
    out
}
/// Keep each family once, the last used at the end.
fn latest(list: &mut Vec<String>, brand: &str) {
    if brand.is_empty() || list.last().is_some_and(|b| b == brand) {
        return;
    }
    list.retain(|b| b != brand);
    list.push(brand.into());
}
impl Chat {
    pub fn credit(&mut self) {
        let brand = models::brand(&self.config);
        latest(&mut self.meta.brands, brand)
    }
    /// The last two families that worked here, the current one in front.
    fn marks(&self) -> Vec<icons::Mark> {
        let used = &self.meta.brands;
        if !used.is_empty() {
            let from = used.len().saturating_sub(2);
            return used[from..].iter().map(|b| icons::known(b)).collect();
        }
        if self.shared() {
            return vec![models::mark(&self.speaker().model)];
        }
        match models::brand(&self.config) {
            "" => vec![icons::Mark("thread", DIM)],
            brand => vec![icons::known(brand)],
        }
    }
}
fn logos(marks: &[icons::Mark]) -> Div {
    match marks {
        [back, front, ..] => div()
            .relative()
            .w(px(23.))
            .h(px(16.))
            .flex_shrink_0()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(1.))
                    .opacity(0.75)
                    .child(back.small(14.)),
            )
            .child(
                row()
                    .absolute()
                    .left(px(7.))
                    .top_0()
                    .size(px(16.))
                    .justify_center()
                    .rounded_full()
                    .bg(rgb(0x1f1f21))
                    .child(front.small(13.)),
            ),
        [one] => row().size(px(16.)).flex_shrink_0().child(one.small(15.)),
        [] => div(),
    }
}
/// A long title fades out instead of ending with dots. The sidebar is
/// translucent: the letters themselves fade, nothing is painted over them.
pub fn faded(title: String, room: f32, size: f32, cx: &App) -> StyledText {
    const TAIL: usize = 7;
    let full = title.len();
    let shown = cx
        .text_system()
        .line_wrapper(font(".SystemUIFont"), px(size))
        .truncate_line(title.into(), px(room.max(18.)), "", &mut vec![]);
    if shown.len() == full {
        return StyledText::new(shown);
    }
    let count = shown.chars().count();
    let spans: Vec<_> = shown
        .char_indices()
        .enumerate()
        .skip(count.saturating_sub(TAIL))
        .map(|(n, (from, c))| {
            let alpha = (count - n) as f32 / (TAIL + 1) as f32;
            let style = HighlightStyle {
                fade_out: Some(1. - alpha),
                ..Default::default()
            };
            (from..from + c.len_utf8(), style)
        })
        .collect();
    StyledText::new(shown).with_highlights(spans)
}
const LINE: f32 = 32.;
const SIZE: f32 = 13.5;
fn heading(text: &'static str) -> Div {
    label(text)
        .text_size(px(SIZE))
        .font_weight(FontWeight::MEDIUM)
}
fn empty(text: &'static str) -> Div {
    row()
        .h(px(46.))
        .flex_shrink_0()
        .justify_center()
        .child(label(text).text_size(px(SIZE)))
}
fn tool(key: &'static str, hint: &'static str, ink: u32) -> Stateful<Div> {
    ui::tinted_action(key, hint, ink)
        .size(px(26.))
        .rounded(px(7.))
}
impl Desk {
    /// In the folder of the current thread, otherwise without a project.
    pub fn new_thread(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.chats.get(self.index).filter(|c| c.path.is_dir()) {
            Some(c) => self.add(c.path.clone(), w, cx),
            None => self.discuss(w, cx),
        }
    }
    pub fn discuss(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ready = discussions().filter(|d| std::fs::create_dir_all(d).is_ok());
        match ready {
            Some(dir) => self.add(dir.to_owned(), w, cx),
            None => self.open(&OpenProject, w, cx),
        }
    }
    pub fn trace(&self, only: Option<usize>) {
        let files = self.chats.iter().enumerate();
        let files = files
            .filter(|(i, c)| only.is_none_or(|n| n == *i) && c.meta.brands.is_empty())
            .filter_map(|(i, c)| Some((i, c.meta.file.clone()?)));
        self.origins.read(files.collect())
    }
    pub fn poll_origins(&mut self) -> bool {
        let mut dirty = false;
        while let Ok((i, found)) = self.origins.1.try_recv() {
            if let Some(c) = self.chats.get_mut(i).filter(|c| c.meta.brands.is_empty()) {
                c.meta.brands = found;
                dirty = true
            }
        }
        dirty
    }
    pub fn toggle_sorting(&mut self, cx: &mut Context<Self>) {
        self.by_status = !self.by_status;
        self.nav_scroll.scroll_to_item(0);
        cx.notify()
    }
    fn new_row(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let hint = match self.chats.get(self.index) {
            Some(c) if !loose(&c.path) => format!("Dans {}  ⌘ N", project(&c.path)),
            _ => "Sans projet  ⌘ N".into(),
        };
        row()
            .id("new-thread")
            .group(lunicons::GROUP)
            .relative()
            .h(px(34.))
            .px(px(10.))
            .gap(px(9.))
            .flex_shrink_0()
            .cursor_pointer()
            .child(motion::surface(8., 0x29292b, None))
            .child(lunicons::control("compose", 17., TEXT, false))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .child("Nouveau fil"),
            )
            .tooltip(move |_, cx| cx.new(|_| PathTip(hint.clone())).into())
            .on_click(cx.listener(|s, _, w, cx| {
                if !s.composing(cx) {
                    s.new_thread(w, cx)
                }
            }))
    }
    fn head(&self, cx: &mut Context<Self>) -> Div {
        let line = row()
            .mt(px(10.))
            .pl(px(10.))
            .pr(px(4.))
            .gap(px(2.))
            .h(px(32.))
            .flex_shrink_0();
        if self.archived {
            return line.child(heading("Archives").flex_1()).child(
                tool("back", "Voir les projets", DIM)
                    .on_click(cx.listener(|s, _, w, cx| s.archives(w, cx))),
            );
        }
        let news = self.chats.iter().any(|c| c.unread && !c.meta.archived);
        let sorted = self.by_status;
        line.child(heading(if sorted { "Par état" } else { "Projets" }).flex_1())
            .child(
                tool("checks", "Tout marquer comme lu", look::MUTED)
                    .opacity(if news { 1. } else { 0.4 })
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.chats.iter_mut().for_each(|c| c.unread = false);
                        cx.notify()
                    })),
            )
            .child(
                tool(
                    "filter",
                    if sorted {
                        "Grouper par projet"
                    } else {
                        "Trier par état"
                    },
                    if sorted { ICE } else { look::MUTED },
                )
                .on_click(cx.listener(|s, _, _, cx| s.toggle_sorting(cx))),
            )
            .child(
                tool("plus", "Ouvrir un projet  ⌘ O", look::MUTED)
                    .on_click(cx.listener(|s, _, w, cx| s.open(&OpenProject, w, cx))),
            )
    }
    /// A folder, with its threads below. Without any, a click starts one.
    fn folder(
        &self,
        path: &Path,
        key: usize,
        recent: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = !self.collapsed.contains(path);
        let hint = path.display().to_string();
        let group = SharedString::from(format!("folder-{key}-{}", recent.is_some()));
        let name = if loose(path) {
            "Discussions".into()
        } else {
            project(path)
        };
        let (fold, inside) = (path.to_owned(), path.to_owned());
        row()
            .relative()
            .group(group.clone())
            .h(px(LINE))
            .flex_shrink_0()
            .child(
                row()
                    .id(("folder", key * 2 + recent.is_some() as usize))
                    .group(lunicons::GROUP)
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .px(px(10.))
                    .gap(px(9.))
                    .cursor_pointer()
                    .child(motion::surface(8., 0x29292b, None))
                    .child(lunicons::control("folder", 16., look::SOFT, false))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(SIZE))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(if recent.is_some() { look::SOFT } else { TEXT }))
                            .child(name),
                    )
                    .when(recent.is_none(), |d| {
                        d.child(motion::chevron(open, false, 11.))
                    })
                    .tooltip(move |_, cx| cx.new(|_| PathTip(hint.clone())).into())
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some(i) = recent {
                            s.choose_recent(i, w, cx);
                            return;
                        }
                        s.fold(&fold);
                        cx.notify()
                    })),
            )
            .when(!self.archived && recent.is_none(), |d| {
                d.child(
                    tool("plus", "Nouveau fil dans ce projet", look::MUTED)
                        .id(("add-in", key))
                        .absolute()
                        .right(px(4.))
                        .top(px(3.))
                        .opacity(0.)
                        .group_hover(group, |d| d.opacity(1.))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            // The row below would fold what this one opens.
                            cx.stop_propagation();
                            if inside.is_dir() {
                                s.add(inside.clone(), w, cx)
                            } else {
                                s.open(&OpenProject, w, cx)
                            }
                        })),
                )
            })
    }
    fn fold(&mut self, path: &Path) {
        if !self.collapsed.remove(path) {
            self.collapsed.insert(path.to_owned());
        }
    }
    fn thread_row(&self, i: usize, width: f32, inset: f32, cx: &mut Context<Self>) -> AnyElement {
        let c = &self.chats[i];
        let selected = i == self.index && self.settings.is_none();
        let why = c.waits_for();
        let title = c.title();
        let hint = match &why {
            Some(why) => format!("{title} · {why}"),
            None => title.clone(),
        };
        let marks = c.marks();
        let busy = c.run.start.is_some();
        let state = if why.is_some() {
            Some(
                div()
                    .size(px(7.))
                    .rounded_full()
                    .bg(rgb(0xf2a55c))
                    .into_any_element(),
            )
        } else if busy {
            let shape = orb::Morph::still(c.live_phase().0);
            Some(orb::view(shape, c.tint(), 17.).into_any_element())
        } else if c.unread {
            let dot = div().size(px(7.)).rounded_full().bg(rgb(look::ACCENT));
            Some(dot.into_any_element())
        } else if self.elsewhere(i).is_some() {
            Some(ui::glyph("detach", 13., DIM).into_any_element())
        } else if c.meta.pinned {
            Some(ui::glyph("pin", 12., DIM).into_any_element())
        } else {
            None
        };
        let waiting = c.queue.waiting();
        let back = (c.meta.until > 0).then(|| pill::clock(c.meta.until));
        let logo = if marks.len() > 1 { 23. } else { 16. };
        // Outer padding of the sidebar, then the row's own, icon and gap.
        let room = width
            - 16.
            - inset
            - logo
            - 9.
            - 8.
            - if state.is_some() { 24. } else { 0. }
            - if waiting { 24. } else { 0. }
            - back
                .as_ref()
                .map_or(0., |t| t.chars().count() as f32 * 6.5 + 9.);
        let ink = if selected || why.is_some() || c.unread {
            TEXT
        } else {
            0xd6d6d9
        };
        let name = SharedString::from(format!("thread-{i}"));
        row()
            .id(("thread", i))
            .group(name.clone())
            .relative()
            .h(px(LINE))
            .flex_shrink_0()
            .pl(px(inset))
            .pr(px(8.))
            .gap(px(9.))
            .cursor_pointer()
            .child(motion::group_surface(
                name.clone(),
                8.,
                0x262628,
                selected.then_some(0x2f2f31),
            ))
            .child(logos(&marks))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(SIZE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(ink))
                    .child(faded(title, room, SIZE, cx)),
            )
            .when(waiting, |d| {
                d.child(
                    label(format!("+{}", c.queue.len()))
                        .text_size(px(11.5))
                        .text_color(rgb(ICE)),
                )
            })
            .when_some(back, |d, time| {
                d.child(
                    label(time)
                        .text_size(px(11.5))
                        .whitespace_nowrap()
                        .group_hover(name.clone(), |d| d.opacity(0.)),
                )
            })
            .when_some(state, |d, state| {
                d.child(
                    row()
                        .size(px(17.))
                        .flex_shrink_0()
                        .justify_center()
                        .group_hover(name.clone(), |d| d.opacity(0.))
                        .child(state),
                )
            })
            .child(
                ui::action("more", "Options de la conversation")
                    .id(("thread-more", i))
                    .absolute()
                    .top(px(4.))
                    .right(px(4.))
                    .size(px(24.))
                    .rounded(px(7.))
                    .bg(rgb(if selected { 0x2f2f31 } else { 0x262628 }))
                    .opacity(0.)
                    .group_hover(name, |d| d.opacity(1.))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        cx.stop_propagation();
                        s.context(i, false, w.mouse_position(), w, cx)
                    })),
            )
            .tooltip(move |_, cx| cx.new(|_| PathTip(hint.clone())).into())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    s.context(i, false, e.position, w, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    if sys::context_click(&e.modifiers) {
                        s.context(i, false, e.position, w, cx)
                    }
                }),
            )
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                if !sys::context_click(&e.modifiers()) && !s.composing(cx) {
                    s.archived = false;
                    s.activate(i, w, cx)
                }
            }))
            .into_any_element()
    }
    /// Pinned first, then the latest exchange; a thread never used comes on top.
    fn arranged(&self, mut ids: Vec<usize>) -> Vec<usize> {
        ids.sort_by_key(|&i| {
            let m = &self.chats[i].meta;
            let when = if m.touched == 0 && !m.has_messages {
                u64::MAX
            } else {
                m.touched
            };
            (!m.pinned, std::cmp::Reverse((when, i)))
        });
        ids
    }
    fn sections(&self, width: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut groups: Vec<(&PathBuf, Vec<usize>)> = vec![];
        let mut free = vec![];
        let mut later = vec![];
        for (i, c) in self.chats.iter().enumerate().rev() {
            if c.meta.archived != self.archived || c.meta.deleted {
                continue;
            }
            if c.meta.until > 0 {
                later.push(i);
                continue;
            }
            if loose(&c.path) {
                free.push(i)
            } else if let Some((_, ids)) = groups.iter_mut().find(|(p, _)| **p == c.path) {
                ids.push(i)
            } else {
                groups.push((&c.path, vec![i]))
            }
        }
        let mut out = vec![];
        if self.archived && groups.is_empty() && free.is_empty() {
            return vec![empty("Aucune conversation archivée").into_any_element()];
        }
        for (path, ids) in &groups {
            out.push(self.folder(path, ids[0], None, cx).into_any_element());
            if !self.collapsed.contains(*path) {
                for i in self.arranged(ids.clone()) {
                    out.push(self.thread_row(i, width, 22., cx))
                }
            }
        }
        if !self.archived {
            for (i, path) in self.recent.iter().enumerate() {
                if !loose(path) && !groups.iter().any(|(p, _)| *p == path) {
                    out.push(self.folder(path, i, Some(i), cx).into_any_element())
                }
            }
            if out.is_empty() {
                out.push(empty("Aucun projet pour l’instant").into_any_element())
            }
        }
        if self.archived && free.is_empty() {
            return out;
        }
        let place = discussions().map(Path::to_owned).unwrap_or_default();
        let open = !self.collapsed.contains(&place);
        out.push(
            row()
                .group("discussions")
                .mt(px(8.))
                .h(px(32.))
                .pl(px(10.))
                .pr(px(4.))
                .flex_shrink_0()
                .child(
                    row()
                        .id("discussions-fold")
                        .flex_1()
                        .h_full()
                        .gap(px(7.))
                        .cursor_pointer()
                        .child(heading("Discussions"))
                        .child(motion::chevron(open, false, 11.))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.fold(&place);
                            cx.notify()
                        })),
                )
                .when(!self.archived, |d| {
                    d.child(
                        tool("plus", "Nouveau fil sans projet", look::MUTED)
                            .id("discuss")
                            .opacity(0.)
                            .group_hover("discussions", |d| d.opacity(1.))
                            .on_click(cx.listener(|s, _, w, cx| s.discuss(w, cx))),
                    )
                })
                .into_any_element(),
        );
        if open {
            if free.is_empty() {
                out.push(empty("Aucune discussion").into_any_element())
            }
            for i in self.arranged(free) {
                out.push(self.thread_row(i, width, 10., cx))
            }
        }
        if !later.is_empty() {
            let title = row().mt(px(8.)).h(px(32.)).pl(px(10.)).flex_shrink_0();
            out.push(title.child(heading("Plus tard")).into_any_element());
            later.sort_by_key(|&i| self.chats[i].meta.until);
            for i in later {
                out.push(self.thread_row(i, width, 10., cx))
            }
        }
        out
    }
    pub fn navigation(&self, width: f32, w: &Window, cx: &mut Context<Self>) -> Div {
        let mut rows = if self.by_status && !self.archived {
            self.inbox(width, w, cx)
        } else {
            self.sections(width, cx)
        };
        if rows.is_empty() {
            rows.push(empty("Aucun fil pour l’instant").into_any_element())
        }
        let notice = engine::notice();
        let failed = notice.as_ref().is_some_and(|n| n.1);
        let ready = self.cli.is_some() && !failed;
        let foot: SharedString = match notice {
            _ if self.cli.is_none() => "Configurer le CLI".into(),
            Some((text, _)) => text.into(),
            None => "Perso · Local".into(),
        };
        col()
            .size_full()
            .p_2()
            .child(self.new_row(cx))
            .child(self.head(cx))
            .child(
                col()
                    .id("projects")
                    .track_scroll(&self.nav_scroll)
                    .overflow_y_scroll()
                    .min_h_0()
                    .flex_1()
                    .children(rows),
            )
            .when_some(self.store.warning, |d, msg| {
                d.child(label(msg).text_color(rgb(0xffabab)).p_2())
            })
            .children(self.update_button(cx))
            .child(
                row()
                    .h(px(36.))
                    .px_2()
                    .gap_2()
                    .flex_shrink_0()
                    .child(div().size(px(4.)).rounded_full().bg(rgb(if ready {
                        DIM
                    } else {
                        look::DANGER
                    })))
                    .child(
                        label(foot.clone())
                            .id("engine-state")
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(look::SOFT))
                            .cursor_pointer()
                            .tooltip(move |_, cx| cx.new(|_| PathTip(foot.to_string())).into())
                            .on_click(cx.listener(|s, _, w, cx| s.open_guide(w, cx))),
                    )
                    .child(
                        ui::action("archive", "Archives")
                            .size(px(25.))
                            .on_click(cx.listener(|s, _, w, cx| s.archives(w, cx))),
                    )
                    .child(
                        ui::action("more", "Guide et configuration")
                            .size(px(25.))
                            .on_click(cx.listener(|s, _, w, cx| s.open_guide(w, cx))),
                    ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{families, latest};
    #[test]
    fn only_models_that_were_asked_something_are_credited() {
        let user = r#"{"type":"message","message":{"role":"user","content":[]}}"#;
        let model = |id: &str| format!(r#"{{"type":"model_change","modelId":"{id}"}}"#);
        let file = [
            model("grok-4.7"),
            model("gpt-6.2-sol"),
            user.into(),
            model("claude-opus-5-6"),
            user.into(),
            user.into(),
            model("gemini-3.8-flash-low"),
        ]
        .join("\n");
        assert_eq!(families(file.as_bytes()), ["openai", "claude"]);
        assert!(families(model("gpt-5.5").as_bytes()).is_empty());
    }
    #[test]
    fn a_family_is_listed_once_and_the_last_one_ends_the_list() {
        let mut list = vec![];
        for b in ["claude", "openai", "", "claude", "claude"] {
            latest(&mut list, b)
        }
        assert_eq!(list, ["openai", "claude"]);
    }
}
