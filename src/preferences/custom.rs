//! Settings that belong to this app: agents and roles, look, shortcuts.
use super::view::{desc, field, pill, primary, section, tile, title};
use super::*;
use crate::team::Role;
pub struct RoleForm {
    /// Position of the edited role, or a new one.
    index: Option<usize>,
    name: Entity<editor::TextInput>,
    model: String,
    instructions: Entity<editor::TextInput>,
    read: bool,
}
fn chip(id: impl Into<ElementId>, text: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    row()
        .id(id)
        .group(lunicons::GROUP)
        .cursor_pointer()
        .gap_2()
        .h(px(32.))
        .px_3()
        .rounded_lg()
        .border_1()
        .border_color(if active { rgb(ICE) } else { rgba(0xffffff14) })
        .text_size(px(13.))
        .text_color(rgb(if active { TEXT } else { 0xc3c3c9 }))
        .hover(|d| d.bg(rgba(0xffffff0a)))
        .child(text.into())
}
impl Desk {
    pub(super) fn custom_view(&self, p: &Panel, cx: &mut Context<Self>) -> Div {
        match p.page {
            Agents => match &p.role {
                Some(f) => self.role_form(f, cx),
                None => self.agents_view(cx),
            },
            Look => self.look_view(cx),
            _ => self.keys_view(p, cx),
        }
    }
    pub fn open_providers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_none() {
            self.toggle_settings(w, cx);
        }
        self.panel_mut().switch(Providers, w, cx);
        cx.notify()
    }
    fn agents_view(&self, cx: &mut Context<Self>) -> Div {
        let mut body = col();
        body = body.child(
            row()
                .mt_4()
                .justify_between()
                .child(section("Tes rôles").mt_0())
                .child(
                    row()
                        .gap_2()
                        .child(
                            btn("Rétablir les rôles d’origine")
                                .on_click(cx.listener(|s, _, w, cx| s.reset_roles(w, cx))),
                        )
                        .child(
                            primary("Nouveau rôle")
                                .on_click(cx.listener(|s, _, w, cx| s.edit_role(None, w, cx))),
                        ),
                ),
        );
        for (i, role) in team::roles().into_iter().enumerate() {
            let mut detail = format!("@{} · {}", role.id, role.detail());
            if role.read {
                detail.push_str(" · ne modifie rien")
            }
            body = body.child(
                tile()
                    .child(models::mark(&role.model).badge(32.))
                    .child(desc(role.name, detail))
                    .child(
                        btn("Modifier")
                            .id(("edit-role", i))
                            .on_click(cx.listener(move |s, _, w, cx| s.edit_role(Some(i), w, cx))),
                    )
                    .child(
                        ui::action("close", "Supprimer ce rôle")
                            .id(("remove-role", i))
                            .on_click(cx.listener(move |s, _, w, cx| s.remove_role(i, w, cx))),
                    ),
            )
        }
        body.child(
            label("Dans un chat, « @architecte propose un plan, puis @codeur réalise-le » fait travailler les deux à la suite. Chacun voit ce que les autres ont répondu.")
                .mt_3()
                .line_height(px(19.)),
        )
    }
    fn edit_role(&mut self, index: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let role = index
            .and_then(|i| team::roles().get(i).cloned())
            .unwrap_or_default();
        let name = editor::compact_field(cx, "Nom du rôle", role.name, false);
        let instructions = editor::field(
            cx,
            "Ce que cet agent doit faire, et comment…",
            role.instructions,
            false,
        );
        for e in [&name, &instructions] {
            cx.observe(e, |_, _, cx| cx.notify()).detach();
        }
        w.focus(&name.focus_handle(cx));
        let p = self.panel_mut();
        p.message = None;
        p.scroll = ScrollHandle::new();
        p.role = Some(RoleForm {
            index,
            name,
            model: role.model,
            instructions,
            read: role.read,
        });
        cx.notify()
    }
    fn role_form(&self, f: &RoleForm, cx: &mut Context<Self>) -> Div {
        let id = team::slug(&f.name.read(cx).content);
        let list = models::all();
        // A family follows its newest model; a recent model stays as chosen.
        let mut offers = vec![(String::new(), None, "Par défaut".to_owned())];
        for m in models::families(&list) {
            let id = models::latest(m.0);
            let name = models::caption(&id);
            offers.push((id, Some(m), name))
        }
        for m in list.iter().filter(|m| m.recent) {
            offers.push((m.id.clone(), Some(m.mark), m.name.clone()))
        }
        if !offers.iter().any(|(id, ..)| *id == f.model) {
            let mark = Some(models::mark(&f.model));
            offers.push((f.model.clone(), mark, models::caption(&f.model)))
        }
        let mut choices = row().gap_2().flex_wrap();
        for (i, (id, mark, name)) in offers.into_iter().enumerate() {
            choices = choices.child(
                chip(("role-model", i), name, id == f.model)
                    .when_some(mark, |d, m| d.child(m.small(15.)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(f) = &mut s.panel_mut().role {
                            f.model = id.clone();
                        }
                        cx.notify()
                    })),
            )
        }
        let line =
            |name: &'static str, body: AnyElement| col().gap_2().child(label(name)).child(body);
        col()
            .gap_4()
            .rounded_lg()
            .p_4()
            .bg(rgb(PANEL))
            .child(title(if f.index.is_some() {
                "Modifier le rôle"
            } else {
                "Nouveau rôle"
            }))
            .child(line(
                "Nom",
                row()
                    .gap_3()
                    .child(field(&f.name).flex_1().min_w_0())
                    .when(!id.is_empty(), |d| d.child(pill(format!("@{id}"), ICE)))
                    .into_any_element(),
            ))
            .child(line("Modèle", choices.into_any_element()))
            .child(
                row()
                    .gap_3()
                    .child(desc(
                        "Ne modifie aucun fichier",
                        "Consigne donnée au modèle : le CLI ne l’impose pas.",
                    ))
                    .child(ui::toggle(f.read).id("role-read").on_click(cx.listener(
                        |s, _, _, cx| {
                            if let Some(f) = &mut s.panel_mut().role {
                                f.read = !f.read;
                            }
                            cx.notify()
                        },
                    ))),
            )
            .child(line(
                if sys::WINDOWS {
                    "Consignes  ·  Maj+Entrée pour une nouvelle ligne"
                } else {
                    "Consignes  ·  ⇧ ↵ pour une nouvelle ligne"
                },
                field(&f.instructions).min_h(px(96.)).into_any_element(),
            ))
            .child(
                row()
                    .justify_end()
                    .gap_2()
                    .child(btn("Annuler").on_click(cx.listener(|s, _, w, cx| {
                        let p = s.panel_mut();
                        p.role = None;
                        p.message = None;
                        w.focus(&p.focus);
                        cx.notify()
                    })))
                    .child(
                        primary("Enregistrer")
                            .on_click(cx.listener(|s, _, w, cx| s.save_role(w, cx))),
                    ),
            )
    }
    fn save_role(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = &self.panel_mut().role else {
            return;
        };
        let text = |e: &Entity<editor::TextInput>| e.read(cx).content.trim().to_owned();
        let role = Role {
            id: team::slug(&f.name.read(cx).content),
            name: text(&f.name),
            model: f.model.clone(),
            read: f.read,
            instructions: text(&f.instructions),
            ..Default::default()
        };
        let index = f.index;
        let mut list = team::roles();
        let taken = list
            .iter()
            .enumerate()
            .any(|(i, r)| r.id == role.id && Some(i) != index)
            || role.id == team::PLAIN;
        let problem = if !team::valid(&role.id) {
            Some("Donne un nom d’au moins deux lettres.".to_owned())
        } else if taken {
            Some(format!("@{} existe déjà.", role.id))
        } else if role.instructions.is_empty() {
            Some("Ajoute des consignes : elles définissent ce rôle.".to_owned())
        } else {
            None
        };
        if let Some(why) = problem {
            self.panel_mut().message = Some((why, true));
            cx.notify();
            return;
        }
        let done = format!("@{} enregistré.", role.id);
        match index.and_then(|i| list.get_mut(i)) {
            Some(old) => {
                *old = Role {
                    effort: old.effort.clone(),
                    ..role
                }
            }
            None => list.push(role),
        }
        self.store_roles(list, done, w, cx)
    }
    fn remove_role(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let mut list = team::roles();
        if i < list.len() {
            let gone = list.remove(i);
            let done = format!(
                "@{} supprimé · les conversations existantes le gardent.",
                gone.id
            );
            self.store_roles(list, done, w, cx)
        }
    }
    /// Bring the original roles back without touching the user's own ones.
    fn reset_roles(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let original = team::defaults();
        let own = team::roles()
            .into_iter()
            .filter(|r| !original.iter().any(|o| o.id == r.id));
        let list = original.iter().cloned().chain(own).collect();
        self.store_roles(
            list,
            "Rôles d’origine rétablis, les tiens sont conservés.".into(),
            w,
            cx,
        )
    }
    fn store_roles(
        &mut self,
        list: Vec<Role>,
        done: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = team::roles();
        let edited: Vec<_> = list
            .iter()
            .filter(|r| !before.contains(r))
            .cloned()
            .collect();
        let result = team::save_roles(list);
        if result.is_ok() {
            for c in &mut self.chats {
                c.refresh_roles(&edited)
            }
        }
        let p = self.panel_mut();
        match result {
            Ok(()) => {
                p.role = None;
                p.message = Some((done, false));
                w.focus(&p.focus)
            }
            Err(e) => p.message = Some((format!("Rôles non enregistrés · {e}"), true)),
        }
        cx.notify()
    }
    fn restyle(&mut self, edit: impl FnOnce(&mut theme::Interface), cx: &mut Context<Self>) {
        let result = theme::change(edit);
        for c in &self.chats {
            c.thread.remeasure()
        }
        self.panel_mut().message = result
            .err()
            .map(|e| (format!("Apparence non enregistrée · {e}"), true));
        cx.notify()
    }
    fn look_view(&self, cx: &mut Context<Self>) -> Div {
        let now = theme::current();
        let mut accents = row().gap_2().flex_wrap();
        for (i, (id, name, ..)) in theme::ACCENTS.into_iter().enumerate() {
            accents = accents.child(
                chip(("accent", i), name, now.accent == id)
                    .child(
                        div()
                            .size(px(13.))
                            .rounded_full()
                            .bg(gpui::rgb(theme::preview_accent(i))),
                    )
                    .on_click(
                        cx.listener(move |s, _, _, cx| s.restyle(|v| v.accent = id.into(), cx)),
                    ),
            )
        }
        let mut bases = row().gap_2().flex_wrap();
        for (i, (id, name, ..)) in theme::BASES.into_iter().enumerate() {
            let [low, high] = theme::preview_base(i);
            bases = bases.child(
                chip(("base", i), name, now.base == id)
                    .child(
                        row()
                            .size(px(18.))
                            .rounded(px(5.))
                            .justify_center()
                            .border_1()
                            .border_color(rgba(0xffffff24))
                            .bg(gpui::rgb(low))
                            .child(div().size(px(8.)).rounded(px(2.)).bg(gpui::rgb(high))),
                    )
                    .on_click(
                        cx.listener(move |s, _, _, cx| s.restyle(|v| v.base = id.into(), cx)),
                    ),
            )
        }
        let mut sizes = row().gap_2().flex_wrap();
        for (i, (id, name, _)) in theme::SIZES.into_iter().enumerate() {
            sizes =
                sizes.child(chip(("size", i), name, now.text == id).on_click(
                    cx.listener(move |s, _, _, cx| s.restyle(|v| v.text = id.into(), cx)),
                ))
        }
        let mut widths = row().gap_2().flex_wrap();
        for (i, (id, name, _)) in theme::WIDTHS.into_iter().enumerate() {
            widths =
                widths.child(chip(("width", i), name, now.width == id).on_click(
                    cx.listener(move |s, _, _, cx| s.restyle(|v| v.width = id.into(), cx)),
                ))
        }
        let line = |name: &'static str, detail: &'static str, body: Div| {
            col()
                .gap_3()
                .py_4()
                .border_b_1()
                .border_color(rgba(0xffffff0f))
                .child(desc(name, detail))
                .child(body)
        };
        col()
            .child(line(
                "Accent",
                "Sélection, liens et éléments actifs.",
                accents,
            ))
            .child(line("Fond", "Teinte et profondeur des surfaces.", bases))
            .child(line(
                "Texte des réponses",
                "Prose, code et tableaux du chat.",
                sizes,
            ))
            .child(line("Largeur du fil", "Si la fenêtre le permet.", widths))
            .when(!sys::WINDOWS, |d| {
                d.child(
                    tile()
                        .child(desc(
                            "Verre",
                            "Surfaces translucides de macOS. Désactivé : rendu mat.",
                        ))
                        .child(
                            ui::toggle(!self.style_mat).on_click(cx.listener(|s, _, _, cx| {
                                s.style_mat = !s.style_mat;
                                cx.notify()
                            })),
                        ),
                )
            })
            .child(
                tile()
                    .child(desc(
                        "Fond animé",
                        "Vagues de l’accueil et des chats vides.",
                    ))
                    .child(ui::toggle(!self.field_paused).id("field-switch").on_click(
                        cx.listener(|s, _, _, cx| {
                            s.field_paused = !s.field_paused;
                            cx.notify()
                        }),
                    )),
            )
            .child(
                row()
                    .pt_4()
                    .child(btn("Rétablir l’apparence d’origine").on_click(cx.listener(
                        |s, _, _, cx| {
                            s.style_mat = false;
                            s.field_paused = false;
                            s.restyle(
                                |v| {
                                    *v = theme::Interface {
                                        keys: std::mem::take(&mut v.keys),
                                        ..Default::default()
                                    }
                                },
                                cx,
                            )
                        },
                    ))),
            )
    }
    fn keys_view(&self, p: &Panel, cx: &mut Context<Self>) -> Div {
        let custom = theme::current().keys;
        let mut body = col();
        for (i, s) in shortcuts::list().enumerate() {
            let recording = p.recording == Some(s.id);
            let id = s.id;
            body = body.child(
                tile()
                    .min_h(px(44.))
                    .py(px(6.))
                    .child(div().flex_1().text_size(px(14.)).child(s.label))
                    .when(custom.contains_key(id), |d| {
                        d.child(
                            ui::action("refresh6", "Revenir au raccourci d’origine")
                                .id(("key-reset", i))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.store_key(id, None, cx);
                                })),
                        )
                    })
                    .child(
                        chip(
                            ("key", i),
                            if recording {
                                "Tape le raccourci…".to_owned()
                            } else {
                                shortcuts::shown(&shortcuts::key(s))
                            },
                            recording,
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let p = s.panel_mut();
                            p.recording = (p.recording != Some(id)).then_some(id);
                            p.message = None;
                            w.focus(&p.focus);
                            cx.notify()
                        })),
                    ),
            )
        }
        body
    }
    fn store_key(&mut self, id: &'static str, key: Option<String>, cx: &mut Context<Self>) {
        let result = theme::change(|v| {
            let own = key.filter(|k| {
                shortcuts::list().any(|s| s.id == id && shortcuts::origin(s) != k.as_str())
            });
            match own {
                Some(k) => v.keys.insert(id.into(), k),
                None => v.keys.remove(id),
            };
        });
        bind_all(cx);
        self.panel_mut().message = result
            .err()
            .map(|e| (format!("Raccourci actif, mais non enregistré · {e}"), true));
        cx.notify()
    }
    /// Takes the keystroke before any shortcut while one is being recorded.
    pub fn record_key(&mut self, k: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.settings.as_ref().and_then(|p| p.recording) else {
            return false;
        };
        cx.stop_propagation();
        let plain = !k.modifiers.modified();
        if k.key == "escape" && plain {
            self.panel_mut().recording = None;
            cx.notify();
            return true;
        }
        let key = k.unparse();
        match shortcuts::check(id, &key) {
            Ok(()) => {
                self.panel_mut().recording = None;
                self.store_key(id, Some(key), cx)
            }
            Err(why) => {
                self.panel_mut().message = Some((why, true));
                cx.notify()
            }
        }
        true
    }
    #[cfg(debug_assertions)]
    pub fn demo_settings(&mut self, page: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_none() {
            self.toggle_settings(w, cx);
        }
        let page = [General, Providers, Models, Mcp, Skills, Agents, Look, Keys]
            .get(page.saturating_sub(1))
            .copied()
            .unwrap_or(General);
        self.panel_mut().switch(page, w, cx)
    }
    #[cfg(debug_assertions)]
    pub fn demo_role(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.edit_role(Some(0), w, cx)
    }
}
