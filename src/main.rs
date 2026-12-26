// A window alone, without a console behind it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod access;
mod agent;
mod branches;
mod cell;
mod chrome;
mod cli;
mod clipboard;
mod composer;
#[cfg(debug_assertions)]
mod demo;
mod details;
mod dictation;
#[cfg_attr(windows, path = "windows/digits.rs")]
mod digits;
#[cfg_attr(windows, path = "windows/disk.rs")]
mod disk;
mod dock;
mod editor;
mod engine;
mod field;
mod files;
mod git;
mod glacier;
#[cfg_attr(windows, path = "windows/glass.rs")]
mod glass;
mod history;
mod home;
mod icons;
mod inbox;
mod links;
#[cfg(test)]
mod live;
mod look;
mod lunicons;
mod markdown;
mod menu;
mod models;
mod motion;
#[cfg(windows)]
#[path = "windows/native.rs"]
mod native;
mod navigation;
mod orb;
mod peek;
mod permission;
mod picker;
mod pictures;
mod pill;
mod pr;
mod preferences;
mod queue;
mod quota;
mod review;
mod scenes;
mod search;
mod setup;
mod shortcuts;
mod stream;
mod suggest;
mod surfaces;
mod switching;
mod sys;
mod team;
mod terminal;
mod theme;
mod threads;
mod timeline;
mod turn;
mod ui;
mod update;
mod workspace;
use agent::{Agent, Event, Input};
use gpui::{prelude::*, *};
use look::{ACCENT as ICE, BG as NIGHT, MUTED as DIM, RAISED as PANEL, TEXT};
use std::{
    path::PathBuf,
    sync::mpsc::{Receiver, channel},
    time::Duration,
};
const EDGE: u32 = 0x38383a;
const SELECT: u32 = look::RAISED_2;
actions!(
    atelier,
    [
        GoBack,
        GoNext,
        RollNext,
        RollPrev,
        PauseField,
        ChooseModel,
        QueuePrompt,
        ChangeGlass,
        BottomThread,
        Tab1,
        Tab2,
        Tab3,
        Tab4,
        Tab5,
        Tab6,
        Tab7,
        Tab8,
        Tab9,
        GlacierBack,
        GlacierNext,
        SendPrompt,
        Quit,
        OpenProject,
        NewChat,
        Dismiss,
        Complete,
        Palette,
        FindChats,
        ToggleFavorite,
        NextThread,
        PrevThread,
        CloseView,
        ReopenView,
        ToggleNav,
        ToggleDock,
        SaveCode,
        Settings,
        ToggleTerm,
        ZoomTerm,
        FocusChat,
        ShowHistory,
        ShowReview,
        TogglePeek,
        AimPermission,
        NextChange,
        Missions,
        FindProject,
        QuickFile,
        PreviousChange,
        BackChoice,
        FindSetting,
        PageOne,
        PageTwo,
        PageThree,
        PageFour,
        PageFive,
        PageSix,
        PageSeven,
        PageEight
    ]
);
struct Chat {
    pill: pill::State,
    pr: pr::State,
    next: suggest::Next,
    facts: details::Facts,
    facts_job: Option<Receiver<details::Facts>>,
    pictures: std::collections::HashMap<usize, Vec<pictures::Attachment>>,
    steering: Vec<queue::Steer>,
    steers: u64,
    redirected: std::collections::HashSet<usize>,
    wishes: std::collections::VecDeque<(String, String)>,
    horizon: motion::Slide<460>,
    reload_auth: bool,
    run: timeline::Run,
    queue: queue::Queue,
    meta: workspace::Meta,
    team: team::Team,
    dormant: bool,
    markup: markdown::Cache,
    copied: Option<(usize, Option<usize>, std::time::Instant)>,
    away: bool,
    unread: bool,
    /// Marked as unread by hand: being on screen does not undo it.
    held: bool,
    /// Role that takes over once the agent is free.
    heir: Option<team::Role>,
    /// The agent still runs with its previous access.
    access_due: bool,
    menu: picker::Menu,
    thinking: Option<(usize, std::time::Instant)>,
    timings: std::collections::HashMap<usize, Duration>,
    expanded_rows: std::collections::HashSet<usize>,
    show_dock: bool,
    dock: dock::State,
    cells: std::collections::HashMap<String, cell::Cell>,
    draft: composer::Draft,
    saved_id: String,
    history: Option<Result<Vec<agent::Saved>, String>>,
    browsing: bool,
    config: serde_json::Value,
    picker: Option<&'static str>,
    path: PathBuf,
    agent: Agent,
    log: Vec<(&'static str, String)>,
    stream: stream::Stream,
    status: &'static str,
    editor: Entity<editor::TextInput>,
    pub search_passage: Option<search::Passage>,
    located: Option<(usize, std::time::Instant)>,
    thread: timeline::Thread,
    peek: peek::Peek,
    permit_focus: [FocusHandle; 2],
    git: git::Review,
    review: review::State,
    changes: Option<Receiver<git::Review>>,
}
impl Chat {
    fn finish_thought(&mut self) {
        if let Some((i, t)) = self.thinking.take() {
            self.timings.insert(i, t.elapsed());
        }
    }

