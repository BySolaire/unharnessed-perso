use super::*;
impl Desk {
    fn active(&self, path: &std::path::Path, id: &str) -> Option<usize> {
        self.chats
            .iter()
            .position(|c| c.path == path && c.saved_id == id && c.status != "Déconnecté")
    }
    pub fn history(&self, c: &Chat, gutter: f32, cx: &mut Context<Self>) -> Div {
        let path = c.path.display().to_string();
        let body = col()
            .flex_1()
            .h_full()
            .min_w_0()
            .px(px(gutter + 24.))
            .py_6()
            .gap_4()
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Historique du projet"),
                    )
                    .child(
                        icon_btn("Retour   Échap", "back", DIM).on_click(cx.listener(
                            |s, _, w, cx| {
                                let c = &mut s.chats[s.index];
                                c.browsing = false;
                                w.focus(&c.editor.focus_handle(cx));
                                cx.notify()
                            },
                        )),
                    ),
            )
            .child(
                label(navigation::short_path(&c.path))
                    .id("history-path")
                    .truncate()
                    .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(path.clone())).into()),
            );
        let rows = match &c.history {
            None => {
                return body.child(
                    row()
                        .gap_2()
                        .child(ui::orb())
                        .child(label("Lecture des sessions…")),
                );
            }
            Some(Err(e)) => {
                return body.child(
                    col()
                        .p_4()
                        .gap_2()
                        .rounded_lg()
                        .bg(rgb(PANEL))
                        .child(
                            row()
                                .gap_2()
                                .child(ui::glyph("alert", 16., 0xf6c991))
                                .child("Historique indisponible"),
                        )
                        .child(label(e.clone()))
                        .child(row().child(icon_btn("Réessayer", "refresh6", DIM).on_click(
                            cx.listener(|s, _, w, cx| {
                                s.chats[s.index].browsing = false;
                                s.show_history(w, cx)
                            }),
                        ))),
                );
            }
            Some(Ok(items)) if items.is_empty() => {
                return body.child(
                    col()
                        .flex_1()
                        .justify_center()
                        .items_center()
                        .gap_3()
                        .child(
                            row()
                                .rounded_xl()
                                .p_3()
                                .bg(rgb(PANEL))
                                .child(rune::illustration("glass-history", "history", 38., ICE)),
                        )
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::MEDIUM)
                                .child("Pas encore de conversation enregistrée"),
                        )
                        .child(label(
                            "Les sessions du CLI pour ce projet apparaîtront ici.",
                        ))
                        .child(
                            btn("Revenir au chat   ⌘ L")
                                .text_color(rgb(ICE))
                                .on_click(cx.listener(|s, _, w, cx| s.focus_chat(w, cx))),
                        ),
                );
            }
            Some(Ok(items)) => items,
        };
        body.child(
            col()
                .id("archive")
                .overflow_y_scroll()
                .flex_1()
                .gap_1()
                .children(rows.iter().enumerate().map(|(i, r)| {
                    let r = r.clone();
                    let opened = self
                        .active(&c.path, &r.id)
                        .is_some_and(|i| !self.chats[i].dormant);
                    row()
                        .id(("saved", i))
                        .group(rune::GROUP)
                        .flex_shrink_0()
                        .gap_3()
                        .rounded_lg()
                        .p_3()
                        .cursor_pointer()
                        .child(motion::surface(8., 0x1d262e, None))
                        .child(rune::control("thread", 15., DIM, opened))
                        .child(label(r.date.clone()))
                        .child(div().flex_1().truncate().child(r.title.clone()))
                        .child(
                            label(if opened {
                                "Ouverte  ↗"
                            } else {
                                "Reprendre  →"
                            })
                            .text_color(rgb(ICE)),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let path = s.chats[s.index].path.clone();
                            s.chats[s.index].browsing = false;
                            if let Some(i) = s.active(&path, &r.id) {
                                if s.chats[i].dormant {
                                    s.chats[i].meta.file = Some(r.file.clone());
                                }
                                s.activate(i, w, cx)
                            } else {
                                s.launch(path, Some(r.clone()), w, cx)
                            }
                        }))
                })),
        )
    }
}
