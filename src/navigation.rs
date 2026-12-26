use super::*;
use crate::search::fold;
use std::path::Path;
mod finder;

#[cfg(windows)]
pub use native::attention;
#[cfg(target_os = "macos")]
pub fn attention() {
    use objc2_app_kit::{NSApplication, NSRequestUserAttentionType};
    if let Some(marker) = objc2::MainThreadMarker::new() {
        NSApplication::sharedApplication(marker)
            .requestUserAttention(NSRequestUserAttentionType::InformationalRequest);
    }
}
pub fn project(path: &Path) -> String {
    if threads::loose(path) {
        return "Sans projet".into();
    }
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .to_string()
}
/// Keep parent and project names without printing a long absolute path on
/// every row. Full paths remain available in the tooltip.
pub fn short_path(path: &Path) -> String {
    if let Some(home) = sys::home()
        && let Ok(rest) = path.strip_prefix(home)
    {
        return Path::new("~").join(rest).display().to_string();
    }
    if let Some(parent) = path.parent()
        && path.components().count() > 4
    {
        return format!("…/{}/{}", project(parent), project(path));
    }
    path.display().to_string()
}
fn rank(q: &str, title: &str, detail: &str) -> Option<usize> {
    let title = fold(title);
    if q == title {
        return Some(0);
    }
    if title.starts_with(q) {
        return Some(1);
    }
    let detail = fold(detail);
    q.split_whitespace().try_fold(2, |score, word| {
        let cost = if title.split_whitespace().any(|w| w.starts_with(word)) {
            0
        } else if title.contains(word) {
            1
        } else if detail.contains(word) {
            2
        } else {
            return None;
        };
        Some(score + cost)
    })
}
/// Width of the menu drawn by the app, where there is no native one.
const MENU: f32 = 278.;
pub struct Drag {
    right: bool,
    origin: f32,
    width: f32,
}
#[derive(Clone, Copy)]
enum Kind {
    Guide,
    Control,
    Project(usize, bool),
    Search,
    Finder,
    Menu(usize, Point<Pixels>),
    Rename(usize),
}
pub struct Overlay {
    finder: finder::Panel,
    hits: Vec<Hit>,
    hint: String,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    previous: Option<FocusHandle>,
    kind: Kind,
    input: Entity<editor::TextInput>,
    selected: usize,
    scroll: ScrollHandle,
    query: SharedString,
    /// Lines of the menu of a thread, and the one whose submenu is open.
    menu: Vec<menu::Item>,
    level: Option<usize>,
}
#[derive(Clone, Copy)]
enum Command {
    Entry(usize),
    Back,
    Discuss,
    Tour,
    Setup,
    Browse(bool),
    Dashboard,
    Find(bool),
    HitAt(usize),
    Preferences,
    Terminal,
    ToChat,
    Inspect,
    Peek,
    Material,
    Update,
    History,
    Open,
    New,
    Reopen,
    Home,
    ToggleNav,
    ToggleDock,
    Jump(usize),
    Pin(usize),
    Rename(usize),
    Archive(usize),
    Archives,
}
struct Choice {
    cmd: Command,
    label: String,
    detail: String,
    icon: &'static str,
    /// A line above, in a menu.
    rule: bool,
    /// Opens a submenu.
    more: bool,
}
impl Choice {
    fn new(
        cmd: Command,
        title: impl Into<String>,
        detail: impl Into<String>,
        icon: &'static str,
    ) -> Self {
        Self {
            cmd,
            label: title.into(),
            detail: {
                let detail = detail.into();
                shortcuts::live(&detail).unwrap_or(detail)
            },
            icon,
            rule: false,
            more: false,
        }
    }
}
impl Overlay {
    /// The open level of the menu, without what cannot be done now.
    fn entries(&self) -> Vec<Choice> {
        let parent = self.level.and_then(|n| self.menu.get(n));
        let list = parent.map_or(&self.menu, |p| &p.sub);
        let back = parent.map(|p| Choice {
            rule: false,
            ..Choice::new(Command::Back, p.label.clone(), "", "back")
        });
        let lines = list.iter().enumerate().filter(|(_, item)| item.on);
        let lines = lines.enumerate().map(|(place, (n, item))| Choice {
            cmd: Command::Entry(n),
            label: item.label.clone(),
            detail: item
                .shortcut()
                .map(|k| shortcuts::shown(&k))
                .unwrap_or_default(),
            icon: if item.checked { "check" } else { item.icon },
            rule: item.rule && place > 0 || parent.is_some() && place == 0,
            more: !item.sub.is_empty(),
        });
        back.into_iter().chain(lines).collect()
    }
    /// Open or leave a submenu, or give what was chosen.
    fn step(&mut self, cmd: Command) -> Option<menu::Act> {
        let Command::Entry(n) = cmd else {
            self.selected = 0;
            self.level = None;
            return None;
        };
        let list = match self.level {
            Some(up) => &self.menu.get(up)?.sub,
            None => &self.menu,
        };
        let item = list.get(n)?;
        if item.sub.is_empty() {
            return item.act.clone();
        }
        self.level = Some(n);
        self.selected = 1;
        None
    }
}
fn layout(width: f32, nav: bool, dock: bool, left: f32, right: f32) -> (bool, f32, f32) {
    let show = nav && (!dock || width >= 1010.);
    let available = width - 448. - if show && dock { 32. } else { 16. };
    let left = left
        .min(available - if dock && show { 300. } else { 0. })
        .max(179.);
    let right = right
        .min(available - if show { left } else { 0. })
        .max(300.);
    (show, left, right)
}
impl Desk {
    pub fn layout(&self, w: &Window) -> (bool, f32, f32) {
        let dock = self
            .chats
            .get(self.index)
            .is_some_and(|c| c.show_dock && !c.browsing && !c.dormant);
        let width = f32::from(w.viewport_size().width) - self.rail_room(w) - 8.;
        if dock && self.chats[self.index].dock.wide {
            return layout(
                width,
                false,
                true,
                self.left,
                self.chats[self.index]
                    .dock
                    .width
                    .unwrap_or((width * 0.55).max(self.right)),
            );
        }
        layout(
            width,
            self.sidebar,
            dock,
            if self.left == 204. && chrome::small(w) {
                179.
            } else {
                self.left
            },
            self.right,
        )
    }
    pub fn rail(
        &self,
        panel: Div,
        width: f32,
        progress: f32,
        right: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = self.drag.as_ref().is_some_and(|d| d.right == right);
        let handle = div()
            .id(if right {
                "resize-dock"
            } else {
                "resize-projects"
            })
            .absolute()
            .top_0()
            .h_full()
            .w(px(8.))
            .when(right, |d| d.left_0())
            .when(!right, |d| d.right_0())
            .cursor(CursorStyle::ResizeLeftRight)
            .flex()
            .justify_center()
            .items_center()
            .group("divider")
            .child(
                div()
                    .rounded_full()
                    .w(px(2.))
                    .h(px(50.))
                    .bg(if active { rgb(ICE) } else { rgba(0xffffff00) })
                    .group_hover("divider", |d| d.bg(rgb(ICE))),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if e.click_count >= 2 {
                        if right {
                            s.right = 360.;
                            if let Some(c) = s.chats.get_mut(s.index) {
                                c.dock.width = None
                            }
                        } else {
                            s.left = 204.
                        }
                        s.drag = None
                    } else {
                        s.drag = Some(Drag {
                            right,
                            origin: e.position.x.into(),
                            width,
                        })
                    }
                    cx.notify()
                }),
            );
        motion::rail(panel, width, progress, right).when(progress == 1., |d| d.child(handle))
    }
    pub fn resize(&mut self, e: &MouseMoveEvent, w: &Window, cx: &mut Context<Self>) {
        let Some(d) = &self.drag else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.end_resize(cx);
            return;
        }
        let shift = f32::from(e.position.x) - d.origin;
        let (show, left, right) = self.layout(w);
        let width = f32::from(w.viewport_size().width) - self.rail_room(w) - 8.;
        let dock = self
            .chats
            .get(self.index)
            .is_some_and(|c| c.show_dock && !c.browsing && !c.dormant);
        if d.right && dock && self.chats[self.index].dock.wide {
            self.chats[self.index].dock.width =
                Some((d.width - shift).clamp(300., (width - 464.).max(300.)))
        } else if d.right {
            self.right = (d.width - shift).clamp(
                300.,
                (width - 464. - if show { left + 16. } else { 0. }).clamp(300., 620.),
            )
        } else {
            self.left = (d.width + shift).clamp(
                179.,
                (width - 464. - if dock { right + 16. } else { 0. }).clamp(179., 410.),
            )
        }
        cx.notify()
    }
    pub fn end_resize(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify()
        }
    }
    pub fn home(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = self.chats.get_mut(self.index) {
            c.dismiss(cx);
            if c.dormant {
                c.search_passage = None;
            }
        }
        if self.solo {
            // The home page belongs to the main window.
            self.leave(w, cx);
            return;
        }
        self.drag = None;
        self.route.visit(self.index, usize::MAX);
        self.index = usize::MAX;
        self.archived = false;
        self.recents_open = false;
        w.focus(&self.welcome.focus_handle(cx));
        cx.notify()
    }
    pub fn archives(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.archived && self.layout(w).0 {
            self.archived = false;
        } else {
            self.sidebar = true;
            self.archived = true;
            if !self.layout(w).0
                && let Some(c) = self.chats.get_mut(self.index)
            {
                c.show_dock = false;
                c.dock.wide = false;
                w.focus(&self.focus);
            }
        }
        self.nav_scroll.scroll_to_item(0);
        cx.notify()
    }
    pub fn cycle(&mut self, step: isize, w: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(w, cx);
        let ids: Vec<_> = self
            .chats
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.meta.archived)
            .map(|(i, _)| i)
            .collect();
        if ids.is_empty() {
            return;
        }
        let n = ids
            .iter()
            .position(|&i| i == self.index)
            .map(|p| (p as isize + step).rem_euclid(ids.len() as isize) as usize)
            .unwrap_or(0);
        self.archived = false;
        self.activate(ids[n], w, cx)
    }
    pub fn sleeping(&self, c: &Chat, width: f32, cx: &mut Context<Self>) -> Div {
        col()
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .items_center()
            .justify_center()
            .gap_3()
            .child(field::backdrop(
                0.5,
                self.field_paused || self.dim_stage(),
                None,
            ))
            .child(
                row()
                    .gap_2()
                    .child(ui::icon("folder", 16.))
                    .child(label(chrome::caption(
                        project(&c.path),
                        width * 0.75 - 24.,
                        12.,
                        cx,
                    ))),
            )
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .child(chrome::caption(c.title(), width * 0.78, 21., cx)),
            )
            .when_some(c.search_passage.as_ref(), |d, passage| {
                d.child(finder::sleeping_match(passage))
            })
            .when(c.meta.interrupted, |d| {
                d.child(
                    label("Tour interrompu · vérifie les fichiers avant de continuer")
                        .text_color(rgb(0xf6c991)),
                )
            })
            .when(c.queue.waiting(), |d| {
                d.child(
                    row()
                        .gap_2()
                        .child(
                            label(format!("File en pause · {}", c.queue.len()))
                                .text_color(rgb(0xf6c991)),
                        )
                        .child(
                            icon_btn("Copier la file", "copy", ICE)
                                .text_color(rgb(ICE))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    let text = s.chats[s.index].queue.snapshot().join("\n\n");
                                    cx.write_to_clipboard(ClipboardItem::new_string(text))
                                })),
                        ),
                )
            })
            .child(label(if c.status != "En veille" {
                c.status
            } else if !c.editor.read(cx).content.is_empty() {
                "Brouillon retrouvé · envoi manuel"
            } else {
                "Espace restauré · agent en veille"
            }))
            .child(
                row()
                    .gap_2()
                    .mt_2()
                    .child(
                        button(
                            if c.status == "En veille" {
                                "Reprendre"
                            } else {
                                "Réessayer"
                            },
                            0xbdeeff,
                        )
                        .bg(rgb(ICE))
                        .rounded_full()
                        .px_5()
                        .text_color(rgb(0x06141c))
                        .on_click(cx.listener(|s, _, w, cx| s.activate(s.index, w, cx))),
                    )
                    .child(
                        btn("Rechercher   ⌘ F")
                            .on_click(cx.listener(|s, _, w, cx| s.find_chats(false, w, cx))),
                    ),
            )
            .when(!c.editor.read(cx).content.is_empty(), |d| {
                d.child(
                    row()
                        .max_w(relative(0.85))
                        .gap_2()
                        .rounded_lg()
                        .px_3()
                        .py_1()
                        .bg(rgb(PANEL))
                        .child(
                            label(
                                c.editor
                                    .read(cx)
                                    .content
                                    .lines()
                                    .next()
                                    .unwrap_or("")
                                    .chars()
                                    .take(74)
                                    .collect::<String>(),
                            )
                            .truncate()
                            .min_w_0(),
                        )
                        .child(
                            icon_btn("Copier le brouillon", "copy", ICE)
                                .flex_shrink_0()
                                .text_color(rgb(ICE))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    let text = s.chats[s.index].editor.read(cx).content.to_string();
                                    cx.write_to_clipboard(ClipboardItem::new_string(text))
                                })),
                        ),
                )
            })
    }
}
pub struct PathTip(pub String);
impl Render for PathTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        ui::tooltip(self.0.clone())
    }
}

