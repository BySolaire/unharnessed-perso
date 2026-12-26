use super::*;
const PAGES: [Page; 8] = [General, Providers, Models, Mcp, Skills, Agents, Look, Keys];
pub(super) const GREEN: u32 = 0x94dab8;
pub(super) const AMBER: u32 = 0xf0bc8f;
pub(super) fn tile() -> Div {
    row()
        .min_h(px(55.))
        .py(px(10.))
        .px_1()
        .gap_3()
        .flex_shrink_0()
        .border_b_1()
        .border_color(rgba(0xffffff0f))
}
pub(super) fn title(s: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .child(s.into())
}
pub(super) fn section(t: impl Into<SharedString>) -> Div {
    label(t)
        .mt_4()
        .mb_1()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(0xb9b9bf))
}
pub(super) fn desc(name: impl Into<SharedString>, detail: impl Into<SharedString>) -> Div {
    let detail = detail.into();
    col()
        .flex_1()
        .min_w_0()
        .gap(px(2.))
        .child(title(name))
        .when(!detail.is_empty(), |d| {
            d.child(label(detail).text_size(px(12.5)).line_height(px(18.)))
        })
}
pub(super) fn pill(s: impl Into<SharedString>, color: u32) -> Div {
    label(s)
        .text_color(rgb(color))
        .text_size(px(11.5))
        .bg(Hsla::from(rgb(color)).opacity(0.085))
        .rounded_full()
        .px_2()
        .py(px(3.))
        .flex_shrink_0()
}
pub(super) fn primary(s: &'static str) -> Stateful<Div> {
    btn(s).bg(rgb(SELECT)).text_color(rgb(ICE)).flex_shrink_0()
}
fn catalog_icon(page: Page, v: &Value, id: &str, name: &str, active: bool) -> Div {
    let mut avatar = match page {
        Providers => icons::provider(id, v["local"] == true).badge(32.),
        Mcp => icons::service(id).badge(32.),
        _ => row()
            .flex_shrink_0()
            .size(px(32.))
            .rounded_lg()
            .justify_center()
            .bg(rgb(0x202833))
            .child(icons::skill(name).small(18.)),
    };
    if active {
        avatar = avatar.relative().child(
            div()
                .absolute()
                .bottom(px(-1.))
                .right(px(-1.))
                .size(px(11.))
                .rounded_full()
                .border_2()
                .border_color(rgb(PANEL))
                .bg(rgb(GREEN)),
        )
    }
    avatar
}
fn pref_icon(k: &str) -> Div {
    let key = match k {
        "compaction.enabled" => "layers",
        "retry.enabled" => "refresh6",
        "retry.failover.enabled" => "swap",
        "images.autoResize" => "image",
        "images.blockImages" => "block",
        "compaction.reserveTokens" => "chip",
        "compaction.keepRecentTokens" => "history",
        "retry.maxRetries" => "hash",
        _ => "clock",
    };
    row()
        .flex_shrink_0()
        .size(px(28.))
        .rounded_md()
        .justify_center()
        .bg(rgba(0xffffff09))
        .child(ui::glyph(key, 15., 0xb9b9bf))
}
pub(super) fn field(e: &Entity<editor::TextInput>) -> Div {
    div()
        .bg(rgb(0x202023))
        .rounded_md()
        .px_2()
        .min_h(px(34.))
        .child(e.clone())
}
fn group_key(page: Page) -> &'static str {
    match page {
        Providers => "providers",
        Mcp => "servers",
        Skills => "skills",
        _ => "options",
    }
}
fn item_name(v: &Value) -> String {
    v["label"]
        .as_str()
        .or(v["name"].as_str())
        .or(v["id"].as_str())
        .unwrap_or("Sans nom")
        .to_string()
}
fn effective<'a>(data: &'a Value, k: &str) -> &'a Value {
    if data["values"][k].is_null() {
        &data["defaults"][k]
    } else {
        &data["values"][k]
    }
}
fn model_detail(v: &Value) -> String {
    let m = &v["_meta"]["unharnessed"]["model"];
    let mut info = vec![];
    if let Some(provider) = m["provider"].as_str() {
        info.push(provider.into())
    }
    if let Some(size) = m["contextWindow"].as_u64() {
        info.push(format!("{}k tokens", size / 1000))
    }
    if rows(m, "input").iter().any(|k| k == "image") {
        info.push("Vision".to_owned())
    }
    if let (Some(a), Some(b)) = (m["cost"]["input"].as_f64(), m["cost"]["output"].as_f64()) {
        info.push(format!("{a} / {b} $ par M · entrée / sortie"))
    }
    info.join("   ·   ")
}
fn reference(v: &Value) -> Option<String> {
    let m = &v["_meta"]["unharnessed"]["model"];
    let pair = serde_json::from_str::<[String; 2]>(v["value"].as_str()?).ok()?;
    if pair[0].is_empty()
        || pair[1].is_empty()
        || m["provider"].as_str().is_some_and(|p| p != pair[0])
    {
        return None;
    }
    Some(pair.join("/"))
}
fn option<'a>(c: &'a Chat, id: &str) -> Option<&'a Value> {
    c.config.as_array()?.iter().find(|r| r["id"] == id)
}
impl Desk {
    fn apply_model(&mut self, key: &'static str, value: &str, cx: &mut Context<Self>) {
        let Some(i) = self.panel_mut().source else {
            return;
        };
        let c = &mut self.chats[i];
        if c.status != "Prêt" || c.queue.automatic() {
            return;
        }
        if !option(c, key)
            .is_some_and(|opt| rows(opt, "options").iter().any(|v| v["value"] == value))
        {
            return;
        }
        if c.agent
            .tx
            .send(Input::Set(key.into(), value.into()))
            .is_ok()
        {
            c.status = "Réglage…";
            let p = self.panel_mut();
            p.model_pending = Some((key, value.to_string()));
            p.note = None;
        } else {
            self.panel_mut().note = Some((DISCONNECTED, true))
        }
        cx.notify()
    }
    fn general_view(&self, p: &Panel, cx: &mut Context<Self>) -> Div {
        let mut body = col();
        if !sys::WINDOWS {
            body = body.child(section("Apparence sur ce Mac")).child(
                tile()
                    .id("glass-style")
                    .child(ui::glyph("layers", 18., DIM))
                    .child(desc(
                        "Liquid Glass",
                        if motion::solid() {
                            "Mat imposé par Réduire la transparence"
                        } else {
                            "Onglet actif et saisie · sur macOS 26 et ultérieur"
                        },
                    ))
                    .child(
                        ui::toggle(!self.style_mat).on_click(cx.listener(|s, _, _, cx| {
                            s.style_mat = !s.style_mat;
                            cx.notify()
                        })),
                    ),
            );
        }
        let found = update::status();
        let state = match found.stage {
            _ if !update::able() => "Version de développement".into(),
            update::Stage::Loading => "Recherche en cours…".into(),
            update::Stage::Ready => format!("Version {} prête à installer", found.version),
            update::Stage::Manual => format!("Version {} à télécharger", found.version),
            _ => concat!("Version ", env!("CARGO_PKG_VERSION")).to_owned(),
        };
        let idle = matches!(found.stage, update::Stage::Idle | update::Stage::Fresh);
        body = body.child(section("Mises à jour")).child(
            tile()
                .id("updates")
                .child(ui::glyph("refresh6", 18., DIM))
                .child(desc(
                    "Automatiques",
                    format!("{state} · prêtes en arrière-plan, installées à la fermeture"),
                ))
                .when(update::able() && idle, |d| {
                    d.child(btn("Vérifier").on_click(|_, _, _| update::look_soon()))
                })
                .when(!idle && found.stage != update::Stage::Loading, |d| {
                    d.child(btn("Installer").on_click(cx.listener(|s, _, w, cx| {
                        s.exit_settings(w, cx);
                        s.update_now(w, cx)
                    })))
                })
                .child(
                    ui::toggle(self.auto_update).on_click(cx.listener(|s, _, _, cx| {
                        s.auto_update = !s.auto_update;
                        update::allow(s.auto_update);
                        cx.notify()
                    })),
                ),
        );
        body = body.child(section("Rédaction")).child(
            tile()
                .id("suggestions")
                .child(ui::glyph("thread", 18., DIM))
                .child(desc(
                    "Réponses suggérées",
                    "Ta prochaine réponse probable, en gris · Tab pour la reprendre · une petite requête par tour",
                ))
                .child(
                    ui::toggle(self.suggest).on_click(cx.listener(|s, _, _, cx| {
                        s.suggest = !s.suggest;
                        cx.notify()
                    })),
                ),
        );
        body = body.child(section("Quotas")).child(
            tile()
                .id("quota-alerts")
                .child(ui::glyph("gauge", 18., DIM))
                .child(desc(
                    "Alertes",
                    "Quand une limite ne tiendra pas, ou qu’une réinitialisation ChatGPT expire",
                ))
                .child(
                    ui::toggle(self.quota_alerts).on_click(cx.listener(|s, _, _, cx| {
                        s.quota_alerts = !s.quota_alerts;
                        cx.notify()
                    })),
                ),
        );
        let values = &p.data["values"];
        for (i, (key, name, detail)) in FLAGS.iter().copied().enumerate() {
            if matches!(i, 0 | 1 | 4) {
                body = body.child(section(match i {
                    0 => "Contexte",
                    1 => "Fiabilité",
                    _ => "Images",
                }))
            }
            let Some(active) = effective(&p.data, key).as_bool() else {
                continue;
            };
            let later = rows(&p.data, "restart").contains(&json!(key));
            body = body.child(
                tile()
                    .id(("flag", i))
                    .child(pref_icon(key))
                    .child(desc(name, detail))
                    .when(later, |d| d.child(pill("Nouvel agent", AMBER)))
                    .when(!values[key].is_null(), |d| d.child(reset(key, cx)))
                    .child(ui::toggle(active).on_click(
                        cx.listener(move |s, _, _, cx| s.panel_mut().set(key, json!(!active), cx)),
                    )),
            )
        }
        body = body.child(section("Limites et délais"));
        for (i, (key, name, step, max)) in COUNTS.iter().copied().enumerate() {
            let Some(n) = effective(&p.data, key).as_u64() else {
                continue;
            };
            let later = rows(&p.data, "restart").contains(&json!(key));
            body = body.child(
                tile()
                    .id(("count", i))
                    .child(pref_icon(key))
                    .child(title(name).flex_1())
                    .when(later, |d| d.child(pill("Nouvel agent", AMBER)))
                    .when(!values[key].is_null(), |d| d.child(reset(key, cx)))
                    .child(btn("−").on_click(cx.listener(move |s, _, _, cx| {
                        s.panel_mut().set(key, json!(n.saturating_sub(step)), cx)
                    })))
                    .child(
                        label(timeline::number(n))
                            .min_w(px(62.))
                            .text_center()
                            .text_color(rgb(TEXT))
                            .font_family(sys::MONO),
                    )
                    .child(btn("+").on_click(cx.listener(move |s, _, _, cx| {
                        s.panel_mut()
                            .set(key, json!(n.saturating_add(step).min(max)), cx)
                    }))),
            )
        }
        body
    }
    fn model_view(&self, p: &Panel, q: &str, cx: &mut Context<Self>) -> Div {
        let mut body = col();
        let Some(c) = p.source.and_then(|i| self.chats.get(i)) else {
            return body.child(label(
                "Ouvre une conversation pour afficher les modèles du CLI.",
            ));
        };
        let Some(model) = option(c, "model") else {
            return body.child(label(
                "Aucun catalogue de modèles disponible pour cette conversation.",
            ));
        };
        let key = ["model", "auxiliaryModel", "imageModel"][p.scope];
        let current = if p.scope == 0 {
            &model["currentValue"]
        } else {
            &p.data["values"][key]
        };
        let can = c.status == "Prêt" && !c.queue.automatic();
        if p.scope == 0 {
            if let Some(e) = option(c, "thought_level") {
                let mut bar = row()
                    .flex_wrap()
                    .gap_1()
                    .mb_2()
                    .child(label("Effort de réflexion").mr_2());
                for (i, o) in rows(e, "options").iter().enumerate() {
                    let val = strv(o, "value");
                    let active = e["currentValue"] == val;
                    bar = bar.child(
                        row()
                            .gap_1()
                            .id(("effort", i))
                            .rounded_md()
                            .px_2()
                            .py_2()
                            .group(lunicons::GROUP)
                            .when(can, |d| d.cursor_pointer())
                            .child(motion::surface(7., 0x252529, active.then_some(SELECT)))
                            .child(icons::effort(&val).small(13.))
                            .child(
                                label(picker::effort(&val).to_string())
                                    .text_color(rgb(if active { ICE } else { 0xcacacf })),
                            )
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if can && !active {
                                    s.apply_model("thought_level", &val, cx)
                                }
                            })),
                    )
                }
                body = body.child(bar)
            }
            if !can {
                body = body.child(
                    label("Sélection disponible quand l’agent est prêt.").text_color(rgb(AMBER)),
                )
            }
        } else {
            body = body.child(
                tile()
                    .child(desc(
                        if p.scope == 1 {
                            "Modèle auxiliaire · global"
                        } else {
                            "Modèle image · global"
                        },
                        current.as_str().unwrap_or("Choix du CLI").to_string(),
                    ))
                    .when(!current.is_null(), |d| d.child(reset(key, cx))),
            )
        }
        let mut n = 0;
        for (i, v) in rows(model, "options").iter().enumerate() {
            let m = &v["_meta"]["unharnessed"]["model"];
            let name = m["name"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| item_name(v));
            let detail = model_detail(v);
            let raw = strv(v, "value");
            if !format!("{name} {detail} {raw}").to_lowercase().contains(q) {
                continue;
            }
            if p.scope == 2 && !rows(m, "input").iter().any(|k| k == "image") {
                continue;
            }
            let Some(val) = (if p.scope == 0 {
                Some(raw)
            } else {
                reference(v)
            }) else {
                continue;
            };
            n += 1;
            if n > p.limit {
                continue;
            }
            let selected = current == &val;
            body = body.child(
                tile()
                    .id(("model", i))
                    .child(icons::model(v).badge(30.))
                    .child(desc(name, detail))
                    .when(selected, |d| d.child(pill("Sélectionné", GREEN)))
                    .when(!selected && (can || p.scope != 0), |d| {
                        d.child(btn("Choisir").on_click(cx.listener(move |s, _, _, cx| {
                            if key == "model" {
                                s.apply_model(key, &val, cx)
                            } else {
                                s.panel_mut().set(key, json!(val), cx)
                            }
                        })))
                    }),
            )
        }
        more(body, n, p, cx)
    }
    fn catalog(&self, p: &Panel, q: &str, cx: &mut Context<Self>) -> Div {
        let mut body = col();
        let mut n = 0;
        if p.page == Skills {
            let problems = p.data["issues"].as_u64().unwrap_or_default();
            let mut bar = row()
                .gap_2()
                .child(label(match rows(&p.data, "skills").len() {
                    0 => "Aucune skill".to_string(),
                    1 => "1 skill".into(),
                    n => format!("{n} skills"),
                }))
                .child(div().flex_1())
                .when(problems > 0, |d| {
                    d.child(pill(format!("{problems} alertes"), AMBER))
                });
            if p.data["restart"] == true {
                bar = bar.child(pill("Redémarrage requis", AMBER))
            }
            body = body.child(
                bar.child(
                    icon_btn("Créer", "plus", ICE)
                        .bg(rgb(SELECT))
                        .text_color(rgb(ICE))
                        .on_click(cx.listener(|s, _, w, cx| {
                            let title =
                                editor::field(cx, "Nom · ex. revue-code", String::new(), false);
                            let detail = editor::field(cx, "Description", String::new(), false);
                            w.focus(&title.focus_handle(cx));
                            s.panel_mut().note = None;
                            s.panel_mut().form = Some(Form { title, detail });
                            cx.notify()
                        })),
                ),
            )
        }
        for (i, v) in rows(&p.data, group_key(p.page)).iter().enumerate() {
            let name = item_name(v);
            let id = strv(v, "id");
            let desc_text = strv(v, "description");
            let active = match p.page {
                Skills => v["enabled"] == true,
                Mcp => v["signedIn"] == true || v["status"] == "connected",
                _ => v["connected"] == true,
            };
            if p.scope == 1 && !active
                || p.scope == 2 && active
                || !format!("{name} {id} {desc_text}")
                    .to_lowercase()
                    .contains(q)
            {
                continue;
            }
            n += 1;
            if n > p.limit {
                continue;
            }
            let mut item = tile()
                .id(("entry", i))
                .child(catalog_icon(p.page, v, &id, &name, active));
            match p.page {
                Providers => {
                    let local = v["local"] == true;
                    let browser = v["login"] == "browser";
                    let how = if local {
                        format!("Serveur local · {} modèles", v["models"])
                    } else if browser {
                        "Navigateur".into()
                    } else {
                        "Clé API".into()
                    };
                    let external = active && v["removable"] != true;
                    item = item
                        .child(desc(name.clone(), format!("{how}   ·   {id}")))
                        .when(active, |d| {
                            d.child(pill(
                                if external && !local {
                                    "Externe"
                                } else {
                                    "Connecté"
                                },
                                GREEN,
                            ))
                        });
                    if v["removable"] == true {
                        item = item.child(intent(
                            "Déconnecter",
                            Intent::new(LOGOUT, id.clone(), name.clone()),
                            cx,
                        ))
                    }
                    if !local && !external {
                        let mut op = Intent::new(if browser { LOGIN } else { KEY }, id, name);
                        op.warning = strv(v, "warning");
                        item = item.child(intent(
                            if active {
                                "Remplacer"
                            } else if browser {
                                "Connexion"
                            } else {
                                "Ajouter"
                            },
                            op,
                            cx,
                        ))
                    }
                }
                Skills => {
                    let path = strv(v, "path");
                    let source = match v["source"].as_str() {
                        Some("project") => "Projet",
                        Some("builtin") => "Intégrée",
                        Some("user") => "Utilisateur",
                        _ => "Dossier",
                    };
                    let active_now = v["active"] == true;
                    item = item
                        .child(
                            col()
                                .gap_1()
                                .flex_1()
                                .min_w_0()
                                .child(title(name))
                                .child(label(desc_text).line_height(px(17.)))
                                .child(
                                    label(match strv(v, "location") {
                                        v if v.is_empty() => source.to_string(),
                                        v => format!("{source}  ·  {v}"),
                                    })
                                    .truncate(),
                                ),
                        )
                        .child(pill(
                            if active != active_now {
                                "En attente"
                            } else if active_now {
                                "Active"
                            } else {
                                "Inactive"
                            },
                            if active != active_now {
                                AMBER
                            } else if active_now {
                                GREEN
                            } else {
                                DIM
                            },
                        ))
                        .child(ui::toggle(active).on_click(cx.listener(move |s, _, _, cx| {
                            s.panel_mut()
                                .start(ENABLE, json!({"path":path,"enabled":!active}));
                            cx.notify()
                        })))
                }
                Mcp => {
                    let status = match v["status"].as_str() {
                        Some("connected") => "Connecté",
                        Some("pending") => "En attente",
                        Some("error") => "Erreur",
                        Some("disabled") => "Désactivé",
                        Some("setup_required") => "À configurer",
                        _ => "Non connecté",
                    };
                    let source = if v["source"] == "user" {
                        "Personnel"
                    } else {
                        "Catalogue"
                    };
                    let mut info = col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(title(name.clone()))
                        .child(label(format!("{source}  ·  {id}")));
                    if !desc_text.is_empty() {
                        info = info.child(label(desc_text).line_height(px(17.)))
                    }
                    item = item
                        .child(info)
                        .child(pill(status, if active { GREEN } else { DIM }));
                    if v["signedIn"] == true {
                        item = item.child(intent("Déconnecter", Intent::new(UNLINK, id, name), cx))
                    } else if v["signIn"] == true {
                        item = item.child(intent(
                            "Connexion",
                            Intent::new(LOGIN, format!("mcp:{id}"), name),
                            cx,
                        ))
                    } else if v["paste"] == true {
                        item = item.child(intent("Ajouter", Intent::new(TOKEN, id, name), cx))
                    }
                }
                _ => {}
            }
            let quota = (p.page == Providers && active && v["login"] == "browser")
                .then(|| quota::account(&strv(v, "id")))
                .flatten();
            body = body.child(match quota {
                Some(quota) => col()
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(rgba(0xffffff0f))
                    .child(item.border_b_0())
                    .child(quota)
                    .into_any_element(),
                None => item.into_any_element(),
            })
        }
        more(body, n, p, cx)
    }
}
fn more(body: Div, n: usize, p: &Panel, cx: &Context<Desk>) -> Div {
    let limit = p.limit;
    let filtered = !p.query.read(cx).content.trim().is_empty() || p.scope != 0;
    let (heading, detail) = if filtered {
        (
            "Aucun résultat",
            "Essaie un autre terme ou retire les filtres.",
        )
    } else {
        match p.page {
            Mcp => (
                "Aucun serveur MCP",
                "Les serveurs configurés dans le CLI apparaîtront ici.",
            ),
            Skills => (
                "Aucune skill",
                "Crée une skill pour réutiliser tes instructions.",
            ),
            Providers => (
                "Aucun fournisseur disponible",
                "Vérifie la configuration du CLI, puis actualise la liste.",
            ),
            _ => (
                "Aucun modèle disponible",
                "Configure un fournisseur, puis reviens ici.",
            ),
        }
    };
    body.when(n == 0, |d| {
        d.child(
            col()
                .py_6()
                .items_center()
                .gap_2()
                .child(
                    row()
                        .rounded(px(11.))
                        .size(px(43.))
                        .justify_center()
                        .mb_1()
                        .bg(rgba(0xffffff0a))
                        .child(ui::glyph(
                            if filtered { "search" } else { p.page.info().1 },
                            21.,
                            DIM,
                        )),
                )
                .child(title(heading))
                .child(label(detail).text_size(px(13.)))
                .when(filtered, |d| {
                    d.child(
                        btn("Effacer les filtres")
                            .text_color(rgb(ICE))
                            .on_click(cx.listener(|s, _, w, cx| s.clear_filter(true, w, cx))),
                    )
                }),
        )
    })
    .when(n > limit, |d| {
        d.child(
            icon_btn("Afficher plus", "down", DIM).on_click(cx.listener(|s, _, _, cx| {
                s.panel_mut().limit += 60;
                cx.notify()
            })),
        )
    })
}
fn reset(k: &'static str, cx: &Context<Desk>) -> Stateful<Div> {
    ui::action("refresh6", "Rétablir la valeur par défaut")
        .on_click(cx.listener(move |s, _, _, cx| s.panel_mut().set(k, Value::Null, cx)))
}
impl Panel {
    fn set(&mut self, k: &str, value: Value, cx: &mut Context<Desk>) {
        self.start(SET, json!({"key":k,"value":value}));
        cx.notify()
    }
}
fn intent(text: &'static str, op: Intent, cx: &Context<Desk>) -> Stateful<Div> {
    let (symbol, tone) = match op.method {
        LOGOUT | UNLINK => ("logout", 0xf1a9a9),
        KEY | TOKEN => ("key7", ICE),
        _ => ("login", ICE),
    };
    icon_btn(text, symbol, tone)
        .text_color(rgb(if matches!(op.method, LOGOUT | UNLINK) {
            0xf1a9a9
        } else {
            ICE
        }))
        .on_click(cx.listener(move |s, _, w, cx| {
            let p = s.panel_mut();
            if p.request.is_some() {
                return;
            }
            p.note = None;
            p.scroll.set_offset(point(px(0.), px(0.)));
            p.confirm = Some(op.clone());
            w.focus(&p.focus);
            cx.notify()
        }))
}

