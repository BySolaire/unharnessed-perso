use super::*;
use serde_json::Value;
use std::path::Path;
#[derive(Default, Copy, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Tab {
    #[default]
    Files,
    Git,
    Kernel,
}
enum Page {
    Dir(Vec<(bool, PathBuf)>),

    Error(String),
}
#[derive(Default)]
pub struct State {
    /// Nothing is open yet: the panel lists what it can show.
    pub choosing: bool,
    pub wide: bool,
    pub width: Option<f32>,
    pub book: files::Book,
    pub terminal: Option<Entity<terminal::Terminal>>,
    pub term_open: bool,
    pub zoom: bool,
    pub tab: Tab,
    path: PathBuf,
    page: Option<Page>,
    pending: Option<Receiver<Page>>,
    commands: Vec<Value>,
    variables: Vec<Value>,
    pub selected: Option<String>,
    pub tail: String,
}
fn inspect(root: &Path, rel: &Path) -> Result<Page, String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let file = root.join(rel).canonicalize().map_err(|e| e.to_string())?;
    if !file.starts_with(&root) {
        return Err("Chemin hors projet".into());
    }
    if file.is_dir() {
        let mut list: Vec<_> = std::fs::read_dir(file)
            .map_err(|e| e.to_string())?
            .flatten()
            .filter_map(|f| {
                let ty = f.file_type().ok()?;
                if (!ty.is_file() && !ty.is_dir()) || f.file_name() == ".git" {
                    return None;
                }
                Some((ty.is_dir(), rel.join(f.file_name())))
            })
            .collect();
        list.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        return Ok(Page::Dir(list));
    }
    Err("Dossier introuvable".into())
}
impl State {
    pub fn poll(&mut self) -> bool {
        if let Some(page) = self.pending.as_ref().and_then(|r| r.try_recv().ok()) {
            self.page = Some(page);
            self.pending = None;
            return true;
        }
        false
    }
    pub fn update(&mut self, v: Value) {
        if let Some(rows) = v["commands"].as_array() {
            self.commands = rows.clone()
        }
        if let Some(rows) = v["variables"].as_array() {
            self.variables = rows.clone()
        }
    }
}
impl Chat {
    pub fn reload(&mut self) {
        match self.dock.tab {
            Tab::Git => self.refresh(),
            Tab::Kernel => {
                if let Some(id) = &self.dock.selected {
                    self.dock.tail = "Lecture…".into();
                    if self.agent.tx.send(Input::Tail(id.clone())).is_err() {
                        self.dock.tail = "Agent indisponible".into()
                    }
                }
            }
            Tab::Files => {
                let root = self.path.clone();
                let rel = self.dock.path.clone();
                let (tx, rx) = channel();
                self.dock.pending = Some(rx);
                self.dock.page = None;
                std::thread::spawn(move || {
                    let _ = tx.send(inspect(&root, &rel).unwrap_or_else(Page::Error));
                });
            }
        }
    }
}
impl Desk {
    pub fn panel(&self, c: &Chat, width: f32, cx: &mut Context<Self>) -> Div {
        let d = &c.dock;
        if d.choosing {
            return self.surfaces(c, cx);
        }
        let mut tabs = row()
            .id("dock-controls")
            .relative()
            .gap_1()
            .flex_shrink_0()
            .child(motion::indicator(motion::Strip::Dock, d.tab as usize));
        for (key, hint, tab) in [
            ("files6", "Fichiers", Tab::Files),
            ("branch6", "Git · modifications", Tab::Git),
            ("kernel6", "Kernel", Tab::Kernel),
        ] {
            tabs = tabs.child(
                ui::tinted_action(key, hint, if d.tab == tab { ICE } else { 0xb5c1ce }).on_click(
                    cx.listener(move |s, _, w, cx| {
                        let c = &mut s.chats[s.index];
                        c.dock.tab = tab;
                        c.dock.zoom = false;
                        c.dock.book.cancel_open();
                        c.reload();
                        w.focus(&c.editor.focus_handle(cx));
                        cx.notify()
                    }),
                ),
            )
        }
        tabs = tabs
            .child(
                label(match d.tab {
                    Tab::Git => "Git",
                    Tab::Files => "Fichiers",
                    Tab::Kernel => "Kernel",
                })
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(0xd3d3d8))
                .flex_1()
                .truncate(),
            )
            .child(
                ui::tinted_action(
                    "term",
                    "Terminal  ⌃ `",
                    if d.term_open { ICE } else { 0xb5c1ce },
                )
                .on_click(cx.listener(|s, _, w, cx| s.toggle_term(w, cx))),
            )
            .child(
                ui::action("refresh6", "Actualiser · vérifier le fichier ouvert").on_click(
                    cx.listener(|s, _, _, cx| {
                        if s.chats[s.index].dock.tab == Tab::Files
                            && s.chats[s.index].dock.book.current().is_some()
                        {
                            s.reload_code(cx)
                        } else {
                            s.chats[s.index].reload();
                        }
                        cx.notify()
                    }),
                ),
            )
            .child(
                ui::action(
                    if d.wide { "shrink" } else { "expand" },
                    "Agrandir ou réduire le panneau",
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    let d = &mut s.chats[s.index].dock;
                    d.wide = !d.wide;
                    cx.notify()
                })),
            );
        let mut panel = col()
            .bg(motion::glass(0x151517cf))
            .border_l_1()
            .border_color(rgba(0xf0f6ff10))
            .size_full()
            .min_w_0()
            .p_3()
            .gap_2()
            .child(tabs.pb_2().border_b_1().border_color(rgb(EDGE)));
        if !d.zoom {
            let page = match d.tab {
                Tab::Git => self.review(c, width, cx).into_any_element(),
                Tab::Kernel => self.kernel(d, cx).into_any_element(),
                Tab::Files => self.file_page(c, width, cx).into_any_element(),
            };
            panel = panel.child(motion::appear(
                col().flex_1().min_h_0().child(page),
                ("dock-page", d.tab as usize),
                155,
                4.,
            ));
        }
        if d.term_open {
            if let Some(t) = &d.terminal {
                panel = panel.child(motion::appear(
                    div()
                        .when(d.zoom, |v| v.flex_1())
                        .when(!d.zoom, |v| v.h(relative(0.35)))
                        .min_h(px(100.))
                        .overflow_hidden()
                        .child(t.clone()),
                    "terminal-in",
                    160,
                    4.,
                ))
            }
        }
        panel
    }
    pub fn tree(&self, c: &Chat, cx: &mut Context<Self>) -> Div {
        let d = &c.dock;
        let panel = col().flex_1().min_h_0().gap_2().child(
            row()
                .gap_1()
                .when(d.path.parent().is_some(), |r| {
                    r.child(ui::action("back", "Dossier parent").on_click(cx.listener(
                        |s, _, _, cx| {
                            let c = &mut s.chats[s.index];
                            c.dock.path.pop();
                            c.dock.book.cancel_open();
                            c.reload();
                            cx.notify()
                        },
                    )))
                })
                .child(
                    label(if d.path.as_os_str().is_empty() {
                        "Racine du projet".into()
                    } else {
                        d.path.display().to_string()
                    })
                    .truncate()
                    .flex_1(),
                ),
        );
        match &d.page {
            None => panel.child(label("Lecture…")),
            Some(Page::Error(e)) => panel.child(label(e.clone())),
            Some(Page::Dir(rows)) => panel.child(
                col()
                    .id("tree")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(rows.is_empty(), |d| d.child(label("Dossier vide")))
                    .children(
                        rows.iter()
                            .enumerate()
                            .take(1000)
                            .map(|(i, (folder, path))| {
                                let p = path.clone();
                                let dir = *folder;
                                row()
                                    .id(("entry", i))
                                    .flex_shrink_0()
                                    .rounded_md()
                                    .p_2()
                                    .gap_2()
                                    .cursor_pointer()
                                    .hover(|d| d.bg(rgb(0x212932)))
                                    .when(dir, |d| d.child(ui::glyph("folder", 16., 0x9ac4df)))
                                    .when(!dir, |d| d.child(icons::path(&p, 16.)))
                                    .child(
                                        div().text_size(px(14.)).truncate().child(
                                            p.file_name()
                                                .unwrap_or_default()
                                                .to_string_lossy()
                                                .to_string(),
                                        ),
                                    )
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        if dir {
                                            let c = &mut s.chats[s.index];
                                            c.dock.book.cancel_open();
                                            c.dock.path = p.clone();
                                            c.reload();
                                            cx.notify()
                                        } else {
                                            s.open_code(p.clone(), w, cx)
                                        }
                                    }))
                            }),
                    )
                    .when(rows.len() > 1000, |d| {
                        d.child(label("Liste limitée à 1 000 entrées"))
                    }),
            ),
        }
    }
    fn kernel(&self, d: &State, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut body = col()
            .gap_2()
            .child(label(format!("PROCESSUS   ·   {}", d.commands.len())));
        if d.commands.is_empty() {
            body = body.child(label("Aucun processus signalé par cette session."))
        }
        for (i, p) in d.commands.iter().enumerate() {
            let Some(id) = p["id"].as_str() else { continue };
            let active = d.selected.as_deref() == Some(id);
            let handle = id.to_string();
            let mut info = if p["status"] == "running" {
                "● En cours".to_owned()
            } else if p["killed"] == true {
                "Arrêté".into()
            } else {
                format!("Terminé · code {}", p["exitCode"])
            };
            if let Some(ports) = p["ports"].as_array() {
                for port in ports {
                    info.push_str(&format!("   :{port}"))
                }
            }
            body = body.child(
                col()
                    .id(("process", i))
                    .bg(rgb(0x1c232b))
                    .p_3()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(0x333335)))
                    .child(label(info).text_color(rgb(ICE)))
                    .child(
                        div()
                            .font_family(sys::MONO)
                            .text_xs()
                            .child(p["command"].as_str().unwrap_or(id).to_owned()),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let c = &mut s.chats[s.index];
                        c.dock.selected = (!active).then(|| handle.clone());
                        c.reload();
                        cx.notify()
                    })),
            );
            if active {
                body = body.child(
                    div()
                        .id("tail")
                        .max_h(px(240.))
                        .overflow_y_scroll()
                        .bg(rgb(0x0b0e12))
                        .rounded_md()
                        .p_2()
                        .font_family(sys::MONO)
                        .text_xs()
                        .child(if d.tail.is_empty() {
                            "Aucune sortie".into()
                        } else {
                            d.tail.clone()
                        }),
                )
            }
        }
        body = body.child(label(format!("VARIABLES   ·   {}", d.variables.len())).mt_4());
        for var in &d.variables {
            body = body.child(
                row()
                    .gap_2()
                    .child(
                        div()
                            .font_family(sys::MONO)
                            .text_xs()
                            .truncate()
                            .flex_1()
                            .child(var["name"].as_str().unwrap_or_default().to_owned()),
                    )
                    .child(label(var["type"].as_str().unwrap_or_default().to_owned())),
            )
        }
        div().flex_1().id("runtime").overflow_y_scroll().child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::{Page, State, inspect};
    use std::path::Path;
    #[test]
    fn preview() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("x.rs"), "été").unwrap();
        assert!(matches!(inspect(root,Path::new("")),Ok(Page::Dir(rows)) if rows.len()==1));
        assert!(inspect(root, Path::new("..")).is_err());
        std::fs::write(root.join("bin"), [0]).unwrap();
        assert!(crate::disk::load(root, Path::new("bin")).is_err());
    }
    #[test]
    fn notifications() {
        let mut d = State::default();
        d.update(serde_json::json!({"commands":[{"id":"a"}]}));
        d.update(serde_json::json!({"variables":[{"name":"x"}]}));
        assert_eq!(d.commands.len(), 1);
        assert_eq!(d.variables.len(), 1);
    }
}