impl Desk {
    fn open_overlay(&mut self, kind: Kind, w: &mut Window, cx: &mut Context<Self>) {
        self.recents_open = false;
        if let Some(c) = self.chats.get_mut(self.index) {
            c.dismiss(cx);
        }
        let title = if let Kind::Rename(i) = kind {
            self.chats[i].title()
        } else {
            String::new()
        };
        let input = editor::compact_field(
            cx,
            match kind {
                Kind::Project(_, true) => "Rechercher du texte dans le projet…",
                Kind::Project(_, false) => "Ouvrir un fichier par son nom…",
                Kind::Rename(_) => "Nom de la conversation…",
                Kind::Finder => "Rechercher un message, une conversation, un projet…",
                _ => "Rechercher un projet, une conversation, une action…",
            },
            title,
            true,
        );
        cx.observe(&input, |s, field, cx| {
            if let Some(pop) = &mut s.overlay {
                let text = &field.read(cx).content;
                if pop.input == field && pop.query != *text {
                    pop.query = text.clone();
                    pop.selected = 0;
                    pop.scroll.scroll_to_item(0);
                    s.refresh_search(cx);
                    cx.notify()
                }
            }
        })
        .detach();
        let previous = w.focused(cx);
        if matches!(kind, Kind::Menu(..) | Kind::Control | Kind::Guide) {
            w.focus(&self.focus)
        } else {
            w.focus(&input.focus_handle(cx))
        }
        self.overlay = Some(Overlay {
            finder: Default::default(),
            hits: vec![],
            cancel: Default::default(),
            hint: String::new(),
            previous,
            kind,
            input,
            selected: 0,
            scroll: ScrollHandle::new(),
            query: "".into(),
            menu: vec![],
            level: None,
        });
        cx.notify()
    }
    pub fn palette(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            self.close_overlay(w, cx)
        } else {
            self.open_overlay(Kind::Search, w, cx)
        }
    }
    /// The menu of a thread, from its row or from its `tab`.
    pub fn context(
        &mut self,
        i: usize,
        tab: bool,
        p: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if i >= self.chats.len() || self.overlay.is_some() || self.composing(cx) {
            return;
        }
        cx.stop_propagation();
        w.prevent_default();
        let items = self.thread_menu(i, tab);
        if !glass::popup(&items, p, w) {
            self.open_menu(i, items, p, w, cx);
            return;
        }
        // Never re-enter GPUI during AppKit menu tracking, nor retain a view pointer.
        cx.spawn_in(w, async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(32))
                    .await;
                let again = weak.update_in(cx, |s: &mut Desk, w, cx| {
                    let tag = glass::choice(w);
                    if tag == 0 {
                        return true;
                    }
                    if s.overlay.is_none()
                        && s.settings.as_ref().is_none_or(|p| !p.editing())
                        && s.tour.is_none()
                        && !s.composing(cx)
                        && let Some(act) = menu::chosen(&items, tag)
                    {
                        s.act(i, act, w, cx)
                    }
                    false
                });
                if !matches!(again, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
    pub fn open_menu(
        &mut self,
        i: usize,
        items: Vec<menu::Item>,
        p: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_overlay(Kind::Menu(i, p), w, cx);
        if let Some(pop) = &mut self.overlay {
            pop.menu = items
        }
    }
    pub fn rename(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.open_overlay(Kind::Rename(i), w, cx)
    }
    /// To the archives, or back from them.
    pub fn archive(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.chats[i];
        if c.run.start.is_some() {
            return;
        }
        c.meta.archived = !c.meta.archived;
        c.meta.until = 0;
        c.queue.pause();
        if c.meta.archived {
            self.evict(i, w, cx)
        }
        cx.notify()
    }
    pub fn close_overlay(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(pop) = self.overlay.take() else {
            return;
        };
        if let Some(ref handle) = pop.previous {
            w.focus(&handle)
        } else if let Some(c) = self
            .chats
            .get(self.index)
            .filter(|c| !c.browsing && !c.dormant)
        {
            w.focus(&c.editor.focus_handle(cx))
        } else {
            w.focus(&self.focus)
        }
        cx.notify()
    }
    fn choices(&self, pop: &Overlay, cx: &App) -> Vec<Choice> {
        use Command::*;
        let mut choices = vec![];
        let target = match pop.kind {
            Kind::Menu(..) => return pop.entries(),
            Kind::Project(_, text) => {
                return pop
                    .hits
                    .iter()
                    .enumerate()
                    .map(|(i, h)| {
                        Choice::new(
                            HitAt(i),
                            if text {
                                h.preview.clone()
                            } else {
                                h.path.display().to_string()
                            },
                            if text {
                                format!("{}:{}", h.path.display(), h.line)
                            } else {
                                String::new()
                            },
                            "files6",
                        )
                    })
                    .collect();
            }
            Kind::Search => self.chats.get(self.index).map(|_| self.index),
            Kind::Rename(_) | Kind::Control | Kind::Guide | Kind::Finder => return choices,
        };
        if matches!(pop.kind, Kind::Search) {
            choices.push(Choice::new(New, "Nouveau fil", "⌘ N", "new"));
            choices.push(Choice::new(
                Discuss,
                "Nouveau fil sans projet",
                "",
                "thread",
            ));
            choices.push(Choice::new(Open, "Ouvrir un projet", "⌘ O", "folder"));
            if let Some(i) = self.closed_tabs.last() {
                choices.push(Choice::new(
                    Reopen,
                    format!("Rouvrir le dernier onglet · {}", self.chats[i].title()),
                    "⇧ ⌘ T",
                    "history",
                ));
            }
            choices.push(Choice::new(
                Browse(false),
                "Rechercher dans les conversations",
                "⌘ F",
                "search",
            ));
            choices.push(Choice::new(Browse(true), "Favoris", "", "pin"));
            choices.push(Choice::new(
                Dashboard,
                "Mission Control · agents",
                "⇧ ⌘ M",
                "layers",
            ));
            if self.chats.get(self.index).is_some_and(|c| !c.dormant) {
                choices.push(Choice::new(
                    Find(false),
                    "Ouvrir un fichier",
                    "⌘ P",
                    "files6",
                ));
                choices.push(Choice::new(
                    Find(true),
                    "Rechercher dans le projet",
                    "⇧ ⌘ F",
                    "search",
                ));
            }
            for (i, c) in self.chats.iter().enumerate().rev() {
                if c.meta.deleted {
                    continue;
                }
                let p = project(&c.path);
                choices.push(Choice::new(
                    Jump(i),
                    c.title(),
                    if c.meta.archived {
                        format!("Archivée · {p}")
                    } else {
                        p
                    },
                    if c.meta.pinned { "pin" } else { "thread" },
                ));
            }
            if !sys::WINDOWS {
                choices.push(Choice::new(
                    Material,
                    if self.style_mat {
                        "Utiliser Liquid Glass"
                    } else {
                        "Utiliser le rendu mat"
                    },
                    "⌥ ⌘ G",
                    "layers",
                ));
            }
            if let Some(text) = self.update_command() {
                choices.push(Choice::new(Update, text, "", "refresh6"));
            }
            choices.push(Choice::new(Preferences, "Réglages", "⌘ ,", "adjust"));
            choices.push(Choice::new(Home, "Accueil", "", "home"));
            choices.push(Choice::new(
                Setup,
                "Guide de démarrage · configurer le CLI",
                "",
                "term",
            ));
            if self.can_tour() {
                choices.push(Choice::new(
                    Tour,
                    "Glacier · revoir l’introduction",
                    "",
                    "home",
                ));
            }

            if !self.chats.is_empty() {
                choices.push(Choice::new(
                    ToggleNav,
                    "Afficher ou masquer les projets",
                    "⌘ B",
                    "sidebar",
                ));
                choices.push(Choice::new(
                    Archives,
                    "Conversations archivées",
                    "",
                    "archive",
                ));
            }
            if target.is_some_and(|i| !self.chats[i].dormant && !self.chats[i].browsing) {
                if self.chats[self.index].inspectable() {
                    choices.push(Choice::new(
                        Peek,
                        "Afficher ou masquer la modification",
                        "⌘ J",
                        "split",
                    ));
                }
                choices.push(Choice::new(
                    Inspect,
                    "Revue Git · branches et worktrees",
                    "⇧ ⌘ G",
                    "branch6",
                ));
                choices.push(Choice::new(
                    ToChat,
                    "Écrire dans la conversation",
                    "⌘ L",
                    "thread",
                ));
                choices.push(Choice::new(
                    History,
                    "Historique du projet",
                    "⇧ ⌘ H",
                    "history",
                ));
                choices.push(Choice::new(
                    Terminal,
                    "Afficher ou masquer le terminal",
                    "⌃ `",
                    "term",
                ));
                choices.push(Choice::new(
                    ToggleDock,
                    "Fichiers, Git et Kernel",
                    "⇧ ⌘ B",
                    "dock",
                ))
            }
        }
        if let Some(i) = target {
            let c = &self.chats[i];
            choices.push(Choice::new(Rename(i), "Renommer", "", "rename"));
            choices.push(Choice::new(
                Pin(i),
                if c.meta.pinned {
                    "Retirer des favoris"
                } else {
                    "Ajouter aux favoris"
                },
                "⌘ D",
                "pin",
            ));
            if c.run.start.is_none() {
                choices.push(Choice::new(
                    Archive(i),
                    if c.meta.archived {
                        "Restaurer"
                    } else {
                        "Archiver"
                    },
                    "",
                    "archive",
                ))
            }
        }
        let query = fold(pop.input.read(cx).content.trim());
        if !query.is_empty() {
            let mut ranked: Vec<_> = choices
                .into_iter()
                .filter_map(|c| rank(&query, &c.label, &c.detail).map(|score| (score, c)))
                .collect();
            ranked.sort_by_key(|(score, _)| *score);
            return ranked.into_iter().map(|(_, c)| c).collect();
        }
        choices
    }
    pub fn shift_overlay(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(pop) = &self.overlay else { return };
        let n = if matches!(pop.kind, Kind::Finder) {
            if pop.finder.busy {
                return;
            }
            pop.finder.results.rows.len()
        } else {
            self.choices(pop, cx).len()
        };
        if n > 0 {
            let pop = self.overlay.as_mut().unwrap();
            pop.selected = (pop.selected as isize + step).rem_euclid(n as isize) as usize;
            pop.scroll.scroll_to_item(pop.selected);
            cx.notify()
        }
    }
    pub fn confirm_overlay(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(pop) = &self.overlay else { return };
        if pop.input.read(cx).composing() {
            return;
        }
        if matches!(pop.kind, Kind::Finder) {
            self.choose_found(pop.selected, w, cx);
            return;
        }
        if let Kind::Rename(i) = pop.kind {
            let text = pop
                .input
                .read(cx)
                .content
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !text.is_empty() {
                self.chats[i].meta.name = text.chars().take(96).collect();
                self.close_overlay(w, cx)
            }
            return;
        }
        if let Some(choice) = self.choices(pop, cx).get(pop.selected) {
            self.perform(choice.cmd, w, cx)
        }
    }
    fn perform(&mut self, cmd: Command, w: &mut Window, cx: &mut Context<Self>) {
        use Command::*;
        if let HitAt(i) = cmd {
            let Some(pop) = self.overlay.as_ref() else {
                return;
            };
            let Kind::Project(index, _) = pop.kind else {
                return;
            };
            let Some(hit) = pop.hits.get(i) else { return };
            let (path, line) = (hit.path.clone(), hit.line);
            self.close_overlay(w, cx);
            if index == self.index {
                self.open_at(path, line, w, cx)
            }
            return;
        }
        if let (Entry(_) | Back, Some(pop)) = (cmd, &mut self.overlay) {
            let Kind::Menu(i, _) = pop.kind else { return };
            let act = pop.step(cmd);
            if let Some(act) = act {
                self.close_overlay(w, cx);
                self.act(i, act, w, cx)
            }
            cx.notify();
            return;
        }
        self.close_overlay(w, cx);
        match cmd {
            HitAt(_) | Entry(_) | Back => {}
            Tour => self.show_tour(w, cx),
            Setup => self.open_guide(w, cx),
            Browse(starred) => self.find_chats(starred, w, cx),
            Dashboard => self.missions(w, cx),
            Find(text) => self.find_project(text, w, cx),
            Terminal => self.toggle_term(w, cx),
            Inspect => self.show_review(w, cx),
            Peek => self.toggle_peek(w, cx),
            Update => self.update_now(w, cx),
            Material => self.style_mat = !self.style_mat,
            ToChat => self.focus_chat(w, cx),
            History => self.show_history(w, cx),
            Preferences => self.toggle_settings(w, cx),
            Home => self.home(w, cx),
            Open => self.open(&OpenProject, w, cx),
            New => self.new_chat(&NewChat, w, cx),
            Discuss => self.discuss(w, cx),
            Reopen => self.reopen_tab(w, cx),
            ToggleNav => self.toggle_nav(w, cx),
            ToggleDock => self.toggle_dock(w, cx),
            Jump(i) => {
                self.archived = false;
                self.activate(i, w, cx)
            }
            Pin(i) => self.chats[i].meta.pinned = !self.chats[i].meta.pinned,
            Rename(i) => self.rename(i, w, cx),
            Archives => {
                self.archived = true;
                self.sidebar = true;
                if let Some(c) = self.chats.get_mut(self.index) {
                    if w.viewport_size().width < px(1010. + chrome::STRIP) || c.dock.wide {
                        c.show_dock = false
                    }
                }
            }
            Archive(i) => self.archive(i, w, cx),
        }
        cx.notify()
    }
    pub fn overlay_view(&self, w: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let pop = self.overlay.as_ref()?;
        if matches!(pop.kind, Kind::Guide) {
            return Some(self.guide(cx));
        }
        if self.in_control() {
            return Some(self.dashboard(w, cx));
        }
        if matches!(pop.kind, Kind::Finder) {
            return Some(self.finder_layer(pop, w, cx));
        }
        let menu = matches!(pop.kind, Kind::Menu(..));
        let rename = matches!(pop.kind, Kind::Rename(_));
        let mut panel = ui::popover().p(px(6.)).gap_1().w(px(if menu {
            MENU
        } else if rename {
            430.
        } else {
            558.
        }));
        if rename {
            panel = panel.child(label("Renommer la conversation").px_2().pt_2());
        }
        if !menu {
            panel = panel.child(
                row()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .child(ui::icon(if rename { "rename" } else { "search" }, 17.))
                    .child(div().min_w_0().flex_1().child(pop.input.clone()))
                    .child(ui::keycap("Échap")),
            );
        }
        if rename {
            panel = panel.child(
                row()
                    .justify_end()
                    .gap_2()
                    .child(
                        btn("Annuler").on_click(cx.listener(|s, _, w, cx| s.close_overlay(w, cx))),
                    )
                    .child(
                        button("Enregistrer", 0xbdeeff)
                            .bg(rgb(ICE))
                            .text_color(rgb(0x06141c))
                            .on_click(cx.listener(|s, _, w, cx| s.confirm_overlay(w, cx))),
                    ),
            )
        } else {
            let items = self.choices(pop, cx);
            let count = items.len();
            if matches!(pop.kind, Kind::Project(..)) && pop.hint != "Recherche…" {
                panel = panel.child(label(pop.hint.clone()).px_2())
            }
            let mut list = col()
                .id("command-items")
                .when(!menu, |d| d.max_h(px(288.)))
                .when(menu, |d| d.max_h(w.viewport_size().height - px(28.)))
                .track_scroll(&pop.scroll)
                .overflow_y_scroll();
            if matches!(pop.kind, Kind::Project(..)) && pop.hint == "Recherche…" {
                list = list.child(
                    row()
                        .gap_2()
                        .px_2()
                        .py_3()
                        .child(ui::orb())
                        .child(label("Recherche dans le projet…")),
                );
            } else if items.is_empty() {
                list = list.child(
                    col()
                        .p_5()
                        .items_center()
                        .gap_1()
                        .child(ui::glyph("search-two-tone", 26., ICE))
                        .child("Aucun résultat")
                        .child(label(if matches!(pop.kind, Kind::Project(..)) {
                            "Recherche locale · hors fichiers ignorés dans Git"
                        } else {
                            "Essaie un nom de projet ou une action comme « Réglages »."
                        })),
                )
            }
            for (i, item) in items.into_iter().enumerate() {
                let cmd = item.cmd;
                if item.rule {
                    let line = div().h(px(1.)).bg(rgba(0xffffff12));
                    list = list.child(line.mx_2().my(px(4.)).flex_shrink_0())
                }
                list = list.child(
                    row()
                        .id(("command", i))
                        .group(lunicons::GROUP)
                        .cursor_pointer()
                        .flex_shrink_0()
                        .h(px(if menu { 32. } else { 36. }))
                        .text_size(px(if menu { 13. } else { 14. }))
                        .px_2()
                        .gap_2()
                        .rounded_md()
                        .when(i == pop.selected, |d| d.text_color(rgb(0xd0f1ff)))
                        .child(motion::menu_cursor(i == pop.selected))
                        .on_mouse_move(cx.listener(move |s, _, _, cx| {
                            if let Some(pop) = &mut s.overlay
                                && pop.selected != i
                            {
                                pop.selected = i;
                                cx.notify();
                            }
                        }))
                        .when(!item.icon.is_empty(), |d| {
                            d.child(lunicons::control(item.icon, 16., DIM, i == pop.selected))
                        })
                        .child(div().flex_1().truncate().child(item.label))
                        .child(
                            if item.detail.contains(['⌘', '⌃']) || item.detail.starts_with("Ctrl+")
                            {
                                ui::keycap(item.detail)
                            } else {
                                label(item.detail).max_w(px(180.)).truncate()
                            },
                        )
                        .when(item.more, |d| d.child(ui::glyph("right", 13., DIM)))
                        .on_click(cx.listener(move |s, _, w, cx| s.perform(cmd, w, cx))),
                )
            }
            panel = panel.child(list);
            if !menu {
                panel = panel.child(
                    row()
                        .justify_between()
                        .px_2()
                        .py_1()
                        .border_t_1()
                        .border_color(rgba(0xffffff12))
                        .pt_2()
                        .child(label(format!(
                            "{} résultat{}",
                            count,
                            if count > 1 { "s" } else { "" }
                        )))
                        .child(
                            row()
                                .gap_1()
                                .child(ui::keycap("↑"))
                                .child(ui::keycap("↓"))
                                .child(label("Naviguer").mr_2())
                                .child(ui::keycap("↵"))
                                .child(label("Choisir")),
                        ),
                )
            }
        }
        Some(self.overlay_shell(pop, panel, w, cx))
    }
    fn overlay_shell(&self, pop: &Overlay, panel: Div, w: &Window, cx: &mut Context<Self>) -> Div {
        let menu = matches!(pop.kind, Kind::Menu(..));
        let rename = matches!(pop.kind, Kind::Rename(_));
        let mut layer = div().absolute().inset_0().size_full().flex().flex_col();
        let shade = div()
            .id("modal-shade")
            .absolute()
            .inset_0()
            .size_full()
            .occlude()
            .when(!menu, |d| d.bg(rgba(0x00000080)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    cx.stop_propagation();
                    s.close_overlay(w, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|s, _, w, cx| {
                    cx.stop_propagation();
                    s.close_overlay(w, cx)
                }),
            );
        layer = layer.child(if menu || !motion::active(w) {
            shade.into_any_element()
        } else {
            shade
                .with_animation(
                    "palette-shade",
                    Animation::new(Duration::from_millis(155)).with_easing(motion::ease),
                    |el, t| el.opacity(t),
                )
                .into_any_element()
        });
        if let Kind::Menu(_, p) = pop.kind {
            let lines = pop.entries();
            let rules = lines.iter().filter(|l| l.rule).count();
            let tall = px(lines.len() as f32 * 32. + rules as f32 * 9. + 24.);
            layer = layer
                .pl(p.x.min(w.viewport_size().width - px(MENU + 12.)))
                .pt(p.y.min(w.viewport_size().height - tall).max(px(8.)))
        } else {
            layer = layer
                .items_center()
                .pt(px((f32::from(w.viewport_size().height) * 0.15).min(135.)))
        }
        layer.child(motion::appear(
            panel,
            if rename {
                "rename-enter"
            } else {
                "palette-enter"
            },
            155,
            5.,
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::layout;
    #[test]
    fn keeps_composer_usable() {
        for width in (810..1900).step_by(5) {
            let (show, l, r) = layout(width as f32, true, true, 410., 620.);
            let center = width as f32 - r - 16. - if show { l + 16. } else { 0. };
            assert!(center >= 448.);
            assert_eq!(show, width >= 1010);
        }
    }
}

#[cfg(test)]
mod search_tests {
    use super::{fold, rank};
    #[test]
    fn accents_and_normalization() {
        assert_eq!(fold("RE\u{301}GLAGES"), fold("Réglages"));
        assert_eq!(fold("ÇA, ÉTÉ 🪐"), "ca, ete 🪐");
    }
    #[test]
    fn priority_and_multi_term() {
        assert_eq!(rank("reglages", "Réglages", ""), Some(0));
        assert!(rank("git", "Git · revue", "") < rank("git", "Notes Git", ""));
        assert!(rank("git", "Notes Git", "") < rank("git", "Notes", "Git"));
        assert!(rank("aurora verif", "Vérifier le rendu", "Aurora").is_some());
        assert!(rank("aurora verif", "Vérifier le rendu", "Orion").is_none());
    }
}

struct Hit {
    path: PathBuf,
    line: usize,
    preview: String,
}
fn project_search(
    root: &Path,
    query: &str,
    text: bool,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<(Vec<Hit>, bool), String> {
    use std::{sync::atomic::Ordering, time::Instant};
    let q = fold(query.trim());
    if q.len() > 256 {
        return Err("Recherche limitée à 256 octets".into());
    }
    if q.is_empty() && text {
        return Ok((vec![], false));
    }
    let files = if let Ok(bytes) = git::git(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        None,
    ) {
        bytes
            .split(|&v| v == 0)
            .filter_map(|v| std::str::from_utf8(v).ok())
            .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
            .map(PathBuf::from)
            .collect::<Vec<_>>()
    } else {
        if root.join(".git").exists() {
            return Err("Inventaire Git indisponible ou trop grand".into());
        }
        let mut files = vec![];
        let mut stack = vec![PathBuf::new()];
        let mut budget = 10000;
        while let Some(dir) = stack.pop() {
            let Ok(list) = std::fs::read_dir(root.join(&dir)) else {
                continue;
            };
            for e in list.flatten() {
                if budget == 0 || stop.load(Ordering::Relaxed) {
                    return Err("Projet trop grand ou recherche interrompue".into());
                }
                budget -= 1;
                let name = e.file_name();
                let Some(n) = name.to_str() else { continue };
                if n.starts_with('.')
                    || matches!(n, "node_modules" | "target" | "dist" | "build")
                    || n.chars().any(char::is_control)
                {
                    continue;
                }
                let Ok(t) = e.file_type() else { continue };
                let path = dir.join(n);
                if t.is_dir() {
                    stack.push(path)
                } else if t.is_file() {
                    files.push(path)
                }
            }
        }
        files
    };
    let mut found = vec![];
    let mut partial = false;
    let start = Instant::now();
    let mut size = 0;
    for (i, path) in files.into_iter().enumerate() {
        if stop.load(Ordering::Relaxed)
            || i >= 10000
            || start.elapsed() > Duration::from_secs(2)
            || size > 32 * 1024 * 1024
        {
            partial = true;
            break;
        }
        if !text {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if let Some(score) =
                rank(&q, &name, &path.to_string_lossy()).or_else(|| q.is_empty().then_some(0))
            {
                found.push((
                    score,
                    Hit {
                        path,
                        line: 0,
                        preview: String::new(),
                    },
                ));
            }
            continue;
        }
        let Ok(src) = disk::load(root, &path) else {
            continue;
        };
        size += src.len();
        for (line, l) in src.lines().enumerate() {
            if fold(l).contains(&q) {
                found.push((
                    0,
                    Hit {
                        path: path.clone(),
                        line: line + 1,
                        preview: l.trim().chars().take(130).collect(),
                    },
                ));
                if found.len() >= 100 {
                    partial = true;
                    break;
                }
            }
        }
        if partial {
            break;
        }
    }
    found.sort_by_key(|(score, _)| *score);
    partial |= found.len() > 100;
    Ok((
        found.into_iter().take(100).map(|(_, h)| h).collect(),
        partial,
    ))
}
impl Drop for Overlay {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed)
    }
}
impl Desk {
    pub fn find_project(&mut self, text: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.chats.get(self.index).is_none_or(|c| c.dormant) {
            return;
        }
        self.close_overlay(w, cx);
        self.open_overlay(Kind::Project(self.index, text), w, cx);
        self.refresh_search(cx);
    }
    fn refresh_search(&mut self, cx: &mut Context<Self>) {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let Some(pop) = &mut self.overlay else { return };
        if matches!(pop.kind, Kind::Finder) {
            self.search_threads(cx);
            return;
        }
        let Kind::Project(index, text) = pop.kind else {
            return;
        };
        pop.cancel.store(true, Ordering::Relaxed);
        pop.cancel = Arc::new(AtomicBool::new(false));
        let cancel = pop.cancel.clone();
        let job_cancel = cancel.clone();
        let q = pop.query.to_string();
        pop.hits.clear();
        pop.hint = "Recherche…".into();
        let root = self.chats[index].path.clone();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |desk, cx| {
            bg.timer(Duration::from_millis(115)).await;
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let result = bg
                .spawn(async move { project_search(&root, &q, text, &job_cancel) })
                .await;
            let _ = desk.update(cx, |s, cx| {
                if let Some(pop) = s
                    .overlay
                    .as_mut()
                    .filter(|p| Arc::ptr_eq(&p.cancel, &cancel))
                {
                    pop.hint = match result {
                        Err(e) => e,
                        Ok((hits, partial)) => {
                            pop.hits = hits;
                            if partial {
                                "Résultats partiels · affine la recherche"
                            } else if text {
                                "Texte sur disque · fichiers UTF-8 ≤ 256 Kio"
                            } else {
                                "Ouvrir rapidement"
                            }
                            .into()
                        }
                    };
                    cx.notify()
                }
            });
        })
        .detach()
    }
}

// No session text, project paths or commands are sent to Notification Center.
pub fn notify(permission: bool) {
    let body = if permission {
        "Une autorisation ponctuelle est en attente."
    } else {
        "Un agent a terminé son tour."
    };
    post(body.into())
}
pub fn post(body: String) {
    // It goes through XML on Windows.
    let body = body.replace(['<', '>', '&', '"', '\''], " ");
    let _ = std::thread::Builder::new()
        .name("desktop-notice".into())
        .spawn(move || {
            #[cfg(windows)]
            let _ = native::notify(&body);
            #[cfg(target_os = "macos")]
            let _ = std::process::Command::new("/usr/bin/osascript")
                // The text is an argument, never a part of the script.
                .args(["-e", "on run argv"])
                .args([
                    "-e",
                    "display notification (item 1 of argv) with title \"Unharnessed Perso\"",
                ])
                .args(["-e", "end run", &body])
                .status();
        });
}
impl Desk {
    pub fn missions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let was = self.in_control();
        self.close_overlay(w, cx);
        if !was {
            self.open_overlay(Kind::Control, w, cx)
        }
    }
    pub fn dim_stage(&self) -> bool {
        self.overlay
            .as_ref()
            .is_some_and(|p| !matches!(p.kind, Kind::Menu(..)))
    }
    pub fn in_control(&self) -> bool {
        matches!(self.overlay.as_ref().map(|o| o.kind), Some(Kind::Control))
    }
    fn dashboard(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let mut tasks = self
            .chats
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.meta.archived)
            .collect::<Vec<_>>();
        tasks.sort_by_key(|(_, c)| (c.run.permission.is_none(), c.run.start.is_none(), !c.unread));
        let empty = tasks.is_empty();
        let running = tasks.iter().filter(|(_, c)| c.run.start.is_some()).count();
        let ask = tasks
            .iter()
            .filter(|(_, c)| c.run.permission.is_some())
            .count();
        let mut list = col()
            .id("mission-list")
            .overflow_y_scroll()
            .min_h_0()
            .max_h(w.viewport_size().height - px(208.))
            .gap_2();
        if empty {
            list = list.child(
                col()
                    .items_center()
                    .py_5()
                    .gap_2()
                    .child(
                        row()
                            .rounded(px(11.))
                            .size(px(44.))
                            .justify_center()
                            .mb_1()
                            .bg(rgba(0x86defc0f))
                            .child(ui::glyph("layers", 23., ICE)),
                    )
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Aucune conversation ouverte"),
                    )
                    .child(label(
                        "Retrouve ici les agents en cours et les demandes d’autorisation.",
                    ))
                    .child(
                        icon_btn("Ouvrir un projet", "folder", 0x12212a)
                            .mt_2()
                            .rounded_lg()
                            .bg(rgb(ICE))
                            .text_color(rgb(0x12212a))
                            .hover(|d| d.bg(rgb(0xa6e7ff)))
                            .on_click(cx.listener(|s, _, w, cx| s.perform(Command::Open, w, cx))),
                    ),
            );
        }
        for (i, c) in tasks {
            let u = &c.run.usage;
            let mut stats = Vec::new();
            if let Some((used, cap)) = u.context {
                stats.push(format!(
                    "{} / {} jetons",
                    timeline::number(used),
                    timeline::number(cap)
                ));
            }
            if let Some(cost) = u.cost {
                stats.push(format!(
                    "{}{}",
                    if u.billed { "" } else { "≈ " },
                    timeline::money(cost)
                ));
            }
            if c.run.actions > 0 {
                stats.push(timeline::actions(c.run.actions));
            }
            if c.queue.len() > 0 {
                stats.push(format!("{} en file", c.queue.len()));
            }
            let (status, ink) = if c.run.permission.is_some() {
                ("Accord requis", 0xffcc92)
            } else if c.dormant {
                ("En veille", DIM)
            } else if c.run.start.is_some() {
                (c.status, ICE)
            } else if c.status == "Prêt" {
                (c.status, 0x98d6bb)
            } else {
                (c.status, DIM)
            };
            let path = c.path.display().to_string();
            let mut card = col()
                .id(("mission", i))
                .gap_1()
                .rounded(px(11.))
                .flex_shrink_0()
                .p_3()
                .bg(rgba(0xffffff07))
                .border_1()
                .border_color(rgba(0xffffff0d))
                .child(
                    row()
                        .gap_2()
                        .child(ui::glyph("folder", 15., DIM))
                        .child(label(project(&c.path)).text_color(rgb(TEXT)).truncate())
                        .when(!c.git.branch.is_empty(), |d| {
                            d.child(ui::glyph("branch6", 13., DIM))
                                .child(label(c.git.branch.clone()).min_w_0().truncate())
                        })
                        .child(div().flex_1())
                        .child(div().size(px(6.)).rounded_full().bg(rgb(ink)))
                        .child(label(status).text_color(rgb(ink))),
                )
                .child(
                    row()
                        .gap_2()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .flex_1()
                                .font_weight(FontWeight::MEDIUM)
                                .child(c.title()),
                        )
                        .child(
                            icon_btn("Rejoindre", "external", ICE)
                                .text_color(rgb(ICE))
                                .py_1()
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.close_overlay(w, cx);
                                    s.activate(i, w, cx)
                                })),
                        ),
                )
                .child(
                    label(short_path(&c.path))
                        .id(("mission-path", i))
                        .truncate()
                        .tooltip(move |_, cx| cx.new(|_| PathTip(path.clone())).into()),
                )
                .when(!stats.is_empty() || !c.dormant, |d| {
                    d.child(
                        row()
                            .gap_2()
                            .mt_1()
                            .border_t_1()
                            .border_color(rgba(0xffffff0e))
                            .pt_1()
                            .child(label(stats.join("  ·  ")).truncate().min_w_0().flex_1())
                            .when(!c.dormant, |d| {
                                d.child(
                                    icon_btn("Nouveau worktree", "plus", DIM)
                                        .text_color(rgb(0xcacace))
                                        .py_1()
                                        .on_click(cx.listener(move |s, _, w, cx| {
                                            s.close_overlay(w, cx);
                                            s.activate(i, w, cx);
                                            s.new_tree(w, cx)
                                        })),
                                )
                            }),
                    )
                });
            if self
                .chats
                .iter()
                .enumerate()
                .any(|(j, o)| j != i && o.path == c.path && o.run.start.is_some())
            {
                card = card
                    .child(label("Dossier partagé avec un agent actif").text_color(rgb(0xffcc92)))
            }
            list = list.child(card.children(c.permission_view(i, cx)))
        }
        let panel = ui::popover()
            .w(px(if empty { 490. } else { 646. }))
            .p_4()
            .pt_3()
            .gap_3()
            .child(
                row()
                    .gap_2()
                    .when(!empty, |d| d.child(ui::glyph("layers", 18., ICE)))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Mission Control"),
                    )
                    .child(div().flex_1())
                    .when(running > 0, |d| {
                        d.child(label(format!("{running} en cours")))
                    })
                    .when(ask > 0, |d| {
                        d.child(label(format!("{ask} à valider")).text_color(rgb(0xffcc92)))
                    })
                    .child(
                        ui::action("close", "Fermer  Échap")
                            .size(px(27.))
                            .on_click(cx.listener(|s, _, w, cx| s.close_overlay(w, cx))),
                    ),
            )
            .child(list)
            .child(
                row()
                    .border_t_1()
                    .border_color(rgba(0xffffff14))
                    .pt_3()
                    .gap_2()
                    .child(
                        label(if sys::WINDOWS {
                            "Notifications Windows pour cette session"
                        } else {
                            "Notifications macOS pour cette session"
                        })
                        .flex_1(),
                    )
                    .child(ui::toggle(self.notify).on_click(cx.listener(|s, _, _, cx| {
                        s.notify = !s.notify;
                        cx.notify()
                    }))),
            );
        col()
            .absolute()
            .inset_0()
            .size_full()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("mission-dim")
                    .absolute()
                    .inset_0()
                    .size_full()
                    .occlude()
                    .bg(rgba(0x00000088))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|s, _, w, cx| {
                            cx.stop_propagation();
                            s.close_overlay(w, cx)
                        }),
                    ),
            )
            .child(motion::appear(panel, "missions-in", 160, 5.))
    }
}

#[cfg(test)]
mod project_tests {
    use super::project_search;
    #[test]
    fn scope_and_utf8() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("voix.txt"), "un\nÉté 🪐").unwrap();
        std::fs::write(root.join(".hidden"), "été").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("voix.txt"), root.join("link")).unwrap();
        let stop = Default::default();
        let (hits, _) = project_search(root, "ete", true, &stop).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 2);
        assert_eq!(
            project_search(root, "voix", false, &stop).unwrap().0.len(),
            1
        );
    }
}

impl Desk {
    pub fn open_guide(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(w, cx);
        self.open_overlay(Kind::Guide, w, cx)
    }
}