    fn poll(&mut self, idx: usize, cx: &mut Context<Desk>) -> bool {
        let mut dirty = self.dock.poll();
        if self
            .run
            .copied
            .is_some_and(|(_, _, t)| t.elapsed() > Duration::from_millis(1300))
        {
            self.run.copied = None;
            dirty = true;
        }
        if self
            .copied
            .is_some_and(|(_, _, time)| time.elapsed() > Duration::from_millis(1300))
        {
            self.copied = None;
            dirty = true;
        }
        if self
            .located
            .is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(3))
        {
            self.located = None;
            dirty = true;
        }
        let away = self.thread.away();
        if away != self.away {
            self.away = away;
            dirty = true;
        }
        if let Some(g) = self.changes.as_ref().and_then(|r| r.try_recv().ok()) {
            self.git = g;
            self.changes = None;
            dirty = true;
        }
        // Yield between batches of a long replay so input and paints can run.
        for _ in 0..256 {
            let Ok(ev) = self.agent.rx.try_recv() else {
                break;
            };
            dirty = true;
            if matches!(
                ev,
                Event::Text(..) | Event::Call(..) | Event::Done(_) | Event::Error(_)
            ) {
                self.finish_thought();
            }
            if matches!(ev, Event::Done(_) | Event::Error(_)) {
                self.run.permission = None;
                self.close_peek();
                self.cells.values_mut().for_each(cell::Cell::settle);
            }
            match ev {
                Event::Plan(steps) => self.run.update_plan(steps),
                Event::Review(report) => {
                    self.review.receive(report, idx, cx);
                    self.read_facts()
                }
                Event::Permission(q) => {
                    if self.status == "En cours" {
                        self.close_peek();
                        self.run.permission = Some(q);
                        self.browsing = false;
                    } else {
                        let _ = self.agent.tx.send(Input::Decision(q.token, false));
                    }
                    continue;
                }
                Event::Commands(v) => {
                    self.draft.commands = v;
                    continue;
                }
                Event::Usage(v) => {
                    if v.context.is_none() && v.cost.is_none() {}
                    self.draft.usage = v.context;
                    self.run.usage = v;
                    continue;
                }
                Event::Kernel(v) => {
                    self.dock.update(v);
                    continue;
                }
                Event::Tail(id, text) => {
                    if self.dock.selected.as_ref() == Some(&id) {
                        self.dock.tail = text
                    }
                    continue;
                }
                Event::History(rows) => {
                    self.history = Some(rows);
                    continue;
                }
                Event::Thinking(true) => {
                    if self.status == "En cours" && self.thinking.is_none() {
                        self.thinking = Some((self.log.len(), std::time::Instant::now()));
                        self.log.push(("Réflexion", String::new()));
                    }
                }
                Event::Thinking(false) => self.finish_thought(),
                Event::Thought(t, id) => self.stream.thought(&mut self.log, t, id),
                Event::User(text) => {
                    if self.status == "Reprise…" {
                        self.say(text, vec![])
                    }
                }
                Event::Picture(path) => {
                    if self.status == "Reprise…" {
                        if !matches!(self.log.last(), Some(("Vous", _))) {
                            self.say(String::new(), vec![]);
                        }
                        let list = self.pictures.entry(self.log.len() - 1).or_default();
                        list.push(pictures::Attachment::new(path));
                    }
                }
                Event::Steered(token, ok) => self.steered(token, ok),
                Event::SteerRead => self.steer_read(),
                Event::Ready(opts, id, file) => {
                    // A replayed call without a result belonged to a process that is gone.
                    if self.status == "Reprise…" {
                        self.cells.values_mut().for_each(cell::Cell::settle);
                    }
                    models::learn(&opts);
                    if self.shared() {
                        self.saved_id = id.clone();
                        self.config = opts;
                        self.meta.interrupted = false;
                        self.status = "Prêt";
                        self.joined(&id, file);
                        if let Some(passage) = self.search_passage.take() {
                            self.seek_passage(&passage);
                        }
                        continue;
                    }
                    if file.is_some() {
                        self.meta.file = file;
                    }
                    self.saved_id = id;
                    self.config = opts;
                    self.meta.interrupted = false;
                    if let Some(passage) = self.search_passage.take() {
                        self.seek_passage(&passage);
                    }
                    self.status = "Prêt"
                }
                Event::Config(opts) => {
                    models::learn(&opts);
                    self.config = opts;
                    self.remember_choice();
                }
                Event::ReplayEnd(state, error) => {
                    if self.status == "Reprise…" {
                        match state.as_str() {
                            "failed" => self.log.push((
                                "Erreur",
                                if error.is_empty() {
                                    "Échec du tour précédent".into()
                                } else {
                                    error
                                },
                            )),
                            "cancelled" => self.log.push(("Activité", "Interrompu".into())),
                            _ => {}
                        }
                    }
                }
                Event::Done(end) => {
                    if self.run.start.is_some() && end != agent::End::Setting {
                        let end = if self.status == "Arrêt…" {
                            agent::End::Cancelled
                        } else {
                            end
                        };
                        self.run.finish(end, self.log.len().saturating_sub(1));
                        self.status = "Prêt";
                        self.meta.touched = pill::now();
                        self.settle_steers();
                        if self.handed_over(end) {
                            self.refresh();
                            continue;
                        }
                        self.queue.finish(end, std::time::Instant::now());
                    }
                    self.status = "Prêt";
                    self.refresh()
                }
                Event::Error(s) => {
                    self.settle_steers();
                    self.search_passage = None;
                    self.browsing = false;
                    if self.shared() {
                        if self.restart_lost() {
                            break;
                        }
                        self.meta.interrupted |= self.run.start.is_some();
                        self.dropped(s);
                        continue;
                    }
                    self.status = "Déconnecté";
                    self.meta.interrupted |= self.run.start.is_some();
                    self.queue.pause();
                    self.log.push(("Erreur", s));
                    self.run.finish(agent::End::Failed, self.log.len() - 1);
                }
                Event::Call(id, title, code) => {
                    let key = format!("{}:{id}", self.log.len());
                    self.run.keys.insert(id, key.clone());
                    self.log.push(("Cellule", key.clone()));
                    self.run.actions += 1;
                    self.cells.insert(
                        key,
                        cell::Cell {
                            title,
                            code,
                            started: self.run.start.map(|_| std::time::Instant::now()),
                            ..Default::default()
                        },
                    );
                }
                Event::Progress(id, status, output) => {
                    if let Some(key) = self.run.keys.get(&id) {
                        if let Some(cell) = self.cells.get_mut(key) {
                            if status == "failed" && cell.running() {
                                self.run.failed += 1
                            }
                            cell.update(status, output)
                        }
                    }
                }
                Event::Tool(s) => self.log.push(("Activité", s)),
                Event::Fault(s) => {
                    self.pill.limit = pill::limit(&s, pill::now());
                    self.log.push(("Erreur", s))
                }
                Event::Text(s, id) => self.stream.text(&mut self.log, s, id),
            }
        }
        let hint = if self.run.permission.is_some() {
            "Écris pour refuser et rediriger l’agent".to_owned()
        } else if self.next_message().is_some() {
            // The suggestion is drawn in its place.
            String::new()
        } else if self.speaker().is_plain() {
            "Demande ce que tu veux. @ rôles et fichiers, / commandes".to_owned()
        } else {
            format!("Demander à {}…", self.speaker().name)
        };
        dirty |= self.poll_facts() | self.tick_limit();
        dirty |= self.editor.update(cx, |v, _| v.set_hint(hint));
        dirty |= self.tick_access();
        dirty |= self.grant();
        dirty |= self.succeed();
        dirty | self.tick_queue()
    }
}
struct Desk {
    scenes: scenes::Scenes,
    /// A window that shows a detached thread, without the sidebar.
    solo: bool,
    places: inbox::Places,
    origins: threads::Origins,
    voice: Option<dictation::Session>,
    pill_motion: std::cell::RefCell<pill::Motion>,
    details: bool,
    details_over: bool,
    quota: quota::Hover,
    card_shown: std::cell::Cell<bool>,
    viewer: Option<pictures::Viewer>,
    models: Option<models::Panel>,
    access: access::Access,
    access_menu: access::Menu,
    models_closed: Option<std::time::Instant>,
    #[cfg(debug_assertions)]
    demo_orbs: bool,
    style_mat: bool,
    consent: Option<(usize, u64, bool)>,
    route: switching::Route,
    grow: motion::Slide<160>,
    sizing: Option<(usize, u32, u32)>,
    welcome: Entity<editor::TextInput>,
    recents_open: bool,
    recent_choice: usize,
    tabs: Vec<usize>,
    closed_tabs: chrome::ClosedTabs,
    by_status: bool,
    field_paused: bool,
    tour: Option<glacier::Tour>,
    /// The button was pressed while an agent was at work.
    updating: bool,
    auto_update: bool,
    quota_alerts: bool,
    /// Whether a likely message is offered in the empty draft.
    suggest: bool,
    cli: Option<PathBuf>,
    setup_note: Option<String>,
    notify: bool,
    settings: Option<preferences::Panel>,
    confirming: bool,
    store: workspace::Store,
    left: f32,
    right: f32,
    drag: Option<navigation::Drag>,
    collapsed: std::collections::HashSet<PathBuf>,
    overlay: Option<navigation::Overlay>,
    archived: bool,
    nav_scroll: ScrollHandle,
    focus_glow: motion::Slide<185>,
    stage_title: motion::Slide<145>,
    nav_slide: motion::Slide,
    dock_slide: motion::Slide,
    dock_size: motion::Width,
    choosing: bool,
    sidebar: bool,
    recent: Vec<PathBuf>,
    chats: Vec<Chat>,
    index: usize,

    focus: FocusHandle,
}
/// Shadow GPUI's constructors: every colour follows the chosen theme.
fn rgb(hex: u32) -> Rgba {
    gpui::rgb(theme::tone(hex))
}
fn rgba(hex: u32) -> Rgba {
    gpui::rgba(theme::tone(hex >> 8) << 8 | hex & 255)
}
fn col() -> Div {
    div().flex().flex_col()
}
fn row() -> Div {
    div().flex().items_center()
}
fn label(s: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(DIM))
        .child(s.into())
}
fn btn(s: &'static str) -> Stateful<Div> {
    button(s, 0x303034)
}
fn icon_btn(s: &'static str, key: &'static str, ink: u32) -> Stateful<Div> {
    icon_label(s, ui::glyph(key, 14., ink))
}
fn icon_label(s: &'static str, icon: impl IntoElement) -> Stateful<Div> {
    row()
        .id(s)
        .group(lunicons::GROUP)
        .cursor_pointer()
        .flex_shrink_0()
        .rounded_md()
        .px_2()
        .py_2()
        .gap_1()
        .text_size(px(13.))
        .child(motion::surface(6., 0x303034, None))
        .child(icon)
        .child(s)
}
fn button(s: &'static str, hover_color: u32) -> Stateful<Div> {
    div()
        .id(s)
        .group(lunicons::GROUP)
        .cursor_pointer()
        .rounded_md()
        .px_3()
        .py_2()
        .text_size(px(13.))
        .child(motion::surface(6., hover_color, None))
        .child(shortcuts::hint(s))
}
impl Desk {
    fn open(&mut self, _: &OpenProject, w: &mut Window, cx: &mut Context<Self>) {
        self.recents_open = false;
        self.select_paths(None, w, cx);
    }

