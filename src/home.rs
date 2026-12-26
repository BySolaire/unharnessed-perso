use super::*;
fn location() -> Option<PathBuf> {
    workspace::directory().map(|p| p.join("projects.json"))
}
pub fn load() -> Vec<PathBuf> {
    location()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|data| serde_json::from_slice::<Vec<PathBuf>>(&data).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.is_absolute())
        .take(6)
        .collect()
}
fn save(paths: &[PathBuf]) -> std::io::Result<()> {
    let Some(p) = location() else { return Ok(()) };
    std::fs::create_dir_all(p.parent().unwrap())?;
    workspace::atomic(&p, &serde_json::to_vec(paths)?)
}
pub fn remember(paths: &mut Vec<PathBuf>, path: &PathBuf) {
    if threads::loose(path) {
        return;
    }
    paths.retain(|p| p != path);
    paths.insert(0, path.clone());
    paths.truncate(6);
    if let Err(e) = save(paths) {
        eprintln!("Projets récents : {e}")
    }
}

// Preserve the 686 pt reading grid and taper the inset continuously to 12 pt.
pub fn margin(width: f32) -> f32 {
    ((width - theme::column()) * 0.5).max(12. + ((width - 448.) * 0.08).clamp(0., 13.))
}
const TITLE_CENTER: f32 = 0.43;
/// The field covers the whole panel and leaves out the composer.
pub fn vista(t: f32, paused: bool, m: look::Page, title: Headline) -> Div {
    let hole = field::Hole {
        x: m.gap(),
        y: m.height - m.foot - m.tray,
        width: m.column,
        height: m.tray,
        radius: look::RADIUS,
    };
    // The quiet zone stays behind the wordmark, above the composer.
    let center = title.height * TITLE_CENTER / m.height;
    div()
        .absolute()
        .size_full()
        .inset_0()
        .overflow_hidden()
        .opacity(t)
        .child(field::backdrop(center, paused, Some(hole)))
}
// The field fills the panel, but the wordmark belongs to the free space above
// the editor. Only lift it when a tall draft would encroach on its clear space.
#[derive(Copy, Clone)]
pub struct Headline {
    pub alpha: f32,
    pub height: f32,
    pub narrow: bool,
}
impl Headline {
    pub fn view(self, visibility: f32) -> Div {
        let pt = if self.narrow { 37. } else { 46. };
        col()
            .absolute()
            .inset_0()
            .w_full()
            .h(px(self.height * TITLE_CENTER + pt * 0.705))
            .max_h_full()
            .opacity(self.alpha * visibility)
            .items_center()
            .justify_end()
            .child(ui::brand(pt))
    }
}
impl Desk {
    pub fn choose_home(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing || self.welcome.read(cx).composing() {
            return;
        }
        self.recents_open = !self.recents_open;
        self.recent_choice = 0;
        w.focus(&self.welcome.focus_handle(cx));
        cx.notify();
    }
    pub fn choose_recent(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        self.recents_open = false;
        // After the recent folders: another folder, then no project at all.
        if i == self.recent.len() + 1 {
            self.discuss(w, cx);
            return;
        }
        let Some(p) = self.recent.get(i).cloned().filter(|p| p.is_dir()) else {
            self.open(&OpenProject, w, cx);
            cx.notify();
            return;
        };
        if self.index == usize::MAX && !self.welcome.read(cx).content.is_empty() {
            self.add(p, w, cx);
        } else if let Some(ix) = self
            .chats
            .iter()
            .rposition(|c| c.path == p && !c.meta.archived)
        {
            self.activate(ix, w, cx)
        } else {
            self.add(p, w, cx)
        }
    }
    pub fn step_recent(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        if self.overlay.is_some() || !self.recents_open || self.index != usize::MAX {
            return false;
        }
        self.recent_choice = (self.recent_choice as isize + step)
            .rem_euclid((self.recent.len() + 2) as isize) as usize;
        cx.stop_propagation();
        cx.notify();
        true
    }
    fn chooser(&self, short: bool, cx: &mut Context<Self>) -> AnyElement {
        let mut menu = ui::popover().p(px(6.)).child(
            row()
                .justify_between()
                .px_2()
                .h(px(27.))
                .child(label(if self.recent.is_empty() {
                    "Où travailler ?"
                } else {
                    "Projets récents"
                }))
                .when(!self.recent.is_empty(), |d| {
                    d.child(
                        label("Effacer la liste")
                            .id("recent-clear")
                            .cursor_pointer()
                            .hover(|d| d.text_color(rgb(ICE)))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.recent.clear();
                                s.recents_open = false;
                                if s.store.writable() {
                                    let _ = save(&[]);
                                }
                                cx.notify()
                            })),
                    )
                }),
        );
        for (i, p) in self.recent.iter().enumerate() {
            let path = p.display().to_string();
            menu = menu.child(
                row()
                    .id(("choose-recent", i))
                    .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(path.clone())).into())
                    .group(lunicons::GROUP)
                    .h(px(if short { 32. } else { 36. }))
                    .gap_2()
                    .px_2()
                    .cursor_pointer()
                    .child(motion::menu_cursor(self.recent_choice == i))
                    .on_mouse_move(cx.listener(move |s, _, _, cx| {
                        if s.recent_choice != i {
                            s.recent_choice = i;
                            cx.notify()
                        }
                    }))
                    .child(lunicons::control("folder", 15., DIM, false))
                    .child(
                        div()
                            .max_w(px(144.))
                            .truncate()
                            .text_size(px(14.))
                            .child(navigation::project(p)),
                    )
                    .child(
                        label(navigation::short_path(p))
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_right(),
                    )
                    .child(ui::icon("right", 12.))
                    .on_click(cx.listener(move |s, _, w, cx| s.choose_recent(i, w, cx))),
            );
        }
        let n = self.recent.len();
        for (i, icon, text, key) in [
            (n, "plus", "Autre dossier…", "⌘ O"),
            (n + 1, "thread", "Sans projet", ""),
        ] {
            menu = menu.child(
                row()
                    .id(("pick-other", i))
                    .group(lunicons::GROUP)
                    .h(px(if short { 32. } else { 36. }))
                    .px_2()
                    .gap_2()
                    .cursor_pointer()
                    .child(motion::menu_cursor(self.recent_choice == i))
                    .on_mouse_move(cx.listener(move |s, _, _, cx| {
                        if s.recent_choice != i {
                            s.recent_choice = i;
                            cx.notify()
                        }
                    }))
                    .child(lunicons::control(icon, 16., DIM, false))
                    .child(div().text_size(px(14.)).flex_1().child(text))
                    .when(!key.is_empty(), |d| d.child(ui::keycap(key)))
                    .on_click(cx.listener(move |s, _, w, cx| s.choose_recent(i, w, cx))),
            );
        }
        div()
            .absolute()
            .left_0()
            .bottom_full()
            .mb_2()
            .w_full()
            .max_w(px(470.))
            .occlude()
            .child(motion::appear(menu, "recent-choices", 140, 4.))
            .into_any_element()
    }
    pub fn landing(&self, m: look::Page, title: Headline, cx: &mut Context<Self>) -> Div {
        let draft = !self.welcome.read(cx).content.is_empty();
        let top = row()
            .items_end()
            .child(
                ui::square("open-home", "plus")
                    .mb(px(9.))
                    .tooltip(|_, cx| cx.new(|_| ui::Tip("Ouvrir un projet  ⌘ O")).into())
                    .on_click(cx.listener(|s, _, w, cx| s.open(&OpenProject, w, cx))),
            )
            .child(m.field(self.welcome.clone(), None).on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    s.recents_open = false;
                    w.focus(&s.welcome.focus_handle(cx));
                    cx.notify()
                }),
            ))
            .child(div().flex_1())
            .child(
                ui::press(
                    "prepare",
                    "up",
                    if draft {
                        ui::Press::Ready
                    } else {
                        ui::Press::Off
                    },
                )
                .mb(px(9.))
                .tooltip(|_, cx| {
                    cx.new(|_| ui::Tip("Choisir le projet sans envoyer  ↵"))
                        .into()
                })
                .on_click(cx.listener(|s, _, w, cx| s.choose_home(w, cx))),
            );
        let strip = row()
            .gap_2()
            .child(
                row()
                    .id("home-project")
                    .group(lunicons::GROUP)
                    .cursor_pointer()
                    .px_1()
                    .gap(px(6.))
                    .h(px(25.))
                    .child(motion::surface(7., 0x333335, None))
                    .child(lunicons::control(
                        "folder",
                        14.,
                        look::SOFT,
                        self.recents_open,
                    ))
                    .child(label("Choisir un projet").text_color(rgb(look::SOFT)))
                    .child(motion::chevron(self.recents_open, true, 11.))
                    .on_click(cx.listener(|s, _, w, cx| s.choose_home(w, cx))),
            )
            .child(div().flex_1())
            .child(
                label(if self.cli.is_none() {
                    "CLI à configurer"
                } else if draft && m.column > 510. {
                    "Brouillon · aucun envoi à l’ouverture"
                } else {
                    "Brouillon local"
                })
                .min_w_0()
                .truncate(),
            );
        let composer = m
            .composer(top, strip)
            .when(self.recents_open, |d| d.child(self.chooser(m.short, cx)));
        let stage = col()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .items_center()
            .child(title.view(1.))
            .when_some(
                self.closed_tabs
                    .last()
                    .or_else(|| self.tabs.last().copied()),
                |d, i| {
                    let c = &self.chats[i];
                    let name = c.title();
                    let closed = self.closed_tabs.last() == Some(i);
                    let tip = format!(
                        "{} · {} · {}",
                        if closed {
                            "Rouvrir  ⇧ ⌘ T"
                        } else {
                            "Afficher"
                        },
                        navigation::project(&c.path),
                        name
                    );
                    d.child(
                        row()
                            .absolute()
                            .top(px(
                                title.height * TITLE_CENTER + if m.short { 38. } else { 48. }
                            ))
                            .h(px(34.))
                            .opacity(title.alpha)
                            .rounded_full()
                            .border_1()
                            .border_color(rgba(0xffffff26))
                            .bg(rgb(NIGHT))
                            .id("reopen-last")
                            .cursor_pointer()
                            .px_3()
                            .gap_2()
                            .hover(|d| d.bg(rgb(PANEL)))
                            .when(closed, |d| d.child(label("Rouvrir")))
                            .child(
                                label(chrome::caption(name, 205., 13., cx))
                                    .text_size(px(13.))
                                    .text_color(rgb(TEXT)),
                            )
                            .child(ui::glyph("right", 12., DIM))
                            .tooltip(move |_, cx| {
                                cx.new(|_| navigation::PathTip(tip.clone())).into()
                            })
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if closed {
                                    s.reopen_tab(w, cx)
                                } else {
                                    s.reveal_tab(i, w, cx)
                                }
                            })),
                    )
                },
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    s.recents_open = false;
                    w.focus(&s.welcome.focus_handle(cx));
                    cx.notify()
                }),
            );
        col()
            .relative()
            .flex_1()
            .min_h_0()
            .child(vista(1., self.field_paused || self.dim_stage(), m, title))
            .child(stage)
            .child(composer)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn resizing_does_not_jump_when_crossing_compact_width() {
        for width in 449..1200 {
            let w = width as f32;
            let delta = 1. - 2. * (super::margin(w) - super::margin(w - 1.));
            assert!((0.0..=1.0).contains(&delta));
        }
    }
    #[test]
    fn reading_grid() {
        for w in 448..2550 {
            let inner = w as f32 - 2. * super::margin(w as f32);
            assert!((424.0..=736.).contains(&inner));
        }
    }
}