impl Desk {
    fn auth_card(&self, p: &Panel, op: &Intent, cx: &mut Context<Self>) -> Div {
        let mut body = col()
            .rounded_xl()
            .bg(rgb(PANEL))
            .p_5()
            .gap_3()
            .child(
                row()
                    .gap_3()
                    .child(if p.page == Mcp {
                        icons::service(&op.id).badge(32.)
                    } else {
                        icons::provider(&op.id, false).badge(32.)
                    })
                    .child(title(op.label.clone())),
            )
            .child(label(op.id.clone()).text_color(rgb(ICE)));
        let mut confirm = None;
        if let Some(login) = &p.login {
            body = body.child(label(if login.cancelled {
                "Annulation…"
            } else {
                "Connexion en cours…"
            }));
            if !login.cancelled {
                if !login.info.is_empty() {
                    body = body.child(div().child(login.info.chars().take(500).collect::<String>()))
                }
                if login.url {
                    body = body.child(
                        icon_btn("Ouvrir le navigateur", "world", ICE)
                            .text_color(rgb(ICE))
                            .on_click(cx.listener(|s, _, _, cx| {
                                let p = s.panel_mut();
                                if p.extra.is_none() {
                                    p.extra = Some(p.send(OPEN, json!({})));
                                    cx.notify()
                                }
                            })),
                    )
                }
                if let Some(prompt) = &login.prompt {
                    if prompt["kind"] == "prompt" {
                        body = body.child(label(strv(prompt, "message"))).child(label(
                            if prompt["optional"] == true {
                                "Facultatif · tu peux aussi terminer dans le navigateur."
                            } else {
                                "Copie la réponse puis confirme son envoi au CLI."
                            },
                        ));
                        confirm = Some("Coller et envoyer")
                    } else {
                        let id = prompt["promptId"].clone();
                        for (i, t) in rows(prompt, "teams")
                            .iter()
                            .chain(std::iter::once(&Value::Null))
                            .enumerate()
                        {
                            let answer =
                                json!({"promptId":id,"answer":{"kind":"team","teamId":t["id"]}});
                            body = body.child(
                                tile()
                                    .id(("team", i))
                                    .child(
                                        title(
                                            t["name"]
                                                .as_str()
                                                .unwrap_or("Compte personnel")
                                                .to_string(),
                                        )
                                        .flex_1(),
                                    )
                                    .child(btn("Choisir").on_click(cx.listener(
                                        move |s, _, _, cx| {
                                            let p = s.panel_mut();
                                            if p.extra.is_none() {
                                                p.extra = Some(p.send(ANSWER, answer.clone()));
                                                if let Some(l) = &mut p.login {
                                                    l.prompt = None
                                                }
                                                cx.notify()
                                            }
                                        },
                                    ))),
                            )
                        }
                    }
                }
            }
        } else {
            if !op.warning.is_empty() {
                body = body.child(label(op.warning.clone()).text_color(rgb(AMBER)))
            }
            let (info, button) = match op.method {
                KEY | TOKEN => (
                    "Copie uniquement ta clé ou ton jeton. Le bouton lit le presse-papiers et transmet sa valeur au CLI pour enregistrement. L’app ne la conserve pas. Pense à vider le presse-papiers ensuite.",
                    "Coller et enregistrer",
                ),
                LOGIN => (
                    "Le CLI prépare la connexion. La page de connexion ne s’ouvre que sur demande.",
                    "Continuer",
                ),
                _ => (
                    "Retirer l’accès enregistré par le CLI pour tous les projets ? Cette opération ne révoque pas la clé chez le fournisseur.",
                    "Déconnecter",
                ),
            };
            body = body.child(label(info).line_height(px(19.)));
            if matches!(op.method, KEY | LOGIN) {
                body = body.child(
                    label("Ce choix peut remplacer un accès existant pour ce fournisseur.")
                        .text_color(rgb(AMBER)),
                )
            }
            if !p.editing() {
                confirm = Some(button)
            }
        }
        body.child(
            row()
                .gap_2()
                .justify_end()
                .child(btn("Annuler").on_click(cx.listener(|s, _, _, cx| {
                    s.panel_mut().abort();
                    cx.notify()
                })))
                .when_some(confirm, |d, button| {
                    d.child(primary(button).on_click(cx.listener(|s, _, _, cx| {
                        s.panel_mut().confirm(cx);
                        cx.notify()
                    })))
                }),
        )
    }
    fn skill_form(&self, f: &Form, cx: &mut Context<Self>) -> Div {
        let heading = col()
            .gap_3()
            .rounded_lg()
            .p_4()
            .bg(rgb(PANEL))
            .child(title("Créer une skill utilisateur"))
            .child(label(
                "Le CLI crée un fichier SKILL.md dans son dossier global de skills.",
            ))
            .child(field(&f.title))
            .child(field(&f.detail));
        let cancel = btn("Annuler").on_click(cx.listener(|s, _, w, cx| {
            let p = s.panel_mut();
            p.abort();
            w.focus(&p.focus);
            cx.notify()
        }));
        let save = primary("Créer").on_click(cx.listener(|s, _, w, cx| {
            let p = s.panel_mut();
            let Some(f) = &p.form else { return };
            let name = f.title.read(cx).content.trim().to_owned();
            let desc = f.detail.read(cx).content.trim().to_owned();
            if !valid_skill(&name, &desc) {
                p.note = Some((
                    "Nom court en minuscules, chiffres et tirets · description sur une ligne.",
                    true,
                ))
            } else {
                p.start(CREATE, json!({"name":name,"description":desc}));
                w.focus(&p.focus)
            }
            cx.notify()
        }));
        heading.child(row().justify_end().gap_2().child(cancel).child(save))
    }
    fn clear_filter(&mut self, all: bool, w: &mut Window, cx: &mut Context<Self>) {
        let p = self.panel_mut();
        if all {
            p.scope = 0;
        }
        p.limit = 60;
        p.scroll.set_offset(point(px(0.), px(0.)));
        p.query.update(cx, |v, cx| v.clear(cx));
        w.focus(&p.query.focus_handle(cx));
        cx.notify();
    }
    pub fn settings_view(&self, cx: &mut Context<Self>) -> Div {
        let p = self.settings.as_ref().unwrap();
        let (name, _, subtitle, _) = p.page.info();
        let q = p.query.read(cx).content.trim().to_lowercase();
        let busy = p.request.is_some();
        if p.index {
            return self.settings_index(p, &q, cx);
        }
        let mut body = col()
            .size_full()
            .max_w(px(796.))
            .p_6()
            .pt(px(31.))
            .gap_4()
            .child(
                row()
                    .gap_3()
                    .child(
                        col()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(24.))
                                    .line_height(px(31.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(name),
                            )
                            .child(label(subtitle).text_size(px(13.)).line_height(px(19.))),
                    )
                    .when(
                        !busy
                            && p.confirm.is_none()
                            && p.form.is_none()
                            && p.page.info().3 != LOCAL,
                        |d| {
                            d.child(ui::action("refresh6", "Actualiser").on_click(cx.listener(
                                |s, _, _, cx| {
                                    quota::refresh();
                                    s.panel_mut().load();
                                    cx.notify()
                                },
                            )))
                        },
                    ),
            );
        if p.source
            .and_then(|i| self.chats.get(i))
            .is_some_and(|c| c.run.permission.is_some())
        {
            body = body.child(pill(
                "L’agent attend ton accord · retourne à la conversation.",
                AMBER,
            ))
        }
        if let Some((note, error)) = p.note {
            body = body.child(
                label(note)
                    .text_color(rgb(if error { AMBER } else { GREEN }))
                    .p_2()
                    .bg(rgb(0x192028))
                    .rounded_md(),
            )
        }
        if let Some((note, error)) = &p.message {
            body = body.child(
                label(note.clone())
                    .text_color(rgb(if *error { AMBER } else { GREEN }))
                    .p_2()
                    .bg(rgb(0x192028))
                    .rounded_md(),
            )
        }
        if busy && p.login.is_none() {
            body = body.child(row().gap_2().child(ui::orb()).child(label(if p.editing() {
                "Enregistrement…"
            } else {
                "Lecture du CLI…"
            })))
        }
        let section = if let Some(op) = &p.confirm {
            self.auth_card(p, op, cx)
        } else if let Some(f) = &p.form {
            self.skill_form(f, cx)
        } else if p.page.info().3 == LOCAL {
            self.custom_view(p, cx)
        } else if p.data.is_null() {
            col()
        } else if p.page == General {
            self.general_view(p, cx)
        } else {
            let filters = match p.page {
                Models => ["Session", "Auxiliaire", "Image"],
                Skills => ["Toutes", "Activées", "Désactivées"],
                _ => ["Tous", "Connectés", "Autres"],
            };
            let mut bar = row().gap_3().child(
                row()
                    .gap_1()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(rgba(0xffffff10))
                    .bg(rgba(0xffffff08))
                    .child(ui::glyph("search", 15., DIM))
                    .child(div().min_w_0().flex_1().child(p.query.clone()))
                    .when(q.is_empty(), |d| d.child(ui::keycap("⌘ F")))
                    .when(!q.is_empty(), |d| {
                        d.child(
                            ui::action("close", "Effacer la recherche")
                                .id("clear-filter")
                                .size(px(23.))
                                .on_click(cx.listener(|s, _, w, cx| s.clear_filter(false, w, cx))),
                        )
                    }),
            );
            let mut tabs = row()
                .flex_shrink_0()
                .gap(px(2.))
                .p(px(3.))
                .rounded(px(9.))
                .bg(rgba(0xffffff08));
            for (i, s) in filters.into_iter().enumerate() {
                let filter = if p.page == Models {
                    icon_btn(
                        s,
                        ["thread", "layers", "image"][i],
                        if i == p.scope { ICE } else { DIM },
                    )
                } else {
                    btn(s)
                };
                tabs = tabs.child(
                    filter
                        .px_2()
                        .py_1()
                        .text_color(rgb(0xbfbfc4))
                        .when(i == p.scope, |d| d.bg(rgb(0x303034)).text_color(rgb(TEXT)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            let p = s.panel_mut();
                            p.scope = i;
                            p.limit = 60;
                            p.scroll.set_offset(point(px(0.), px(0.)));
                            cx.notify()
                        })),
                )
            }
            bar = bar.child(tabs);
            body = body.child(bar);
            if p.page == Models {
                self.model_view(p, &q, cx)
            } else {
                self.catalog(p, &q, cx)
            }
        };
        body = body.child(
            div()
                .id("pref-scroll")
                .track_scroll(&p.scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(motion::appear(
                    section.pb_4(),
                    ("settings-page", p.page as usize),
                    145,
                    4.,
                )),
        );
        self.settings_shell(p, cx).child(
            row()
                .h_full()
                .flex_1()
                .min_w_0()
                .justify_center()
                .child(body),
        )
    }
    /// Keys work the same in the list of sections and inside each of them.
    fn settings_shell(&self, p: &Panel, cx: &mut Context<Self>) -> Div {
        row()
            .size_full()
            .bg(rgb(NIGHT))
            .text_color(rgb(TEXT))
            .font_family(".SystemUIFont")
            .text_size(px(15.))
            .key_context("Preferences")
            .track_focus(&p.focus)
            .on_action(cx.listener(|s, _: &PageOne, w, cx| {
                let p = s.panel_mut();
                if p.confirm.is_none() && p.form.is_none() && p.page != General {
                    p.switch(General, w, cx);
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &PageTwo, w, cx| {
                let p = s.panel_mut();
                if p.confirm.is_none() && p.form.is_none() && p.page != Providers {
                    p.switch(Providers, w, cx);
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &PageThree, w, cx| {
                let p = s.panel_mut();
                if p.confirm.is_none() && p.form.is_none() && p.page != Models {
                    p.switch(Models, w, cx);
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &PageFour, w, cx| {
                let p = s.panel_mut();
                if p.confirm.is_none() && p.form.is_none() && p.page != Mcp {
                    p.switch(Mcp, w, cx);
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &PageFive, w, cx| {
                let p = s.panel_mut();
                if p.confirm.is_none() && p.form.is_none() && p.page != Skills {
                    p.switch(Skills, w, cx);
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &PageSix, w, cx| {
                let p = s.panel_mut();
                if p.confirm.is_none() && p.form.is_none() && p.page != Agents {
                    p.switch(Agents, w, cx);
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &PageSeven, w, cx| {
                let p = s.panel_mut();
                if p.confirm.is_none() && p.form.is_none() && p.page != Look {
                    p.switch(Look, w, cx);
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &PageEight, w, cx| {
                let p = s.panel_mut();
                if p.confirm.is_none() && p.form.is_none() && p.page != Keys {
                    p.switch(Keys, w, cx);
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &FindSetting, w, cx| {
                let p = s.panel_mut();
                if p.page != General
                    && p.page.info().3 != LOCAL
                    && p.confirm.is_none()
                    && p.form.is_none()
                    && !p.data.is_null()
                {
                    w.focus(&p.query.focus_handle(cx));
                    cx.notify()
                }
            }))
            .on_action(cx.listener(|s, _: &Dismiss, w, cx| {
                let p = s.panel_mut();
                if p.role.take().is_some() {
                    p.message = None;
                    w.focus(&p.focus);
                    cx.notify()
                } else if p.query.focus_handle(cx).is_focused(w)
                    && !p.query.read(cx).content.is_empty()
                {
                    p.query.update(cx, |v, cx| v.clear(cx));
                    cx.notify()
                } else if p.confirm.is_some() || p.form.is_some() {
                    p.abort();
                    w.focus(&p.focus);
                    cx.notify()
                } else {
                    s.exit_settings(w, cx)
                }
            }))
            .on_action(cx.listener(|s, _: &Settings, w, cx| s.exit_settings(w, cx)))
            .on_action(cx.listener(|s, _: &Quit, w, cx| {
                if !s.panel_mut().editing() && s.allow_quit(w, cx) {
                    cx.quit()
                }
            }))
    }
    /// Every section on one page, searchable, next to the threads.
    fn settings_index(&self, p: &Panel, q: &str, cx: &mut Context<Self>) -> Div {
        let q = search::fold(q);
        let found = PAGES.into_iter().enumerate().filter(|(_, page)| {
            let (name, _, about, _) = page.info();
            let text = search::fold(&format!("{name} {about} {}", page.words()));
            q.split_whitespace().all(|w| text.contains(w))
        });
        let rows: Vec<_> = found
            .map(|(i, page)| {
                let (name, icon, about, _) = page.info();
                let line = row()
                    .id(("section", i))
                    .group(lunicons::GROUP)
                    .h(px(40.))
                    .px(px(10.))
                    .gap(px(12.))
                    .rounded(px(9.))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(0xffffff0b)))
                    .child(lunicons::control(icon, 17., look::SOFT, false))
                    .child(div().text_size(px(14.)).whitespace_nowrap().child(name))
                    .child(
                        label(about)
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_right()
                            .text_size(px(12.)),
                    )
                    .child(ui::keycap(format!("⌘{}", i + 1)))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.panel_mut().switch(page, w, cx);
                        cx.notify()
                    }));
                motion::appear(
                    row().w_full().child(line.flex_1().min_w_0()),
                    ("section-in", i),
                    150 + i as u64 * 22,
                    7.,
                )
            })
            .collect();
        let none = rows.is_empty();
        self.settings_shell(p, cx).child(
            row().h_full().flex_1().min_w_0().justify_center().child(
                col()
                    .size_full()
                    .max_w(px(640.))
                    .p_6()
                    .pt(px(26.))
                    .gap(px(14.))
                    .child(
                        row()
                            .h(px(40.))
                            .px(px(12.))
                            .gap_2()
                            .rounded(px(11.))
                            .bg(rgba(0xffffff0b))
                            .child(ui::glyph("search", 16., DIM))
                            .child(div().flex_1().min_w_0().child(p.query.clone())),
                    )
                    .child(col().gap(px(2.)).children(rows))
                    .when(none, |d| d.child(label("Aucun réglage trouvé").px_3())),
            ),
        )
    }
    /// The window around the settings: threads stay in reach on the left.
    pub fn settings_page(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let (_, left, _) = self.layout(w);
        let rail = chrome::rail_width(w);
        let side = !self.solo && f32::from(w.viewport_size().width) > 980.;
        let index = self.settings.as_ref().is_none_or(|p| p.index);
        let bar = row()
            .h(px(chrome::HEIGHT))
            .w_full()
            .flex_shrink_0()
            .pl(px(rail + if side { left + 16. } else { 46. }))
            .when(!sys::WINDOWS, |d| d.pr(px(10.)))
            .gap_1()
            .when(!index, |d| {
                d.child(
                    ui::action("back", "Tous les réglages")
                        .id("settings-back")
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.panel_mut().to_index(w, cx);
                            cx.notify()
                        })),
                )
            })
            .child(
                label("Réglages")
                    .px_2()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(TEXT)),
            )
            .child(chrome::drag_area())
            .child(
                ui::action("close", "Fermer les réglages  Échap")
                    .id("settings-close")
                    .on_click(cx.listener(|s, _, w, cx| s.exit_settings(w, cx))),
            )
            .children(chrome::controls(w));
        let threads = side.then(|| {
            div()
                .w(px(left + 16.))
                .h_full()
                .flex_shrink_0()
                .overflow_hidden()
                .child(self.navigation(left, w, cx))
        });
        let body = self.settings_view(cx);
        col()
            .size_full()
            .bg(rgb(PANEL))
            .text_color(rgb(TEXT))
            .font_family(".SystemUIFont")
            .text_size(px(15.))
            .child(bar)
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_start()
                    .when(!self.solo, |d| d.child(self.strip(rail, cx)))
                    .children(threads)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .pr(px(8.))
                            .pb(px(8.))
                            .child(
                                div()
                                    .size_full()
                                    .rounded(px(16.))
                                    .overflow_hidden()
                                    .bg(rgb(NIGHT))
                                    .child(motion::appear(
                                        body,
                                        ("settings-in", index as usize),
                                        170,
                                        6.,
                                    )),
                            ),
                    ),
            )
            .children(self.overlay_view(w, cx))
    }
}