    // Never run an AppKit modal loop inside a GPUI event callback. The animation
    // and ACP timers must be able to update the view while the picker is open.
    fn select_paths(&mut self, target: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        self.choosing = true;
        let files = target.is_some();
        let result = cx.prompt_for_paths(PathPromptOptions {
            files,
            directories: !files,
            multiple: files,
            prompt: Some(if files { "Joindre" } else { "Ouvrir le projet" }.into()),
        });
        cx.spawn_in(w, async move |desk, cx| {
            let response = result.await;
            let _ = desk.update_in(cx, |s, w, cx| {
                s.choosing = false;
                cx.notify();
                let paths = match response {
                    Ok(Ok(Some(paths))) => paths,
                    Ok(Ok(None)) => {
                        return;
                    }
                    err => {
                        eprintln!("Sélection impossible : {err:?}");
                        return;
                    }
                };
                if let Some(index) = target {
                    let Some(c) = s.chats.get_mut(index) else {
                        return;
                    };
                    c.draft.attach_files(paths);
                    if s.index == index && !c.browsing {
                        w.focus(&c.editor.focus_handle(cx));
                    }
                } else if let Some(dir) = paths.into_iter().find(|p| p.is_dir()) {
                    s.add(dir, w, cx);
                }
            });
        })
        .detach();
    }
    fn can_pick(&self, w: &Window, cx: &App) -> bool {
        self.overlay.is_some()
            || self
                .chats
                .get(self.index)
                .is_some_and(|c| c.editor.focus_handle(cx).is_focused(w))
    }
    fn focus_chat(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(w, cx);
        if self.index == usize::MAX {
            w.focus(&self.welcome.focus_handle(cx));
            cx.notify();
            return;
        }
        if let Some(c) = self.chats.get_mut(self.index).filter(|c| !c.dormant) {
            c.browsing = false;
            c.peek.focused = false;
            c.dismiss(cx);
            w.focus(&c.editor.focus_handle(cx));
            cx.notify()
        }
    }
    fn show_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(w, cx);
        let Some(c) = self.chats.get_mut(self.index) else {
            return;
        };
        if c.browsing {
            self.focus_chat(w, cx);
            return;
        }
        if !c.dormant && c.run.permission.is_none() && matches!(c.status, "Prêt" | "En cours") {
            c.dismiss(cx);
            c.history = None;
            c.browsing = true;
            if c.agent.tx.send(Input::List).is_err() {
                c.history = Some(Err("Agent indisponible".into()))
            }
            w.focus(&self.focus);
            cx.notify()
        }
    }
    fn toggle_nav(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.layout(w).0
            && self
                .chats
                .get(self.index)
                .is_some_and(|c| c.show_dock && !c.browsing)
        {
            self.chats[self.index].show_dock = false;
            w.focus(&self.chats[self.index].editor.focus_handle(cx));
            self.chats[self.index].dock.wide = false;
            self.sidebar = true;
        } else {
            self.sidebar = !self.sidebar;
        }
        cx.notify()
    }
    fn toggle_dock(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .chats
            .get(self.index)
            .is_none_or(|c| c.dormant || c.browsing)
        {
            return;
        }
        let c = &mut self.chats[self.index];
        c.show_dock = !c.show_dock;
        // A panel with open files or a terminal comes back as it was left.
        c.dock.choosing = c.show_dock && !c.dock.term_open && c.dock.book.current().is_none();
        if c.dock.choosing {
            w.focus(&self.focus);
        } else {
            w.focus(&c.editor.focus_handle(cx));
        }
        if c.show_dock {
            c.reload()
        }
        cx.notify()
    }
    fn new_chat(&mut self, _: &NewChat, w: &mut Window, cx: &mut Context<Self>) {
        self.new_thread(w, cx)
    }
    fn add(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        self.launch(path, None, w, cx)
    }
    fn launch(
        &mut self,
        path: PathBuf,
        resume: Option<agent::Saved>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.store.writable() {
            home::remember(&mut self.recent, &path);
        }
        // A new blank project may take the home draft. Never feed an existing
        // conversation, historical replay or model without an explicit send.
        let transfer = self.index == usize::MAX
            && resume.is_none()
            && !self.welcome.read(cx).composing()
            && !self.welcome.read(cx).content.is_empty();
        let draft = if transfer {
            self.welcome.read(cx).content.to_string()
        } else {
            String::new()
        };
        if let Some(previous) = self.chats.get_mut(self.index) {
            previous.dismiss(cx);
            if previous.dormant {
                previous.search_passage = None;
            }
        }
        let mut c = Self::tab(path.clone(), draft, cx);
        if transfer {
            self.welcome.update(cx, |v, cx| v.clear(cx))
        }
        self.recents_open = false;
        self.drag = None;
        if let Some(r) = &resume {
            c.meta.has_messages = true;
            c.meta.preview = r.title.clone();
            c.meta.file = Some(r.file.clone());
            c.saved_id = r.id.clone();
        }
        c.dormant = false;
        c.status = if resume.is_some() {
            "Reprise…"
        } else {
            "Connexion…"
        };
        c.meta.access = self.access;
        c.agent = Agent::start(path.clone(), resume, self.access);
        c.refresh();
        self.archived = false;
        self.collapsed.remove(&path);
        self.route.visit(self.index, self.chats.len());
        self.index = self.chats.len();
        self.tabs.push(self.index);
        w.focus(&c.editor.focus_handle(cx));
        self.chats.push(c);
        self.trace(Some(self.index));
        cx.notify()
    }
    fn tab(path: PathBuf, draft: String, cx: &mut Context<Self>) -> Chat {
        let editor = if draft.is_empty() {
            editor::create(cx)
        } else {
            editor::draft(cx, "Demander à Unharnessed…", draft)
        };
        cx.observe(&editor, |s, editor, cx| {
            if let Some(c) = s.chats.iter_mut().find(|c| c.editor == editor) {
                c.picker = None;
                c.menu = Default::default();
            }
            cx.notify()
        })
        .detach();
        Chat {
            horizon: Default::default(),
            wishes: Default::default(),
            pill: Default::default(),
            pr: Default::default(),
            next: Default::default(),
            facts: Default::default(),
            facts_job: None,
            pictures: Default::default(),
            steering: vec![],
            steers: 0,
            redirected: Default::default(),
            reload_auth: false,
            run: Default::default(),
            queue: Default::default(),
            meta: Default::default(),
            team: Default::default(),
            dormant: true,
            markup: Default::default(),
            copied: None,
            away: false,
            unread: false,
            held: false,
            heir: None,
            access_due: false,
            menu: Default::default(),
            thinking: None,
            timings: Default::default(),
            expanded_rows: Default::default(),
            show_dock: false,
            dock: Default::default(),
            cells: Default::default(),
            draft: Default::default(),
            config: Default::default(),
            picker: None,
            saved_id: String::new(),
            history: None,
            browsing: false,
            status: "En veille",
            agent: Agent::dormant(),
            path,
            log: vec![],
            stream: Default::default(),

            editor,
            search_passage: None,
            located: None,
            thread: Default::default(),
            peek: Default::default(),
            permit_focus: [cx.focus_handle(), cx.focus_handle()],
            git: Default::default(),
            review: Default::default(),
            changes: None,
        }
    }
    fn send(&mut self, _: &SendPrompt, w: &mut Window, cx: &mut Context<Self>) {
        self.submit(false, w, cx)
    }
    /// `queued` keeps the message for after the running turn.
    fn submit(&mut self, queued: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.close_viewer(w, cx) {
            return;
        }
        self.end_voice(cx);
        if self.overlay.is_some() {
            self.confirm_overlay(w, cx);
            return;
        }
        if !self.composing(cx) && self.confirm_models(w, cx) {
            return;
        }
        if self.index == usize::MAX {
            if self.welcome.read(cx).composing() {
                return;
            }
            if self.recents_open {
                self.choose_recent(self.recent_choice, w, cx)
            } else {
                self.choose_home(w, cx)
            }
            return;
        }
        if self.answer_target(w, cx) {
            return;
        }
        if self
            .chats
            .get(self.index)
            .is_some_and(|c| c.inspecting() && !c.editor.focus_handle(cx).is_focused(w))
        {
            return;
        }
        if self.chats.get(self.index).is_some_and(|c| c.browsing) {
            return;
        }
        if self.chats.get(self.index).is_some_and(|c| c.dormant) {
            self.activate(self.index, w, cx);
            return;
        }
        if let Some(c) = self.chats.get(self.index) {
            if c.review.commenting(w, cx) {
                self.finish_comment(false, w, cx);
                return;
            }
            if c.review.annotated(cx) {
                self.show_review(w, cx);
                return;
            }
            if c.review.typing(w, cx) {
                return;
            }
            if c.review.busy {
                return;
            }
            // The message stays in the draft until a model can receive it.
            let useless = !c.shared()
                && !c.editor.read(cx).content.trim().is_empty()
                && preferences::accounts::usable(c.value("model")) == Some(false);
            if useless && preferences::accounts::missing() {
                self.show_accounts(w, cx);
                return;
            }
            if useless && c.status == "Prêt" {
                self.open_models("", w, cx);
                return;
            }
        }
        if self
            .chats
            .get(self.index)
            .is_some_and(|c| c.editor.read(cx).composing())
            || self.pick(None, w, cx)
        {
            return;
        }
        let Some(c) = self.chats.get_mut(self.index) else {
            return;
        };
        let lost = c.status == "Déconnecté" && !c.shared();
        let reconnect = c.shared() && c.status == "Déconnecté";
        let soon = matches!(c.status, "Connexion…" | "Réglage…") && c.queue.idle();
        if c.browsing || !(matches!(c.status, "Prêt" | "En cours") || reconnect || lost || soon) {
            return;
        }
        let text = c.editor.read(cx).content.trim().to_owned();
        if text.is_empty() {
            return;
        }
        c.pill.limit = None;
        if lost {
            // The thread stays on screen while the session is opened again.
            c.relaunch();
        }
        if soon || lost {
            // Another agent or model was just picked: send as soon as it is ready.
            c.enqueue(text, cx);
            c.queue.soon();
            return;
        }
        if !queued && c.run.permission.is_some() && c.steerable(&text) {
            self.refuse_and_redirect(w, cx);
        }
        let Some(c) = self.chats.get_mut(self.index) else {
            return;
        };
        if !queued && c.steerable(&text) {
            c.redirect(text, cx);
            return;
        }
        if c.status == "En cours" || c.queue.waiting() || c.queue.editing() {
            c.enqueue(text, cx);
            return;
        }
        let blocks = match composer::blocks(&text, &c.draft.files) {
            Ok(v) => v,
            Err(e) => {
                c.draft.error = e;
                cx.notify();
                return;
            }
        };
        let files = pictures::keep(&c.draft.files);
        if c.routed(&text) {
            c.draft.files.clear();
            c.thread.bottom();
            c.direct(&text, files, blocks);
            c.editor.update(cx, |v, cx| v.clear(cx));
        } else if c.agent.tx.send(Input::Ask(blocks)).is_ok() {
            c.draft.files.clear();
            c.thread.bottom();
            c.start_turn(text, files);
            c.editor.update(cx, |v, cx| v.clear(cx));
        } else {
            c.draft.error = "Agent indisponible · brouillon conservé".into();
            c.status = "Déconnecté";
        }
        cx.notify()
    }
}
fn message(c: &Chat, i: usize, role: &str, msg: &str, short: bool, cx: &mut Context<Desk>) -> Div {
    if role == "Réflexion" {
        let show = c.expanded_rows.contains(&i);
        let live = c.thinking.is_some_and(|(idx, _)| idx == i);
        let heading = if live {
            "Réflexion…".to_owned()
        } else if let Some(dt) = c.timings.get(&i) {
            format!("Réflexion · {}", timeline::seconds(*dt))
        } else {
            "Réflexion".to_owned()
        };
        return col()
            .flex_shrink_0()
            .gap_2()
            .child(
                row()
                    .id(("thought", i))
                    .gap_2()
                    .cursor_pointer()
                    .text_color(rgb(DIM))
                    .hover(|d| d.text_color(rgb(TEXT)))
                    .min_h(px(27.))
                    .text_size(px(13.))
                    .when(live, |d| d.text_color(rgb(ICE)))
                    .when(!msg.is_empty(), |d| {
                        d.child(motion::chevron(show, false, 13.))
                    })
                    .child(heading)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let set = &mut s.chats[s.index].expanded_rows;
                        if !set.insert(i) {
                            set.remove(&i);
                        }
                        cx.notify()
                    })),
            )
            .when(show && !msg.is_empty(), |d| {
                d.child(
                    div()
                        .text_color(rgb(DIM))
                        .pl_4()
                        .line_height(px(22.))
                        .child(msg.to_owned()),
                )
            });
    }
    if role == "Relais" {
        let v = team::voice(msg);
        return row()
            .flex_shrink_0()
            .gap_2()
            .h(px(26.))
            .child(icons::known(&v.brand).badge(22.))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(v.name),
            )
            .child(label(v.detail));
    }
    let group = SharedString::from(format!("msg-{i}"));
    let copied = c
        .copied
        .is_some_and(|(idx, block, _)| idx == i && block.is_none());
    let copy = row()
        .id(("copy", i))
        .group(lunicons::GROUP)
        .tooltip(|_, cx| cx.new(|_| ui::Tip("Copier le message")).into())
        .size(px(24.))
        .justify_center()
        .rounded_md()
        .cursor_pointer()
        .opacity(if copied {
            1.
        } else if role == "Unharnessed" {
            0.72
        } else {
            0.
        })
        .group_hover(group.clone(), |d| d.opacity(1.))
        .text_color(rgb(DIM))
        .child(motion::surface(6., 0x28313c, None))
        .when(!copied, |d| {
            d.child(lunicons::control("copy", 14., DIM, false))
        })
        .when(copied, |d| d.child(motion::copied(14.)))
        .on_click(cx.listener(move |s, _, _, cx| {
            let Some((_, text)) = s.chats.get(s.index).and_then(|chat| chat.log.get(i)) else {
                return;
            };
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            s.chats[s.index].copied = Some((i, None, std::time::Instant::now()));
            cx.notify()
        }));
    if role == "Vous" {
        let files = c.pictures.get(&i).filter(|f| !f.is_empty());
        return col()
            .flex_shrink_0()
            .items_end()
            .gap_2()
            .when_some(files, |d, f| d.child(pictures::sent_files(f, i, cx)))
            .when(!msg.is_empty(), |d| {
                d.child(
                    row()
                        .group(group)
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(copy)
                        .child(
                            div()
                                .max_w(relative(0.82))
                                .bg(rgb(look::RAISED_2))
                                .border_1()
                                .border_color(rgba(0xffffff1a))
                                .rounded(px(22.))
                                .text_size(px(14. * theme::scale()))
                                .px_4()
                                .py(px(10.))
                                .line_height(px((21. * theme::scale()).round()))
                                .child(links::message(format!("mine-{i}").into(), msg)),
                        ),
                )
            })
            .when(c.redirected.contains(&i), |d| {
                d.child(
                    label("Redirection en cours de tour")
                        .text_size(px(11.5))
                        .mr_2(),
                )
            });
    }
    if role == "Unharnessed" {
        let branch = ui::action("branch6", "Branches Git du projet")
            .id(("message-branches", i))
            .size(px(24.))
            .opacity(0.)
            .group_hover(group.clone(), |d| d.opacity(1.))
            .on_click(cx.listener(|s, _, w, cx| s.show_branches(w, cx)));
        let pin = ui::tinted_action(
            "pin",
            if c.meta.pinned {
                "Retirer des favoris  ⌘ D"
            } else {
                "Ajouter aux favoris  ⌘ D"
            },
            if c.meta.pinned { ICE } else { DIM },
        )
        .id(("pin-thread", i))
        .size(px(24.))
        .opacity(if c.meta.pinned { 1. } else { 0.72 })
        .group_hover(group.clone(), |d| d.opacity(1.))
        .on_click(cx.listener(|s, _, w, cx| s.toggle_favorite(w, cx)));
        return col()
            .group(group)
            .flex_shrink_0()
            .gap_2()
            .text_size(px(14.5 * theme::scale()))
            .child(markdown::render(msg, i, c, short, cx))
            .when(c.run.start.is_none() || i + 1 < c.log.len(), |d| {
                d.child(
                    row()
                        .gap_1()
                        .child(copy)
                        .child(branch)
                        .child(pin)
                        .when_some(c.run.completed_at.get(&i), |d, at| {
                            d.child(
                                label(at.clone())
                                    .ml_1()
                                    .text_size(px(11.5))
                                    .text_color(rgb(0x808087)),
                            )
                        }),
                )
            });
    }
    // Said once, where it happened, with a way out.
    let last = i + 1 == c.log.len() && c.status == "Prêt";
    col()
        .group(group)
        .flex_shrink_0()
        .gap(px(5.))
        .child(
            row()
                .gap_2()
                .h(px(22.))
                .child(ui::glyph("alert", 15., 0xf27a7a))
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(0xf27a7a))
                        .child("Erreur"),
                )
                .child(copy)
                .child(div().flex_1())
                .when(last, |d| {
                    d.child(
                        btn("Réessayer")
                            .py_1()
                            .text_size(px(12.5))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.chats[s.index].retry();
                                cx.notify()
                            })),
                    )
                }),
        )
        .child(
            div()
                .pl(px(23.))
                .text_size(px(13.5))
                .line_height(px(20.))
                .text_color(rgb(look::SOFT))
                .child(msg.to_owned()),
        )
}
impl Render for Desk {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.page(w, cx)
    }
}
impl Desk {
    fn scene(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        #[cfg(debug_assertions)]
        if self.demo_orbs {
            return demo::orbs();
        }
        if self.settings.is_some()
            || self.overlay.is_some()
            || self
                .models
                .as_ref()
                .is_some_and(|p| !p.belongs_to(self.index))
        {
            self.models = None;
        }
        self.return_to_tour(w, cx);
        self.update_when_idle(w, cx);
        if self.settings.is_some() {
            return self.settings_page(w, cx);
        }
        if self.tour.is_some() {
            return self.tour_view(w, cx);
        }
        let focused = self.chats.get(self.index).map_or_else(
            || self.welcome.focus_handle(cx).is_focused(w),
            |c| c.editor.focus_handle(cx).is_focused(w),
        );
        let glow = self.focus_glow.sample(focused, w);
        // The title sits behind the composer. Let its menus take the stage
        // without leaving half the question or its glyph visible above them.
        let popup = self.recents_open
            || self
                .chats
                .get(self.index)
                .is_some_and(|c| c.log.is_empty() && c.menu_open(cx));
        let alpha = self.stage_title.sample(!self.dim_stage() && !popup, w);
        let (open, left, right) = self.layout(w);
        let sidebar = self.nav_slide.sample(open, w);
        let has_dock = self
            .chats
            .get(self.index)
            .is_some_and(|c| c.show_dock && !c.browsing && !c.dormant);
        let dock = self.dock_slide.sample(has_dock, w);
        let right = self
            .dock_size
            .sample(right, has_dock, self.drag.is_some(), w);
        let width = f32::from(w.viewport_size().width);
        let rail = self.rail_room(w);
        let space = width - rail - 8.;
        let vista = self
            .chats
            .get_mut(self.index)
            .map_or(0., |c| c.horizon.sample(c.log.is_empty(), w));
        let (sidebar, dock, gutter) = motion::columns(space, left, sidebar, right, dock);
        let center_width = space - (left + 16.) * sidebar - (right + 16.) * dock;
        let compact = center_width < 565.;
        let height = f32::from(w.viewport_size().height);
        let short = chrome::small(w);
        let origin = rail + (left + 16.) * sidebar;
        let mut m = look::Page::new(origin, center_width, height, short, glow);
        let preview_t = self
            .chats
            .get_mut(self.index)
            .map_or(0., |c| c.peek_animation(w));
        let active = self.chats.get(self.index);
        if active.is_some_and(|c| c.browsing || c.dormant) {
            m.tray = 0.;
            self.sizing = None;
        } else {
            let edit = active.map_or(&self.welcome, |c| &c.editor).read(cx);
            let extra = edit.measure_draft(m.field_width() + 26., short, w);
            let key = (self.index, width as u32, height as u32);
            let grow = self
                .grow
                .towards(extra, self.sizing.replace(key) != Some(key), w)
                .round();
            edit.fit_draft(grow, short);
            m.tray += grow;
        }
        m.native = glass::sync(w, m, active.is_some(), self.style_mat);
        let title = home::Headline {
            alpha,
            height: m.height - m.tray - m.foot - 10.,
            narrow: short || compact,
        };
        let shell = col()
            .on_action(cx.listener(|s, _: &TogglePeek, w, cx| s.toggle_peek(w, cx)))
            .on_action(cx.listener(|s, _: &AimPermission, w, cx| {
                s.aim_permission(false, w, cx);
            }))
            .on_action(cx.listener(|s, _: &editor::Left, w, cx| {
                if !s.step_viewer(-1, cx) {
                    s.peek_arrow(-1, w, cx)
                }
            }))
            .on_action(cx.listener(|s, _: &editor::Right, w, cx| {
                if !s.step_viewer(1, cx) {
                    s.peek_arrow(1, w, cx)
                }
            }))
            .on_action(cx.listener(|s, _: &GoBack, w, cx| s.travel(true, w, cx)))
            .on_action(cx.listener(|s, _: &GoNext, w, cx| s.travel(false, w, cx)))
            .on_action(cx.listener(|s, _: &RollNext, w, cx| s.roll(true, w, cx)))
            .on_action(cx.listener(|s, _: &RollPrev, w, cx| s.roll(false, w, cx)))
            .on_action(cx.listener(|s, _: &PauseField, _, cx| {
                s.field_paused = !s.field_paused;
                cx.notify()
            }))
            .on_action(cx.listener(|s, _: &ChangeGlass, _, cx| {
                s.style_mat = !s.style_mat;
                cx.notify()
            }))
            .on_action(cx.listener(|s, _: &BottomThread, _, cx| {
                if let Some(c) = s.chats.get_mut(s.index) {
                    c.thread.bottom();
                    c.away = false;
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &Tab1, w, cx| s.slot(0, w, cx)))
            .on_action(cx.listener(|s, _: &Tab2, w, cx| s.slot(1, w, cx)))
            .on_action(cx.listener(|s, _: &Tab3, w, cx| s.slot(2, w, cx)))
            .on_action(cx.listener(|s, _: &Tab4, w, cx| s.slot(3, w, cx)))
            .on_action(cx.listener(|s, _: &Tab5, w, cx| s.slot(4, w, cx)))
            .on_action(cx.listener(|s, _: &Tab6, w, cx| s.slot(5, w, cx)))
            .on_action(cx.listener(|s, _: &Tab7, w, cx| s.slot(6, w, cx)))
            .on_action(cx.listener(|s, _: &Tab8, w, cx| s.slot(7, w, cx)))
            .on_action(cx.listener(|s, _: &Tab9, w, cx| s.slot(8, w, cx)))
            .on_action(cx.listener(|s, _: &ReopenView, w, cx| s.reopen_tab(w, cx)))
            .on_action(cx.listener(|s, _: &CloseView, w, cx| {
                if s.overlay.is_some() {
                    s.close_overlay(w, cx);
                } else if !s.close_models(w, cx) {
                    s.hide_tab(s.index, w, cx);
                }
            }))
            .on_action(cx.listener(|s, _: &Settings, w, cx| s.toggle_settings(w, cx)))
            .relative()
            .on_action(cx.listener(|s, _: &Palette, w, cx| s.palette(w, cx)))
            .on_action(cx.listener(|s, _: &FindChats, w, cx| s.find_chats(false, w, cx)))
            .on_action(cx.listener(|s, _: &ToggleFavorite, w, cx| s.toggle_favorite(w, cx)))
            .on_action(cx.listener(|s, _: &FocusChat, w, cx| s.focus_chat(w, cx)))
            .on_action(cx.listener(|s, _: &ShowReview, w, cx| s.show_review(w, cx)))
            .on_action(cx.listener(|s, _: &NextChange, w, cx| s.step_change(true, w, cx)))
            .on_action(cx.listener(|s, _: &Missions, w, cx| s.missions(w, cx)))
            .on_action(cx.listener(|s, _: &FindProject, w, cx| s.find_project(true, w, cx)))
            .on_action(cx.listener(|s, _: &QuickFile, w, cx| s.find_project(false, w, cx)))
            .on_action(cx.listener(|s, _: &PreviousChange, w, cx| s.step_change(false, w, cx)))
            .on_action(cx.listener(|s, _: &ShowHistory, w, cx| s.show_history(w, cx)))
            .on_action(cx.listener(|s, _: &BackChoice, w, cx| {
                if s.switch_column(cx) {
                    return;
                }
                if s.aim_permission(true, w, cx) {
                    return;
                }
                if s.overlay.is_some() {
                    s.shift_overlay(-1, cx)
                } else {
                    cx.propagate()
                }
            }))
            .on_action(cx.listener(|s, _: &NextThread, w, cx| s.cycle(1, w, cx)))
            .on_action(cx.listener(|s, _: &PrevThread, w, cx| s.cycle(-1, w, cx)))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| s.resize(e, w, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| s.end_resize(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| s.end_resize(cx)),
            )
            .capture_action(cx.listener(|s, _: &editor::Up, w, cx| {
                if !s.composing(cx) && s.move_models(-1, cx) {
                    cx.stop_propagation();
                    return;
                }
                if !s.composing(cx) && !s.step_recent(-1, cx) && s.can_pick(w, cx) {
                    s.move_choice(-1, cx)
                }
            }))
            .capture_action(cx.listener(|s, _: &editor::Down, w, cx| {
                if !s.composing(cx) && s.move_models(1, cx) {
                    cx.stop_propagation();
                    return;
                }
                if !s.composing(cx) && !s.step_recent(1, cx) && s.can_pick(w, cx) {
                    s.move_choice(1, cx)
                }
            }))
            .capture_action(cx.listener(|s, _: &editor::Paste, w, cx| s.paste_media(w, cx)))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, w, cx| {
                s.enter(w.window_handle());
                s.drop_files(paths, w, cx)
            }))
            .on_action(cx.listener(|s, _: &ChooseModel, w, cx| {
                s.models_closed = None;
                s.toggle_models(w, cx)
            }))
            .on_action(cx.listener(|s, _: &Complete, w, cx| {
                if s.switch_column(cx) {
                    return;
                }
                if s.aim_permission(false, w, cx) {
                    return;
                }
                if s.composing(cx) || !s.can_pick(w, cx) {
                    cx.propagate();
                    return;
                }
                if s.overlay.is_some() {
                    s.shift_overlay(1, cx);
                    return;
                }
                if !s.pick(None, w, cx) && !s.take_next(w, cx) {
                    cx.propagate()
                }
            }))
            .on_action(cx.listener(|s, _: &Dismiss, w, cx| {
                if s.composing(cx) {
                    cx.propagate();
                    return;
                }
                if s.close_viewer(w, cx) {
                    return;
                }
                if s.overlay.is_some() {
                    s.close_overlay(w, cx);
                    return;
                }
                if s.close_models(w, cx) || s.close_access(cx) {
                    return;
                }
                if s.recents_open {
                    s.recents_open = false;
                    cx.notify();
                    return;
                }
                if let Some(c) = s.chats.get_mut(s.index) {
                    if c.permit_focus.iter().any(|f| f.is_focused(w)) {
                        s.consent = None;
                        w.focus(&c.editor.focus_handle(cx));
                        cx.notify();
                        return;
                    }
                    if c.inspecting() && !c.menu_open(cx) {
                        s.toggle_peek(w, cx);
                        return;
                    }
                    if c.review.dismiss() {
                        w.focus(&c.editor.focus_handle(cx));
                        cx.notify();
                        return;
                    }
                    if c.browsing {
                        c.browsing = false;
                    } else {
                        c.dismiss(cx);
                    }
                    if !c.dormant {
                        w.focus(&c.editor.focus_handle(cx));
                    }
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &ToggleNav, w, cx| {
                s.close_overlay(w, cx);
                s.toggle_nav(w, cx)
            }))
            .on_action(cx.listener(|s, _: &ToggleDock, w, cx| {
                s.close_overlay(w, cx);
                s.toggle_dock(w, cx)
            }))
            .font_family(".SystemUIFont")
            .size_full()
            .when(!m.native, |d| d.bg(rgb(PANEL)))
            // The native material is neutral: tint it like the other surfaces.
            .when(m.native && theme::tinted(), |d| {
                d.bg(rgba(PANEL << 8 | 0xb8))
            })
            .text_color(rgb(TEXT))
            .text_size(px(15.))
            .track_focus(&self.focus)
            .on_action(cx.listener(|s, a: &OpenProject, w, cx| {
                s.close_overlay(w, cx);
                s.open(a, w, cx)
            }))
            .on_action(cx.listener(|s, a: &NewChat, w, cx| {
                s.close_overlay(w, cx);
                s.new_chat(a, w, cx)
            }))
            .on_action(cx.listener(|s, _: &SaveCode, _, cx| s.save_code(cx)))
            .on_action(cx.listener(|s, _: &ToggleTerm, w, cx| s.toggle_term(w, cx)))
            .on_action(cx.listener(|s, _: &ZoomTerm, _, cx| {
                if let Some(c) = s.chats.get_mut(s.index) {
                    if c.dock.term_open {
                        c.dock.zoom = !c.dock.zoom;
                        cx.notify()
                    }
                }
            }))
            .on_action(cx.listener(|s, _: &Quit, w, cx| {
                if s.allow_quit(w, cx) {
                    cx.quit()
                }
            }))
            .on_action(cx.listener(|s, _: &QueuePrompt, w, cx| s.submit(true, w, cx)))
            .on_action(cx.listener(Self::send));
        let controls = chrome::controls(w);
        let finish = |body: Div, cx: &mut Context<Self>| {
            shell
                .child(self.title_strip(m, open, width, controls, cx))
                .child(body)
                .when(!open, |d| {
                    d.when_some(self.store.warning, |d, msg| {
                        d.child(
                            label(msg)
                                .absolute()
                                .top(px(chrome::HEIGHT + 8.))
                                .right_2()
                                .rounded_md()
                                .bg(rgb(PANEL))
                                .text_color(rgb(0xffabab))
                                .p_2(),
                        )
                    })
                })
                .when(self.store.recovered, |d| {
                    d.child(
                        row()
                            .absolute()
                            .top(px(chrome::HEIGHT + 8.))
                            .left(px(14.))
                            .rounded_lg()
                            .bg(rgb(0x213341))
                            .shadow_lg()
                            .gap_2()
                            .px_3()
                            .py_1()
                            .occlude()
                            .child(ui::glyph("history", 16., ICE))
                            .child(
                                label("Espace restauré depuis la copie de secours")
                                    .text_color(rgb(0xd0f1ff)),
                            )
                            .child(ui::action("close", "Fermer").id("recovery-close").on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.store.recovered = false;
                                    cx.notify()
                                }),
                            )),
                    )
                })
                .children(self.overlay_view(w, cx))
                .children(self.viewer_layer(w, cx))
        };
        let root = row()
            .items_start()
            .w_full()
            .flex_1()
            .min_h_0()
            .when(!self.solo, |d| d.child(self.strip(rail, cx)))
            .when(sidebar > 0., |d| {
                d.child(self.rail(self.navigation(left, w, cx), left, sidebar, false, cx))
            });
        let Some(c) = self.chats.get(self.index) else {
            return finish(root.child(m.wrap(self.landing(m, title, cx))), cx);
        };
        if c.dormant {
            return finish(root.child(m.wrap(self.sleeping(c, center_width, cx))), cx);
        }
        if c.browsing {
            return finish(
                root.child(m.wrap(col().flex_1().min_h_0().child(motion::appear(
                    self.history(c, gutter, cx),
                    "history-enter",
                    205,
                    7.,
                )))),
                cx,
            );
        }

