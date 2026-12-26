//! Threads in a window of their own. There is a single `Desk`: what differs from
//! one window to another is swapped when another one is drawn or used.
use super::*;

macro_rules! stage {
    ($($field:ident: $kind:ty),* $(,)?) => {
        /// What belongs to one window. That of the window in use is in `Desk`.
        #[derive(Default)]
        struct Stage { $($field: $kind),* }
        impl Desk {
            fn exchange(&mut self, other: &mut Stage) {
                $( std::mem::swap(&mut self.$field, &mut other.$field); )*
            }
        }
    };
}
stage! {
    solo: bool,
    index: usize,
    tabs: Vec<usize>,
    closed_tabs: chrome::ClosedTabs,
    route: switching::Route,
    sidebar: bool,
    archived: bool,
    nav_scroll: ScrollHandle,
    overlay: Option<navigation::Overlay>,
    settings: Option<preferences::Panel>,
    tour: Option<glacier::Tour>,
    viewer: Option<pictures::Viewer>,
    models: Option<models::Panel>,
    models_closed: Option<std::time::Instant>,
    access_menu: access::Menu,
    consent: Option<(usize, u64, bool)>,
    recents_open: bool,
    recent_choice: usize,
    details_over: bool,
    card_shown: std::cell::Cell<bool>,
    drag: Option<navigation::Drag>,
    pill_motion: std::cell::RefCell<pill::Motion>,
    grow: motion::Slide<160>,
    sizing: Option<(usize, u32, u32)>,
    focus_glow: motion::Slide<185>,
    stage_title: motion::Slide<145>,
    nav_slide: motion::Slide,
    dock_slide: motion::Slide,
    dock_size: motion::Width,
}
pub struct Scenes {
    main: AnyWindowHandle,
    here: AnyWindowHandle,
    others: Vec<(AnyWindowHandle, Stage)>,
}
impl Scenes {
    pub fn new(main: AnyWindowHandle) -> Self {
        Self {
            main,
            here: main,
            others: vec![],
        }
    }
}
/// What is saved: the main window, with the threads of the others in its tabs.
pub struct Front {
    pub index: usize,
    pub sidebar: bool,
    pub tabs: Vec<usize>,
    pub closed: chrome::ClosedTabs,
}
/// Bring a window to the front. The one being used already is.
pub fn raise(window: AnyWindowHandle, cx: &mut App) {
    let _ = window.update(cx, |_, w, _| w.activate_window());
}
impl Desk {
    /// Give its own state back to a window. Returns the one that had the floor.
    pub fn enter(&mut self, window: AnyWindowHandle) -> Option<AnyWindowHandle> {
        let from = self.scenes.here;
        let at = self.scenes.others.iter().position(|(h, _)| *h == window)?;
        let mut stage = std::mem::take(&mut self.scenes.others[at].1);
        self.exchange(&mut stage);
        self.scenes.others[at] = (from, stage);
        self.scenes.here = window;
        Some(from)
    }
    /// A window can be drawn while another one is used.
    pub fn page(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let from = self.enter(w.window_handle());
        let page = self
            .scene(w, cx)
            // The first click in a window reaches it before it becomes active.
            .capture_any_mouse_down(cx.listener(|s, _, w, _| {
                s.enter(w.window_handle());
            }))
            .children(chrome::edge(w));
        if let Some(from) = from {
            self.enter(from);
        }
        page
    }
    pub fn attend(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.drag = None;
        if w.is_window_active() {
            self.enter(w.window_handle());
            motion::preferences();
        } else {
            self.close_quota()
        }
        cx.notify()
    }
    /// The other window where this thread is on screen.
    pub fn elsewhere(&self, chat: usize) -> Option<AnyWindowHandle> {
        let mut others = self.scenes.others.iter();
        others.find(|(_, s)| s.index == chat).map(|(h, _)| *h)
    }
    pub fn on_screen(&self) -> Vec<usize> {
        let others = self.scenes.others.iter().map(|(_, s)| s.index);
        others.chain([self.index]).collect()
    }
    pub fn front(&self) -> Front {
        let main = self
            .scenes
            .others
            .iter()
            .find(|(h, _)| *h == self.scenes.main);
        let mut front = match main {
            Some((_, s)) => Front {
                index: s.index,
                sidebar: s.sidebar,
                tabs: s.tabs.clone(),
                closed: s.closed_tabs.clone(),
            },
            None => Front {
                index: self.index,
                sidebar: self.sidebar,
                tabs: self.tabs.clone(),
                closed: self.closed_tabs.clone(),
            },
        };
        let mut away: Vec<usize> = vec![];
        if self.solo {
            away.extend(&self.tabs)
        }
        for (_, s) in self.scenes.others.iter().filter(|(_, s)| s.solo) {
            away.extend(&s.tabs)
        }
        for i in away {
            if !front.tabs.contains(&i) {
                front.closed.forget(i);
                front.tabs.push(i)
            }
        }
        front
    }
    pub fn detach(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(window) = self.elsewhere(i) {
            raise(window, cx);
            return;
        }
        if self.composing(cx) || self.solo && self.tabs == [i] {
            return;
        }
        self.hide_tab(i, w, cx);
        self.closed_tabs.forget(i);
        // Opening a window draws it at once, which needs the desk to be free.
        let desk = cx.entity();
        cx.spawn(async move |_, cx| {
            let _ = cx.update(|cx| open(desk, i, cx));
        })
        .detach();
        cx.notify()
    }
    /// Close this window. Its threads go back to the main one.
    pub fn leave(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.rejoin(w.window_handle(), cx);
        w.remove_window()
    }
    fn rejoin(&mut self, window: AnyWindowHandle, cx: &mut Context<Self>) {
        if self.scenes.here == window {
            self.enter(self.scenes.main);
        }
        let others = &mut self.scenes.others;
        let Some(at) = others.iter().position(|(h, _)| *h == window) else {
            return;
        };
        let (_, stage) = others.remove(at);
        let main = others.iter_mut().find(|(h, _)| *h == self.scenes.main);
        let (tabs, closed) = match main {
            Some((_, s)) => (&mut s.tabs, &mut s.closed_tabs),
            None => (&mut self.tabs, &mut self.closed_tabs),
        };
        for i in stage.tabs {
            if !tabs.contains(&i) {
                closed.forget(i);
                tabs.push(i)
            }
        }
        cx.notify()
    }
    /// Take a thread off the screen, in every window.
    pub fn evict(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let mut empty = vec![];
        for (window, s) in &mut self.scenes.others {
            s.closed_tabs.forget(i);
            s.tabs.retain(|&t| t != i);
            if s.index == i {
                s.index = s.tabs.last().copied().unwrap_or(usize::MAX);
                if s.solo && s.tabs.is_empty() {
                    empty.push(*window)
                }
            }
        }
        for window in empty {
            self.rejoin(window, cx);
            let _ = window.update(cx, |_, w, _| w.remove_window());
        }
        self.closed_tabs.forget(i);
        self.tabs.retain(|&t| t != i);
        if self.index == i {
            self.home(w, cx)
        }
    }
}
pub fn options(wanted: Size<Pixels>, least: Size<Pixels>, title: &str, cx: &App) -> WindowOptions {
    // A laptop screen can be smaller than this, all the more so when Windows
    // enlarges everything. Leave room for its taskbar.
    let mut wanted = wanted;
    if sys::WINDOWS
        && let Some(screen) = cx.primary_display()
    {
        let room = screen.bounds().size;
        wanted = wanted.min(&size(room.width, room.height - px(96.)));
    }
    WindowOptions {
        window_min_size: Some(least),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, wanted, cx))),
        window_background: motion::background(),
        titlebar: Some(TitlebarOptions {
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(16.))),
            title: Some(title.to_owned().into()),
        }),
        ..Default::default()
    }
}
struct Detached(Entity<Desk>);
impl Render for Detached {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0.update(cx, |s, cx| s.page(w, cx))
    }
}
fn open(desk: Entity<Desk>, i: usize, cx: &mut App) {
    let title = desk.read(cx).chats[i].title();
    let options = options(
        size(px(900.), px(760.)),
        size(px(620.), px(480.)),
        &title,
        cx,
    );
    let own = desk.clone();
    let made = cx.open_window(options, move |w, cx| {
        let stage = Stage {
            solo: true,
            index: i,
            tabs: vec![i],
            ..Default::default()
        };
        let window = w.window_handle();
        own.update(cx, |s, _| s.scenes.others.push((window, stage)));
        let weak = own.downgrade();
        w.on_window_should_close(cx, move |w, cx| {
            let _ = weak.update(cx, |s, cx| s.rejoin(w.window_handle(), cx));
            true
        });
        cx.new(|cx| {
            cx.observe_window_activation(w, |view: &mut Detached, w, cx| {
                view.0.update(cx, |s, cx| s.attend(w, cx))
            })
            .detach();
            Detached(own)
        })
    });
    let Ok(window) = made else {
        desk.update(cx, |s, cx| {
            if !s.tabs.contains(&i) {
                s.tabs.push(i)
            }
            cx.notify()
        });
        return;
    };
    let _ = window.update(cx, |_, w, cx| {
        w.activate_window();
        desk.update(cx, |s, cx| {
            s.enter(w.window_handle());
            s.activate(i, w, cx)
        })
    });
}
