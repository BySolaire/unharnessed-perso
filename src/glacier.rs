//! Glacier — native view, no browser or network resources. The tour never launches
//! a session. Only an explicit final Open action may hand a path to Desk::add.
use super::*;
use gpui::StyledImage;
use std::time::Instant;
const STEPS: [&str; 6] = [
    "BIENVENUE",
    "INSTALLATION",
    "MODÈLE",
    "PROJET",
    "REVUE",
    "PRÊT",
];
const FAMILIES: [(&str, &str); 4] = [
    ("GPT", "OpenAI"),
    ("Claude", "Anthropic"),
    ("Gemini", "Google"),
    ("DeepSeek", "DeepSeek"),
];
const MINT: u32 = 0x9fe5c3;
#[derive(Default)]
pub struct Tour {
    page: usize,
    model: Option<usize>,
    folder: Option<PathBuf>,
    review: Option<bool>,
    note: Option<String>,
}
fn marker() -> Option<PathBuf> {
    workspace::directory().map(|d| d.join("glacier-v2.seen"))
}
fn mark_seen(p: &std::path::Path) -> std::io::Result<()> {
    use sys::Careful;
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .private()
        .open(p)
    {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}
fn name(path: &std::path::Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
fn art(key: &'static str) -> Img {
    img(ImageSource::Resource(Resource::Embedded(key.into()))).object_fit(ObjectFit::Fill)
}
fn thaw(t: f32, row: usize) -> f32 {
    let delay = 0.08 + 0.038 * row.abs_diff(20) as f32 + 0.014 * ((row * 7) % 5) as f32;
    1. - motion::ease((t - delay) / 0.67)
}
// Static relief (including the fine wave traces) is uploaded once. Only the reveal,
// glints following the two cubic curves and the two rings are painted per frame.
fn glint(a: f32, t: f32) -> (f32, f32) {
    let k = (t * 2.).min(1.);
    let cubic = |p: f32, c: f32, d: f32, q: f32, v: f32| {
        let r = 1. - v;
        r * r * r * p + 3. * r * r * v * c + 3. * r * v * v * d + v * v * v * q
    };
    if t < 0.5 {
        (
            cubic(-8., 270., 460., 750., k),
            cubic(200. + a * 14., 60. + a * 8., 410. + a * 14., 220., k),
        )
    } else {
        let v = t * 2. - 1.;
        (
            cubic(750., 950., 1110., 1508., v),
            cubic(220., 70. - a * 15., 400. + a * 5., 153. + a * 18., v),
        )
    }
}
pub fn landscape(alpha: f32, hero: bool, done: bool, width: f32, height: f32) -> Div {
    let side = (width * 0.084).clamp(84., 132.).min(height * 0.154);
    let outer = side * 1.875;
    let mut scene = div()
        .absolute()
        .inset_0()
        .size_full()
        .overflow_hidden()
        .bg(rgb(NIGHT))
        .child(
            div()
                .size_full()
                .opacity(alpha)
                .child(art("glacier-fjord.webp").size_full()),
        );
    if !hero {
        return scene;
    }
    let key = if done { "confluence" } else { "horizon" };
    let waves = canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let run = motion::active(w);
            let t = w.with_global_id(key.into(), |id, w| {
                w.with_element_state(id, |prev: Option<Instant>, _| {
                    let start = prev.unwrap_or_else(Instant::now);
                    (start.elapsed().as_secs_f32(), start)
                })
            });
            if run {
                w.request_animation_frame()
            }
            let h = f32::from(b.size.height);
            let width = f32::from(b.size.width);
            if !done && t < 1.6 && !motion::reduce() {
                for i in 0..32 {
                    let v = thaw(t, i);
                    if v > 0. {
                        let y = h * i as f32 / 32.;
                        let mut ink: Hsla = rgb(NIGHT).into();
                        ink.a = v;
                        w.paint_quad(fill(
                            Bounds::new(
                                b.origin + point(px(0.), px(y.floor())),
                                size(b.size.width, px((h / 32.).ceil() + 1.)),
                            ),
                            ink,
                        ))
                    }
                }
            }
            let rise = if motion::reduce() {
                1.
            } else {
                motion::ease((t - 0.18) / 0.7)
            };
            let cy = h * 0.66;
            let center = b.origin + point(px(width * 0.5), px(cy));
            for (ratio, alpha) in [(0.94, 0.17), (1.28, 0.08)] {
                let radius = side * (ratio + if run { 0.018 * (t * 1.75).sin() } else { 0. });
                let mut ink: Hsla = rgb(ICE).into();
                ink.a = alpha * rise;
                w.paint_quad(
                    outline(
                        Bounds::new(
                            center - point(px(radius), px(radius)),
                            size(px(radius * 2.), px(radius * 2.)),
                        ),
                        ink,
                        BorderStyle::Solid,
                    )
                    .corner_radii(px(radius)),
                )
            }
            if run {
                for i in 0..5 {
                    let a = i as f32 * 3. - 7.;
                    let elapsed = t - 0.15 - i as f32 * 0.69;
                    if elapsed < 0. {
                        continue;
                    }
                    let u = (elapsed / (5. + i as f32 * 0.57)).fract();
                    let (x, y) = glint(a, u);
                    let pos = b.origin
                        + point(
                            px(x * width / 1500.),
                            px(cy + (y - 220.) * (h * 0.45).min(500.) / 440.),
                        );
                    for (radius, lum) in [(4.5, 0.1), (1.65, 0.96)] {
                        let mut ink: Hsla = rgb(0xbdeeff).into();
                        ink.a = lum * (u * std::f32::consts::PI).sin() * rise;
                        w.paint_quad(
                            fill(
                                Bounds::new(
                                    pos - point(px(radius), px(radius)),
                                    size(px(2. * radius), px(2. * radius)),
                                ),
                                ink,
                            )
                            .corner_radii(px(radius)),
                        )
                    }
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full();
    let tile = div()
        .size(px(outer))
        .child(art("glacier-core.png").size_full())
        .when(done, |d| {
            d.child(
                row()
                    .absolute()
                    .bottom(px(side * 0.35))
                    .right(px(side * 0.35))
                    .size(px(31.))
                    .justify_center()
                    .rounded_full()
                    .border_2()
                    .border_color(rgb(NIGHT))
                    .bg(rgb(MINT))
                    .child(ui::glyph("check", 16., NIGHT)),
            )
        });
    scene = scene.child(waves).child(
        div()
            .absolute()
            .left(px((width - outer) * 0.5))
            .top(px(height * 0.66 - outer * 0.5))
            .child(motion::appear(
                tile,
                if done { "complete-logo" } else { "intro-logo" },
                610,
                14.,
            )),
    );
    scene
}
pub fn pill(title: &'static str, primary: bool) -> Stateful<Div> {
    row()
        .id(title)
        .group(rune::GROUP)
        .flex_shrink_0()
        .h(px(39.))
        .px_4()
        .gap_3()
        .text_size(px(15.))
        .rounded_full()
        .border_1()
        .cursor_pointer()
        .justify_center()
        .border_color(if primary {
            rgb(0xe9f7fe)
        } else {
            rgba(0xd3ebff30)
        })
        .bg(rgb(if primary { 0xeff9ff } else { 0x11161c }))
        .text_color(rgb(if primary { NIGHT } else { 0xd7e0e8 }))
        .child(motion::surface(
            22.,
            if primary { ICE } else { 0x25313a },
            None,
        ))
        .child(title)
        .when(primary, |d| d.child(ui::glyph("right", 14., NIGHT)))
}
fn panel() -> Div {
    col()
        .rounded(px(16.))
        .border_1()
        .border_color(rgb(EDGE))
        .bg(rgb(PANEL))
        .shadow_lg()
        .overflow_hidden()
}
pub fn eyebrow(title: &'static str) -> Div {
    row()
        .gap_3()
        .child(div().h(px(1.)).w(px(25.)).bg(rgb(ICE)))
        .child(
            label(title)
                .font_family(sys::MONO)
                .text_size(px(11.))
                .text_color(rgb(0xb1ccdb)),
        )
}
fn code(s: &'static str) -> Div {
    div()
        .font_family(sys::MONO)
        .text_size(px(12.))
        .line_height(px(25.))
        .px_4()
        .child(s)
}
fn text_pair(top: impl Into<SharedString>, bottom: impl Into<SharedString>) -> Div {
    col()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(div().truncate().child(top.into()))
        .child(label(bottom).truncate())
}
impl Desk {
    pub fn initial_tour(&mut self) {
        if self.store.writable()
            && !self.store.recovered
            && self.store.warning.is_none()
            && marker().is_some_and(|p| !p.exists())
        {
            self.tour = Some(Tour::default())
        }
    }
    pub fn can_tour(&self) -> bool {
        !self.choosing
            && !self.confirming
            && !self.chats.iter().any(|c| {
                c.run.start.is_some()
                    || c.status == "En cours"
                    || c.queue.automatic()
                    || c.run.permission.is_some()
                    || c.review.busy
            })
    }
    pub fn show_tour(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_tour() {
            return;
        }
        self.close_overlay(w, cx);
        self.drag = None;
        self.cli = setup::binary();
        self.setup_note = None;
        self.tour = Some(Tour::default());
        w.focus(&self.focus);
        cx.notify()
    }
    fn leave_tour(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        self.tour = None;
        if self.store.writable()
            && let Some(p) = marker()
            && let Err(e) = mark_seen(&p)
        {
            eprintln!("Introduction : {e}")
        }
        if let Some(c) = self
            .chats
            .get(self.index)
            .filter(|c| !c.dormant && !c.browsing)
        {
            w.focus(&c.editor.focus_handle(cx))
        } else if self.index == usize::MAX {
            w.focus(&self.welcome.focus_handle(cx))
        } else {
            w.focus(&self.focus)
        }
        cx.notify()
    }
    fn tour_step(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        if let Some(t) = self.tour.as_mut() {
            t.page = i.min(5);
            t.note = None;
            cx.notify()
        }
    }
    fn tour_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        self.choosing = true;
        let result = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Sélectionner le dossier".into()),
        });
        cx.spawn_in(w, async move |desk, cx| {
            let answer = result.await;
            let _ = desk.update_in(cx, |s, _, cx| {
                s.choosing = false;
                if let Some(t) = s.tour.as_mut() {
                    match answer {
                        Ok(Ok(Some(mut p))) => {
                            t.folder = p.pop();
                            t.note = None
                        }
                        Ok(Ok(None)) => {}
                        _ => t.note = Some("Sélection impossible. Réessaie.".into()),
                    }
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn tour_next(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            return;
        }
        let Some(t) = self.tour.as_ref() else { return };
        if t.page < 5 {
            self.tour_step(t.page + 1, cx);
            return;
        }
        let folder = t.folder.clone();
        let family = t.model.map(|i| FAMILIES[i].0);
        if let Some(path) = folder {
            if !path.is_dir() {
                let t = self.tour.as_mut().unwrap();
                t.note = Some("Dossier introuvable. Choisis un autre dossier à l’étape 04.".into());
                cx.notify();
                return;
            }
            self.cli = setup::binary();
            if self.cli.is_none() {
                self.tour_step(1, cx);
                return;
            }
            self.leave_tour(w, cx);
            self.add(path, w, cx);
            self.chats[self.index].suggested = family;
        } else {
            self.leave_tour(w, cx)
        }
    }
    fn tour_body(&self, t: &Tour, room: f32, cx: &mut Context<Self>) -> Div {
        let wide = room.min(660.);
        let cli = self.cli.is_some();
        let content = match t.page {
            1 => panel()
                .w(px(wide))
                .p_4()
                .gap_3()
                .child(
                    row()
                        .gap_3()
                        .child(ui::glyph("term", 24., ICE))
                        .child(text_pair(
                            "Unharnessed CLI",
                            self.cli
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| {
                                    "Installe le CLI ou sélectionne son exécutable.".into()
                                }),
                        ))
                        .child(
                            label(if cli { "Détecté" } else { "Non détecté" })
                                .text_color(rgb(if cli { MINT } else { 0xf6c991 })),
                        ),
                )
                .child(
                    col()
                        .py_2()
                        .rounded_lg()
                        .bg(rgb(NIGHT))
                        .child(code("› unharnessed --mode acp").text_color(rgb(ICE)))
                        .child(
                            code("Aucune commande exécutée pendant la détection.")
                                .text_color(rgb(DIM)),
                        ),
                )
                .child(
                    row()
                        .gap_2()
                        .child(
                            icon_btn("Choisir le CLI…", "folder", ICE)
                                .on_click(cx.listener(|s, _, w, cx| s.select_cli(w, cx))),
                        )
                        .child(btn("Détecter").on_click(cx.listener(|s, _, _, cx| {
                            s.cli = setup::binary();
                            s.setup_note = None;
                            cx.notify()
                        })))
                        .child(
                            btn("Site officiel ↗")
                                .on_click(|_, _, cx| cx.open_url("https://unharnessed.dev/fr")),
                        ),
                )
                .when_some(self.setup_note.clone(), |d, n| {
                    d.child(label(n).text_color(rgb(ICE)))
                }),
            2 => col()
                .gap_4()
                .w(px(room.min(860.)))
                .child(row().gap_3().children(FAMILIES.iter().enumerate().map(
                    |(i, &(title, host))| {
                        let selected = t.model == Some(i);
                        let item = panel()
                            .h(px(143.))
                            .p_4()
                            .gap_1()
                            .when(selected, |d| d.border_color(rgb(ICE)).bg(rgb(SELECT)))
                            .child(
                                row()
                                    .justify_between()
                                    .child(
                                        icons::model(&serde_json::Value::String(title.into()))
                                            .small(28.),
                                    )
                                    .child(
                                        div()
                                            .rounded_full()
                                            .size(px(16.))
                                            .border_1()
                                            .border_color(rgb(if selected {
                                                ICE
                                            } else {
                                                0x48515a
                                            }))
                                            .p(px(3.))
                                            .when(selected, |d| {
                                                d.child(
                                                    div().rounded_full().size_full().bg(rgb(ICE)),
                                                )
                                            }),
                                    ),
                            )
                            .child(div().flex_1())
                            .child(div().text_size(px(19.)).child(title))
                            .child(label(host));
                        div()
                            .id(("family", i))
                            .flex_1()
                            .cursor_pointer()
                            .rounded_xl()
                            .hover(|d| d.opacity(0.82))
                            .child(motion::appear(
                                item,
                                ("family-in", i),
                                200 + i as u64 * 70,
                                10.,
                            ))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(t) = s.tour.as_mut() {
                                    t.model = (!selected).then_some(i);
                                    cx.notify()
                                }
                            }))
                    },
                )))
                .child(
                    row()
                        .gap_2()
                        .child(label("Facultatif · aucun changement dans le CLI.").flex_1())
                        .when(cli, |d| {
                            d.child(
                                icon_btn("Configurer les fournisseurs", "accounts", ICE)
                                    .on_click(cx.listener(|s, _, w, cx| s.tour_providers(w, cx))),
                            )
                        }),
                ),
            3 => {
                let mut list = col().w(px(wide)).gap_2().child(
                    row()
                        .gap_3()
                        .p_3()
                        .rounded_xl()
                        .bg(rgb(PANEL))
                        .border_1()
                        .border_color(rgb(EDGE))
                        .child(ui::glyph("folder", 23., ICE))
                        .child(text_pair(
                            t.folder
                                .as_ref()
                                .map(|p| name(p))
                                .unwrap_or_else(|| "Aucun dossier choisi".into()),
                            t.folder
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| "Tu peux aussi continuer sans projet.".into()),
                        ))
                        .child(
                            pill("Choisir…", false)
                                .on_click(cx.listener(|s, _, w, cx| s.tour_folder(w, cx))),
                        )
                        .when(t.folder.is_some(), |d| {
                            d.child(ui::action("close", "Retirer le dossier").on_click(
                                cx.listener(|s, _, _, cx| {
                                    if let Some(t) = s.tour.as_mut() {
                                        t.folder = None;
                                        cx.notify()
                                    }
                                }),
                            ))
                        }),
                );
                for (i, p) in self.recent.iter().take(3).enumerate() {
                    let path = p.clone();
                    list = list.child(
                        row()
                            .id(("recent-intro", i))
                            .h(px(40.))
                            .gap_3()
                            .px_3()
                            .cursor_pointer()
                            .rounded_lg()
                            .bg(rgb(if t.folder.as_ref() == Some(p) {
                                SELECT
                            } else {
                                PANEL
                            }))
                            .hover(|d| d.bg(rgb(0x24343f)))
                            .child(ui::glyph("history", 15., DIM))
                            .child(div().max_w(px(210.)).truncate().child(name(p)))
                            .child(label(p.display().to_string()).flex_1().truncate())
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(t) = s.tour.as_mut() {
                                    t.folder = Some(path.clone());
                                    cx.notify()
                                }
                            })),
                    )
                }
                list.child(label(
                    "Le dossier ne sera ouvert qu’après ton accord à la dernière étape.",
                ))
            }
            4 => {
                row()
                    .gap_4()
                    .w(px(room.min(860.)))
                    .child(
                        panel()
                            .flex_1()
                            .gap_3()
                            .p_4()
                            .child(eyebrow("EXEMPLE FICTIF"))
                            .child(div().text_size(px(18.)).child("Corriger le total"))
                            .child(
                                row()
                                    .gap_2()
                                    .child(ui::glyph("branch6", 16., ICE))
                                    .child(label("fix/total  ·  1 fichier")),
                            ),
                    )
                    .child(motion::appear(
                        panel()
                            .w(px((room * 0.55).clamp(352., 484.)))
                            .child(
                                row()
                                    .p_3()
                                    .gap_2()
                                    .child(ui::glyph("code6", 17., ICE))
                                    .child(label("src/billing.py").text_color(rgb(TEXT)))
                                    .child(div().flex_1())
                                    .when(t.review.is_none(), |d| {
                                        d.child(label("+1").text_color(rgb(MINT)))
                                            .child(label("−1").text_color(rgb(0xffabab)))
                                    }),
                            )
                            .child(
                                col()
                                    .bg(rgb(NIGHT))
                                    .py_2()
                                    .h(px(94.))
                                    .child(code("  def total(items):").text_color(rgb(DIM)))
                                    .when(t.review.is_none(), |d| {
                                        d.child(
                                            code("−     return sum(items) + 1")
                                                .bg(rgb(0x302024))
                                                .text_color(rgb(0xffabab)),
                                        )
                                        .child(
                                            code("+     return sum(items)")
                                                .bg(rgb(0x142a24))
                                                .text_color(rgb(MINT)),
                                        )
                                    })
                                    .when_some(t.review, |d, yes| {
                                        d.child(code(if yes {
                                            "      return sum(items)"
                                        } else {
                                            "      return sum(items) + 1"
                                        }))
                                    }),
                            )
                            .child(
                                row()
                                    .p_3()
                                    .gap_2()
                                    .child(
                                        label(match t.review {
                                            None => "1 bloc",
                                            Some(true) => "Bloc conservé",
                                            Some(false) => "Bloc rejeté",
                                        })
                                        .flex_1(),
                                    )
                                    .children(
                                        [Some(false), Some(true), None]
                                            .into_iter()
                                            .filter(|v| v.is_none() == t.review.is_some())
                                            .map(|v| {
                                                pill(
                                                    match v {
                                                        Some(true) => "Conserver",
                                                        Some(false) => "Rejeter",
                                                        None => "Annuler",
                                                    },
                                                    v == Some(true),
                                                )
                                                .on_click(cx.listener(move |s, _, _, cx| {
                                                    if let Some(t) = s.tour.as_mut() {
                                                        t.review = v;
                                                        cx.notify()
                                                    }
                                                }))
                                            }),
                                    ),
                            ),
                        "diff-arrives",
                        420,
                        13.,
                    ))
            }
            _ => div(),
        };
        col()
            .flex_1()
            .min_h_0()
            .justify_center()
            .items_center()
            .child(motion::appear(content, ("scene", t.page), 290, 10.))
    }

    pub fn tour_view(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let t = self.tour.as_ref().unwrap();
        let i = t.page;
        let hero = i == 0 || i == 5;
        let cli = self.cli.is_some();
        let width = f32::from(w.viewport_size().width);
        let height = f32::from(w.viewport_size().height);
        let small = height < 710.;
        let frame = (width * if width < 1050. { 0.91 } else { 0.82 }).min(1190.);
        let pad = (width * 0.042).min(72.);
        let room = frame - pad * 2. - 2.;
        let summary = i == 5;
        let scale = if hero {
            (width * 0.047).clamp(39., 74.).min(height * 0.076)
        } else {
            (width * 0.038).clamp(36., 57.).min(height * 0.063)
        };
        let (first, second, detail, action) = match i {
            0 => (
                "Unharnessed.",
                "Du code à la revue.",
                if sys::WINDOWS {
                    "Tes modèles, tes fichiers et ton terminal, réunis sur ton PC."
                } else {
                    "Tes modèles, tes fichiers et ton terminal, réunis sur ton Mac."
                },
                "Découvrir",
            ),
            1 => (
                if sys::WINDOWS {
                    "Sur ton PC."
                } else {
                    "Sur ton Mac."
                },
                if cli {
                    "Le CLI est détecté."
                } else {
                    "Installe le CLI."
                },
                "Le CLI relie ton espace de travail aux modèles et gère tes identifiants.",
                "Continuer",
            ),
            2 => (
                "À toi de choisir.",
                "Quel modèle pour commencer ?",
                "Choisis une famille. Tu confirmeras le modèle dans le projet selon les options du CLI.",
                "Continuer",
            ),
            3 => (
                "Ton espace de travail.",
                "Par où commencer ?",
                "Choisis un dossier de confiance. L’agent pourra exécuter des commandes et modifier ses fichiers.",
                "Continuer",
            ),
            4 => (
                "Une modification à la fois.",
                "À toi de décider.",
                "Essaie de conserver ou de rejeter la correction. Aucun fichier ne sera modifié.",
                "Terminer",
            ),
            _ => (
                if t.folder.is_some() {
                    "Ton projet."
                } else {
                    "À ton rythme."
                },
                if t.folder.is_some() {
                    "Place au code."
                } else {
                    "Fin de la visite."
                },
                if t.folder.is_some() {
                    "Ouvrir ce dossier lancera une nouvelle session de l’agent."
                } else {
                    "Tu pourras choisir un dossier à tout moment avec ⌘ O."
                },
                if t.folder.is_none() {
                    "Revenir à l’espace"
                } else if cli {
                    "Ouvrir le projet"
                } else {
                    "Configurer le CLI"
                },
            ),
        };
        let title = |s: &'static str, ink: u32| {
            div()
                .text_size(px(scale))
                .line_height(px(scale * 1.07))
                .text_color(rgb(ink))
                .child(StyledText::new(s).with_highlights([(
                    s.len() - 1..s.len(),
                    HighlightStyle {
                        color: Some(rgb(if ink == TEXT { ICE } else { ink }).into()),
                        ..Default::default()
                    },
                )]))
        };
        let tools = row()
            .flex_shrink_0()
            .gap_2()
            .when(i > 0, |d| {
                d.child(
                    pill("Retour", false)
                        .on_click(cx.listener(move |s, _, _, cx| s.tour_step(i - 1, cx))),
                )
            })
            .child(pill(action, true).on_click(cx.listener(|s, _, w, cx| s.tour_next(w, cx))));
        let mut intro = col()
            .flex_shrink_0()
            .pt(px(if small {
                20.
            } else if hero {
                height * 0.06
            } else {
                height * 0.043
            }))
            .gap(px(if small { 9. } else { 16. }))
            .child(eyebrow(STEPS[i]))
            .child(
                col()
                    .child(title(first, 0x89939e))
                    .child(title(second, TEXT)),
            );
        let info = div()
            .max_w(px(if hero {
                if summary { room * 0.61 } else { room }
            } else {
                (room - 265.).min(520.)
            }))
            .text_size(px(if small { 15. } else { 17. }))
            .line_height(px(if small { 20. } else { 24. }))
            .text_color(rgb(0xb4bdc8))
            .child(shortcuts::hint(detail));
        if hero {
            intro = intro.child(info).child(tools)
        } else {
            intro = intro.child(
                row()
                    .justify_between()
                    .gap_3()
                    .items_end()
                    .child(info)
                    .child(tools),
            )
        }
        if summary {
            let card = panel().w(px((room * 0.32).min(314.))).children(
                [
                    (
                        "CLI",
                        if cli { "Détecté" } else { "À installer" }.to_string(),
                    ),
                    (
                        "Famille",
                        t.model
                            .map(|j| FAMILIES[j].0)
                            .unwrap_or("Par défaut")
                            .to_string(),
                    ),
                    (
                        "Projet",
                        t.folder
                            .as_ref()
                            .map(|p| name(p))
                            .unwrap_or_else(|| "Plus tard".into()),
                    ),
                ]
                .into_iter()
                .map(|(key, value)| {
                    row()
                        .h(px(if small { 38. } else { 46. }))
                        .border_b_1()
                        .border_color(rgb(EDGE))
                        .gap_2()
                        .px_3()
                        .child(label(key))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_right()
                                .truncate()
                                .child(value),
                        )
                }),
            );
            intro = intro.relative().child(
                div()
                    .absolute()
                    .right_0()
                    .top(px(if small { 42. } else { height * 0.11 }))
                    .child(motion::appear(card, "summary", 330, 7.)),
            )
        }
        let footer = row()
            .flex_shrink_0()
            .h(px(if small { 45. } else { 62. }))
            .border_t_1()
            .border_color(rgba(0xffffff15))
            .justify_between()
            .child(
                label(concat!("GLACIER   /   ", env!("CARGO_PKG_VERSION")))
                    .font_family(sys::MONO)
                    .text_size(px(11.))
                    .w(px(150.)),
            )
            .child(row().gap_1().children((0..6).map(|j| {
                row()
                    .id(("step", j))
                    .w(px(37.))
                    .h(px(32.))
                    .cursor_pointer()
                    .tooltip(move |_, cx| cx.new(|_| ui::Tip(STEPS[j])).into())
                    .child(div().h(px(2.)).w_full().bg(rgb(if i == j {
                        ICE
                    } else if j < i {
                        0x447182
                    } else {
                        0x363d45
                    })))
                    .on_click(cx.listener(move |s, _, _, cx| s.tour_step(j, cx)))
            })))
            .child(
                row()
                    .w(px(150.))
                    .justify_end()
                    .gap_2()
                    .child(ui::keycap("←"))
                    .child(ui::keycap("→"))
                    .child(label("Naviguer")),
            );
        col()
            .key_context("Glacier")
            .track_focus(&self.focus)
            .font_family(".SystemUIFont")
            .text_size(px(15.))
            .text_color(rgb(TEXT))
            .relative()
            .size_full()
            .overflow_hidden()
            .items_center()
            .on_action(cx.listener(|s, _: &Quit, w, cx| {
                if s.allow_quit(w, cx) {
                    cx.quit()
                }
            }))
            .on_action(cx.listener(|s, _: &Dismiss, w, cx| s.leave_tour(w, cx)))
            .on_action(cx.listener(|s, _: &SendPrompt, w, cx| s.tour_next(w, cx)))
            .on_action(cx.listener(move |s, _: &GlacierNext, _, cx| s.tour_step(i + 1, cx)))
            .on_action(
                cx.listener(move |s, _: &GlacierBack, _, cx| s.tour_step(i.saturating_sub(1), cx)),
            )
            .child(landscape(
                if hero { 1. } else { 0.39 },
                hero,
                summary,
                width,
                height,
            ))
            .child(
                row()
                    .w_full()
                    .pl(px(if sys::WINDOWS { 20. } else { 94. }))
                    .pr(px(if sys::WINDOWS { 0. } else { width * 0.031 }))
                    .h(px(if small { 46. } else { 58. }))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(rgba(0xffffff18))
                    .gap_3()
                    .child(ui::brand(20.))
                    .child(label("Perso"))
                    .child(chrome::drag_area())
                    .child(label(format!("0{} / 06", i + 1)).font_family(sys::MONO))
                    .child(
                        btn(if summary {
                            "Fermer"
                        } else {
                            "Passer l’introduction"
                        })
                        .on_click(cx.listener(|s, _, w, cx| s.leave_tour(w, cx))),
                    )
                    .children(chrome::controls(w)),
            )
            .child(
                col()
                    .w(px(frame))
                    .px(px(pad))
                    .border_l_1()
                    .border_r_1()
                    .border_color(rgba(0xd3ebff12))
                    .flex_1()
                    .min_h_0()
                    .child(intro)
                    .when_some(t.note.clone(), |d, n| {
                        d.child(label(n).text_color(rgb(0xffabab)))
                    })
                    .child(self.tour_body(t, room, cx))
                    .child(footer),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{glint, mark_seen, thaw};
    #[test]
    fn reveal_is_monotone() {
        for i in 0..32 {
            assert_eq!(thaw(0., i), 1.);
            assert_eq!(thaw(1.6, i), 0.);
            for k in 0..160 {
                assert!(thaw(k as f32 / 100., i) >= thaw((k + 1) as f32 / 100., i))
            }
        }
    }
    #[test]
    fn waves_meet_at_logo() {
        for a in -7..8 {
            assert_eq!(glint(a as f32, 0.5), (750., 220.))
        }
    }
    #[test]
    fn marker_never_overwrites() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("seen");
        mark_seen(&p).unwrap();
        assert!(p.is_file());
        std::fs::write(&p, b"keep").unwrap();
        mark_seen(&p).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"keep")
    }
}