        let (words, sized, chip) = self.chats.get(self.index).map_or((false, false, 0.), |c| {
            let notice = self.voice.is_some() || c.notice().is_some();
            self.pr_room(c, m.column, notice, w)
        });
        let beside = if chip > 0. { chip + 10. } else { 24. };
        let room = (m.column - beside).min(620.);
        let view = self
            .chats
            .get(self.index)
            .and_then(|c| self.pill_view(c, room, w, cx));
        let frame = self
            .pill_motion
            .borrow_mut()
            .sample(view.as_ref().map(pill::View::size), w);
        let notice = self.pill(view, frame, cx);
        let Some(c) = self.chats.get(self.index) else {
            return finish(root, cx);
        };
        let gutter = m.gap();
        let mut center = col()
            .relative()
            .h_full()
            .min_w_0()
            .flex_1()
            .overflow_hidden();
        let dismiss = cx.listener(|s, _: &MouseDownEvent, _, cx| {
            if let Some(c) = s.chats.get_mut(s.index) {
                if c.menu_open(cx) {
                    c.dismiss(cx);
                    cx.notify()
                }
            }
        });
        if vista > 0. {
            let paused = self.field_paused || self.dim_stage();
            center = center.child(home::vista(vista, paused, m, title));
        }
        center = center.child(
            col()
                .on_mouse_down(MouseButton::Left, dismiss)
                .id("thread")
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .relative()
                .px(px(gutter))
                .when(vista > 0., |d| d.child(title.view(vista)))
                .when(!c.log.is_empty(), |d| {
                    d.child(
                        col()
                            .flex_1()
                            .min_h_0()
                            // The list covers the margins too: the wheel must
                            // work beside the text, not only over it.
                            .mx(px(-gutter))
                            .opacity(1. - vista)
                            .child(c.transcript(
                                self.index,
                                short,
                                px(center_width - 2. * gutter),
                                px(gutter),
                                cx,
                            )),
                    )
                })
                .when(c.inspecting(), |d| d.child(c.peek.view(m, preview_t, cx))),
        );
        let jump = !c.inspecting()
            && c.run.permission.is_none()
            && c.away
            && !c.log.is_empty()
            && !c.menu_open(cx);
        let jump_button = jump.then(|| {
            motion::appear(
                row().child(
                    ui::square("jump-end", "jump")
                        .rounded_full()
                        .border_1()
                        .border_color(rgba(0xffffff1f))
                        .bg(rgb(0x212123))
                        .shadow_lg()
                        .occlude()
                        .tooltip(|_, cx| cx.new(|_| ui::Tip("Derniers messages  ⌥ ⌘ J")).into())
                        .on_click(cx.listener(|s, _, _, cx| {
                            let c = &mut s.chats[s.index];
                            c.thread.bottom();
                            c.away = false;
                            cx.notify()
                        })),
                ),
                "jump-in",
                165,
                5.,
            )
        });
        let ghost = self.next_ghost(c, m.field_width(), cx);
        let input = m.field(c.editor.clone(), ghost).on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, w, cx| {
                let c = &mut s.chats[s.index];
                c.picker = None;
                c.peek.focused = false;
                w.focus(&c.editor.focus_handle(cx));
                cx.notify()
            }),
        );
        let top = row()
            .items_end()
            .child(self.attach(c, cx))
            .child(input)
            .child(div().flex_1())
            .child(self.send_controls(c, cx));
        let composer = m
            .composer(top, self.strip_controls(c, m.column - 14., compact, w, cx))
            .when(c.picker.is_none(), |d| {
                d.children(self.suggestions(c, short, cx))
            });
        // The pill floats over the end of the thread: a notice that comes and
        // goes must not push the text someone is reading.
        let above = div().relative().h(px(0.)).mx(px(gutter)).child(
            div()
                .absolute()
                .bottom(px(9.))
                .left_0()
                .right_0()
                .flex()
                .items_end()
                // In the middle while there is room beside the pull request.
                .children(self.pr_chip(c, words, sized, cx))
                .child(div().flex_1().min_w(px(if chip > 0. { 8. } else { 0. })))
                .children(notice.map(|n| n.flex_shrink_0()))
                .child(div().w(px(chip)).min_w_0().flex_grow().flex_shrink())
                .children(jump_button.map(|b| div().absolute().right_0().bottom_0().child(b))),
        );
        let has_files = !c.draft.files.is_empty();
        let center = center.child(above).when(has_files, |d| {
            d.child(
                div()
                    .id("accessories")
                    .flex_shrink_0()
                    .mx(px(gutter))
                    .max_h(px((m.height - m.tray - m.foot - 106.).max(60.)))
                    .overflow_y_scroll()
                    .child(self.extras(c, cx)),
            )
        });
        // Beside the text when the margin allows it, otherwise on request only.
        let wide = m.gap() >= details::WIDTH + 18.;
        let card = self.details && (wide || self.details_over) && !c.inspecting() && vista < 1.;
        self.card_shown.set(card);
        let center = center.child(composer).when(card, |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(12.))
                    .right(px(10.))
                    .child(self.details_card(c, cx)),
            )
        });
        finish(
            root.child(m.wrap(center)).when(dock > 0., |d| {
                d.child(self.rail(self.panel(c, right, cx), right, dock, true, cx))
            }),
            cx,
        )
    }
}
/// Brackets need AltGr on many Windows keyboards.
const NEXT: &str = if sys::WINDOWS {
    "ctrl-pagedown"
} else {
    "cmd-shift-]"
};
const PREVIOUS: &str = if sys::WINDOWS {
    "ctrl-pageup"
} else {
    "cmd-shift-["
};
fn bind_all(cx: &mut App) {
    cx.clear_key_bindings();
    editor::bind(cx);
    shortcuts::bind(cx);
    cx.bind_keys([
        KeyBinding::new("ctrl-tab", RollNext, None),
        KeyBinding::new("ctrl-shift-tab", RollPrev, None),
        shortcuts::on("cmd-1", Tab1, None),
        shortcuts::on("cmd-2", Tab2, None),
        shortcuts::on("cmd-3", Tab3, None),
        shortcuts::on("cmd-4", Tab4, None),
        shortcuts::on("cmd-5", Tab5, None),
        shortcuts::on("cmd-6", Tab6, None),
        shortcuts::on("cmd-7", Tab7, None),
        shortcuts::on("cmd-8", Tab8, None),
        shortcuts::on("cmd-9", Tab9, None),
    ]);
    cx.bind_keys([
        KeyBinding::new("left", GlacierBack, Some("Glacier")),
        KeyBinding::new("right", GlacierNext, Some("Glacier")),
        KeyBinding::new("escape", Dismiss, None),
        KeyBinding::new("tab", Complete, None),
        shortcuts::on("cmd-alt-up", PreviousChange, None),
        shortcuts::on("cmd-alt-down", NextChange, None),
        KeyBinding::new("shift-tab", BackChoice, None),
        shortcuts::on("cmd-f", FindSetting, Some("Preferences")),
        shortcuts::on("cmd-1", PageOne, Some("Preferences")),
        shortcuts::on("cmd-2", PageTwo, Some("Preferences")),
        shortcuts::on("cmd-3", PageThree, Some("Preferences")),
        shortcuts::on("cmd-4", PageFour, Some("Preferences")),
        shortcuts::on("cmd-5", PageFive, Some("Preferences")),
        shortcuts::on("cmd-6", PageSix, Some("Preferences")),
        shortcuts::on("cmd-7", PageSeven, Some("Preferences")),
        shortcuts::on("cmd-8", PageEight, Some("Preferences")),
        shortcuts::on(NEXT, NextThread, None),
        shortcuts::on(PREVIOUS, PrevThread, None),
        KeyBinding::new("enter", SendPrompt, None),
        shortcuts::on("cmd-q", Quit, None),
    ]);
    // `Ctrl` + `&` must reach the first tab on a French keyboard.
    #[cfg(windows)]
    for (n, c) in digits::plain() {
        let key = format!("ctrl-{c}");
        if Keystroke::parse(&key).is_err() {
            continue;
        }
        cx.bind_keys([match n {
            1 => KeyBinding::new(&key, Tab1, None),
            2 => KeyBinding::new(&key, Tab2, None),
            3 => KeyBinding::new(&key, Tab3, None),
            4 => KeyBinding::new(&key, Tab4, None),
            5 => KeyBinding::new(&key, Tab5, None),
            6 => KeyBinding::new(&key, Tab6, None),
            7 => KeyBinding::new(&key, Tab7, None),
            8 => KeyBinding::new(&key, Tab8, None),
            _ => KeyBinding::new(&key, Tab9, None),
        }]);
    }
}
fn main() {
    // Opened by hand while its own update is being written: it opens by itself after.
    // The installer says so when it is the one that opens the app, at its very end.
    #[cfg(windows)]
    let said = |word: &str| std::env::args().any(|a| a == word);
    #[cfg(windows)]
    if native::setup_running() && !said("--installed") {
        let _ = std::fs::write(std::env::temp_dir().join("uh-perso-reopen"), "");
        return;
    }
    #[cfg(windows)]
    let forward = said("--installed") && !said("--behind");
    Application::new().with_assets(ui::Assets).run(move |cx| {
        motion::preferences();
        let _ = cx.text_system().add_fonts(vec![
            include_bytes!("../assets/Regular.ttf").as_slice().into(),
            include_bytes!("../assets/Medium.ttf").as_slice().into(),
            include_bytes!("../assets/Bold.ttf").as_slice().into(),
        ]);
        theme::load();
        cli::warm_up();
        engine::prepare();
        preferences::accounts::check();
        bind_all(cx);

        // After everything has been saved, and even when the window is gone.
        cx.on_app_quit(|_| {
            update::finish();
            async {}
        })
        .detach();
        let options = scenes::options(
            size(px(1200.), px(790.)),
            size(px(860.), px(590.)),
            "Unharnessed Perso",
            cx,
        );
        let main = cx
            .open_window(options, |w, cx| {
                #[cfg(windows)]
                native::opened(w);
                cx.new(|cx| {
                    let desk_key = cx.weak_entity();
                    cx.intercept_keystrokes(move |ev, w, cx| {
                        let _ = desk_key.update(cx, |s: &mut Desk, cx| {
                            s.enter(w.window_handle());
                            if !s.record_key(&ev.keystroke, cx)
                                && !s.answer_key(&ev.keystroke, w, cx)
                                && !s.surface_key(&ev.keystroke, w, cx)
                            {
                                s.terminal_key(&ev.keystroke, w, cx)
                            }
                        });
                    })
                    .detach();
                    let weak = cx.weak_entity();
                    w.on_window_should_close(cx, move |w, cx| {
                        weak.update(cx, |s: &mut Desk, cx| s.allow_quit(w, cx))
                            .unwrap_or(true)
                    });
                    cx.on_app_quit(|s: &mut Desk, cx| {
                        for c in s.chats.iter_mut().filter(|c| c.run.start.is_some()) {
                            c.record()
                        }
                        team::flush();
                        s.persist(cx, true);
                        async {}
                    })
                    .detach();
                    cx.observe_window_activation(w, |s: &mut Desk, w, cx| s.attend(w, cx))
                        .detach();
                    let focus = cx.focus_handle();
                    w.focus(&focus);
                    cx.spawn(async move |weak, cx| {
                        let mut delay = 55;
                        let mut painted = std::time::Instant::now();
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(delay))
                                .await;
                            if weak
                                .update(cx, |s: &mut Desk, cx| {
                                    let mut dirty = false;
                                    let dashboard = s.in_control();
                                    let shown = s.on_screen();
                                    for (ix, c) in s.chats.iter_mut().enumerate() {
                                        if c.dormant {
                                            continue;
                                        }
                                        let was_busy = c.run.start.is_some();
                                        let before = (
                                            c.status,
                                            c.log.is_empty(),
                                            c.run.permission.is_some(),
                                        );
                                        let mut changed = c.poll(ix, cx);
                                        if shown.contains(&ix) {
                                            changed |= c.run.tick_clock();
                                        }
                                        if let Some(t) = &c.dock.terminal {
                                            changed |= t.update(cx, |v, cx| v.poll(cx))
                                                && c.dock.term_open
                                                && c.show_dock;
                                        }
                                        dirty |= changed
                                            && (dashboard
                                                || shown.contains(&ix)
                                                || before
                                                    != (
                                                        c.status,
                                                        c.log.is_empty(),
                                                        c.run.permission.is_some(),
                                                    ));
                                        let foreground = cx.active_window().is_some();
                                        if was_busy && c.run.start.is_none() {
                                            c.spent_quota();
                                            c.pr_turn()
                                        }
                                        dirty |= c.pr_tick(
                                            ix == s.index
                                                && foreground
                                                && s.settings.is_none()
                                                && s.tour.is_none()
                                                && !c.browsing,
                                            cx,
                                        );
                                        if !foreground && !before.2 && c.run.permission.is_some() {
                                            navigation::attention();
                                            if s.notify {
                                                navigation::notify(true)
                                            }
                                        }
                                        if was_busy
                                            && c.run.start.is_none()
                                            && !c.queue.automatic()
                                            && !foreground
                                        {
                                            navigation::attention();
                                            if s.notify {
                                                navigation::notify(false)
                                            }
                                        }
                                        if ix == s.index
                                            && s.settings.is_none()
                                            && s.tour.is_none()
                                            && !c.browsing
                                            && !c.held
                                            && foreground
                                        {
                                            if c.unread {
                                                dirty = true;
                                            }
                                            c.unread = false
                                        } else if was_busy
                                            && c.run.start.is_none()
                                            && !c.queue.automatic()
                                        {
                                            c.unread = true;
                                            dirty = true
                                        }
                                        if !c.draft.indexed() {
                                            dirty |= c.draft.poll(
                                                &c.path,
                                                c.editor
                                                    .read(cx)
                                                    .token()
                                                    .is_some_and(|(_, t)| t.starts_with('@')),
                                            );
                                        }
                                    }
                                    dirty |= s.wake();
                                    dirty |=
                                        s.settings_tick() | s.poll_origins() | links::arrived();
                                    dirty |= engine::changed() | preferences::accounts::changed();
                                    dirty |= update::changed() | quota::changed();
                                    let front = cx.active_window().is_some();
                                    s.watch_quota(front);
                                    s.warn_quota(front);
                                    dirty |= s.watch_next(front, cx);
                                    dirty |= s.poll_voice(cx);
                                    let warn = s.store.warning;
                                    s.persist(cx, false);
                                    dirty |= warn != s.store.warning;
                                    // Slightly under one beat: the timer itself adds a delay.
                                    let due =
                                        painted.elapsed().as_millis() as u64 + 4 >= motion::BEAT;
                                    let alive = due && motion::beat();
                                    if alive {
                                        painted = std::time::Instant::now();
                                        dirty = true;
                                    }
                                    delay = if cx.active_window().is_none() {
                                        if alive || !due { motion::BEAT } else { 125 }
                                    } else if shown.iter().any(|i| {
                                        s.chats.get(*i).is_some_and(|c| {
                                            c.show_dock && c.dock.term_open
                                                || matches!(
                                                    c.status,
                                                    "En cours"
                                                        | "Arrêt…"
                                                        | "Reprise…"
                                                        | "Connexion…"
                                                )
                                        })
                                    }) {
                                        16
                                    } else if alive || !due {
                                        motion::BEAT
                                    } else {
                                        55
                                    };
                                    if dirty {
                                        cx.notify()
                                    }
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .detach();
                    let (store, state) = workspace::Store::open();
                    if let Some(dir) = workspace::directory() {
                        clipboard::prune(&dir);
                        pictures::prune();
                        links::prune();
                    }
                    let welcome = editor::draft(cx, "Écrire un brouillon…", state.welcome.clone());
                    cx.observe(&welcome, |s: &mut Desk, _, cx| {
                        s.recents_open = false;
                        cx.notify();
                    })
                    .detach();
                    let mut desk = Desk {
                        scenes: scenes::Scenes::new(w.window_handle()),
                        solo: false,
                        places: Default::default(),
                        origins: Default::default(),
                        voice: None,
                        pill_motion: Default::default(),
                        details: true,
                        details_over: false,
                        quota: Default::default(),
                        card_shown: Default::default(),
                        viewer: None,
                        models: None,
                        access: Default::default(),
                        access_menu: Default::default(),
                        models_closed: None,
                        #[cfg(debug_assertions)]
                        demo_orbs: false,
                        style_mat: false,
                        consent: None,
                        route: Default::default(),
                        grow: Default::default(),
                        sizing: None,
                        welcome,
                        recents_open: false,
                        recent_choice: 0,
                        tabs: vec![],
                        closed_tabs: Default::default(),
                        by_status: false,
                        field_paused: false,
                        tour: None,
                        updating: false,
                        auto_update: true,
                        quota_alerts: true,
                        suggest: true,
                        cli: setup::binary(),
                        setup_note: None,
                        notify: false,
                        settings: None,
                        confirming: false,
                        store,
                        left: 248.,
                        right: 360.,
                        drag: None,
                        overlay: None,
                        collapsed: Default::default(),
                        archived: false,
                        nav_scroll: ScrollHandle::new(),
                        focus_glow: Default::default(),
                        stage_title: Default::default(),
                        nav_slide: Default::default(),
                        dock_slide: Default::default(),
                        dock_size: Default::default(),
                        choosing: false,
                        sidebar: true,
                        recent: home::load(),
                        chats: vec![],
                        index: 0,

                        focus,
                    };
                    desk.restore(state, cx);
                    #[cfg(debug_assertions)]
                    demo::start(w, cx);
                    desk.initial_tour();
                    update::start(desk.auto_update);
                    if desk.tour.is_none() && desk.index == usize::MAX {
                        w.focus(&desk.welcome.focus_handle(cx));
                    }
                    desk
                })
            })
            .unwrap();
        // The detached windows show the threads of this one: they close with it.
        let main: AnyWindowHandle = main.into();
        cx.on_window_closed(move |cx| {
            if !cx.windows().contains(&main) {
                cx.quit()
            }
        })
        .detach();
        // A scripted check must not take the keyboard from the user.
        if !cfg!(debug_assertions) || std::env::var_os("UH_DEMO").is_none() {
            cx.activate(true);
        }
        // That does nothing on Windows. Not at once: the window answers right away,
        // while the app is still busy here.
        #[cfg(windows)]
        if forward {
            cx.spawn(async |_| native::come_forward()).detach();
        }
        setup::updates();
    });
}
