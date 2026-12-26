//! Models offered by Unharnessed, sorted by family, with the effort of the
//! active one. The CLI lists every connected account in a single catalog.
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    sync::{LazyLock, RwLock},
    time::Instant,
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Library {
    favorites: Vec<String>,
    /// Last catalog, for the settings page and roles before any chat is open.
    catalog: Vec<Value>,
}
static LIBRARY: LazyLock<RwLock<Library>> = LazyLock::new(|| {
    let saved = file()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|raw| serde_json::from_slice(&raw).ok());
    RwLock::new(saved.unwrap_or_default())
});
fn file() -> Option<PathBuf> {
    #[cfg(test)]
    return None;
    #[cfg(not(test))]
    workspace::directory().map(|d| d.join("models.json"))
}
fn change(edit: impl FnOnce(&mut Library)) {
    let Ok(mut lib) = LIBRARY.write() else { return };
    edit(&mut lib);
    if let (Some(path), Ok(raw)) = (file(), serde_json::to_vec(&*lib))
        && let Err(e) = workspace::atomic(&path, &raw)
    {
        eprintln!("Modèles non enregistrés : {e}")
    }
}
fn option<'a>(config: &'a Value, id: &str) -> Option<&'a Value> {
    config.as_array()?.iter().find(|o| o["id"] == id)
}
fn listed(config: &Value) -> Option<&Vec<Value>> {
    option(config, "model")?["options"].as_array()
}
fn current(config: &Value) -> Option<&Value> {
    let now = &option(config, "model")?["currentValue"];
    listed(config)?.iter().find(|v| v["value"] == *now)
}
pub fn learn(config: &Value) {
    let Some(list) = listed(config).filter(|l| !l.is_empty()) else {
        return;
    };
    if LIBRARY.read().is_ok_and(|l| l.catalog != *list) {
        change(|l| l.catalog = list.clone())
    }
}
/// Name and provider: `Claude Opus 4.5 (latest) (anthropic)`.
fn split(v: &Value) -> (String, String) {
    let full = v["name"].as_str().or(v["value"].as_str()).unwrap_or("");
    let full = full.replace(" (latest)", "");
    let cut = full.strip_suffix(')').and_then(|s| s.rsplit_once(" ("));
    let (name, provider) = cut.unwrap_or((&full, ""));
    (name.to_owned(), provider.to_owned())
}
/// Name of the active model, without its family: the icon already says it.
pub fn name(config: &Value) -> String {
    current(config)
        .map(|v| short(&split(v).0))
        .unwrap_or_default()
}
fn short(name: &str) -> String {
    let rest = name.strip_prefix("Claude ").unwrap_or(name);
    rest.to_owned()
}
pub fn brand(config: &Value) -> &'static str {
    current(config).map_or("", |v| icons::model(v).0)
}
pub fn tint(brand: &str) -> u32 {
    match brand {
        "claude" => 0xe88a68,
        "openai" => 0x83dcc0,
        "gemini" => 0x82a8ff,
        "grok" => 0xdcdce2,
        _ => look::ACCENT,
    }
}
fn family(brand: &str) -> String {
    match brand {
        "claude" => "Claude".into(),
        "openai" => "GPT".into(),
        "gemini" => "Gemini".into(),
        "grok" => "Grok".into(),
        "deepseek" => "DeepSeek".into(),
        "model7" => "Autres modèles".into(),
        other => {
            let mut c = other.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        }
    }
}

#[derive(Clone, Debug)]
pub struct Model {
    pub id: String,
    pub name: String,
    provider: String,
    pub mark: icons::Mark,
    pub favorite: bool,
    /// `Opus` in `Claude Opus 5.6`.
    line: String,
    version: f32,
    /// Newest of its line, in the current generation of its family.
    pub recent: bool,
}
/// The first number of a name is its version. `4.20` is 4.2, before 4.3.
fn version(name: &str) -> (String, f32) {
    let mut found = None;
    let bare = name.split(" (").next().unwrap_or(name);
    let line: Vec<_> = bare
        .split([' ', '-'])
        .filter(|w| match w.parse::<f32>() {
            Ok(n) if found.is_none() => {
                found = Some(n);
                false
            }
            _ => true,
        })
        .collect();
    (line.join(" ").to_lowercase(), found.unwrap_or(0.))
}
/// Families in a stable order, recent models first, then by version.
fn sorted(list: &[Value], favorites: &[String]) -> Vec<Model> {
    // Some models are listed twice: by name and by dated version.
    let dated = |v: &Value| {
        let id = v["value"].as_str().unwrap_or_default();
        let id = id.trim_end_matches(['"', ']']);
        let date = id.rsplit('-').next().unwrap_or_default();
        date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit())
    };
    let twin = |v: &Value| dated(v) && list.iter().any(|o| !dated(o) && split(o) == split(v));
    let mut all: Vec<Model> = list
        .iter()
        .filter(|v| !twin(v))
        .filter_map(|v| {
            let id = v["value"].as_str()?.to_owned();
            let (name, provider) = split(v);
            let (line, version) = version(&name);
            Some(Model {
                favorite: favorites.contains(&id),
                mark: icons::model(v),
                recent: false,
                id,
                name,
                provider,
                line,
                version,
            })
        })
        .collect();
    let seen: Vec<_> = all
        .iter()
        .map(|m| (m.mark.0, m.line.clone(), m.version))
        .collect();
    for m in &mut all {
        let same = seen.iter().filter(|(b, ..)| *b == m.mark.0);
        let top = same.clone().map(|s| s.2).fold(0., f32::max);
        let line = same
            .filter(|s| s.1 == m.line)
            .map(|s| s.2)
            .fold(0., f32::max);
        m.recent = m.version == line && m.version.floor() >= top.floor();
    }
    all.sort_by(|a, b| {
        rank(a.mark.0)
            .cmp(&rank(b.mark.0))
            .then_with(|| a.mark.0.cmp(b.mark.0))
            .then_with(|| b.recent.cmp(&a.recent))
            .then_with(|| b.version.total_cmp(&a.version))
            .then_with(|| a.name.cmp(&b.name))
    });
    all
}
fn rank(brand: &str) -> usize {
    ["claude", "openai", "gemini", "grok"]
        .iter()
        .position(|b| *b == brand)
        .unwrap_or(if brand == "model7" { 99 } else { 9 })
}
pub fn all() -> Vec<Model> {
    LIBRARY
        .read()
        .map(|l| sorted(&l.catalog, &l.favorites))
        .unwrap_or_default()
}
const LATEST: &str = "latest:";
pub fn latest(brand: &str) -> String {
    format!("{LATEST}{brand}")
}
/// Families present in the catalog, in display order.
pub fn families(list: &[Model]) -> Vec<icons::Mark> {
    let mut out: Vec<icons::Mark> = vec![];
    for m in list {
        if !out.iter().any(|b| b.0 == m.mark.0) {
            out.push(m.mark)
        }
    }
    out
}
fn pick(list: &[Model], wanted: &str) -> Option<Model> {
    match wanted.strip_prefix(LATEST) {
        Some(brand) => list.iter().find(|m| m.mark.0 == brand).cloned(),
        None => list.iter().find(|m| m.id == wanted).cloned(),
    }
}
/// The exact model to start with. Empty means the default of the CLI, also when
/// the wanted model or its account is gone.
pub fn resolve(wanted: &str) -> String {
    let list = all();
    if list.is_empty() && !wanted.starts_with(LATEST) {
        return wanted.to_owned();
    }
    pick(&list, wanted).map(|m| m.id).unwrap_or_default()
}
pub fn caption(wanted: &str) -> String {
    if wanted.is_empty() {
        return "Modèle par défaut".into();
    }
    match (pick(&all(), wanted), wanted.strip_prefix(LATEST)) {
        (Some(m), None) => m.name,
        (Some(m), Some(_)) => format!("{} · le plus récent", m.name),
        (None, Some(brand)) => format!("{} · le plus récent", family(brand)),
        (None, None) => "Modèle indisponible · modèle par défaut".into(),
    }
}
pub fn mark(wanted: &str) -> icons::Mark {
    match (pick(&all(), wanted), wanted.strip_prefix(LATEST)) {
        (Some(m), _) => m.mark,
        (None, Some("claude")) => icons::brand("claude"),
        (None, Some("openai")) => icons::brand("openai"),
        _ => icons::Mark("glyph", look::ICE),
    }
}
fn toggle_favorite(id: &str) {
    change(|l| {
        let before = l.favorites.len();
        l.favorites.retain(|f| f != id);
        if l.favorites.len() == before {
            l.favorites.push(id.into())
        }
    })
}
fn matches(m: &Model, query: &str) -> bool {
    let text = search::fold(&format!("{} {} {}", m.name, m.provider, family(m.mark.0)));
    query.split_whitespace().all(|w| text.contains(w))
}

#[derive(Clone, Copy, PartialEq)]
enum Shelf {
    Starred,
    Family(&'static str),
}
fn shelf(s: Shelf) -> Vec<Model> {
    let list = all();
    match s {
        Shelf::Family(b) => list.into_iter().filter(|m| m.mark.0 == b).collect(),
        Shelf::Starred => {
            let order = LIBRARY
                .read()
                .map(|l| l.favorites.clone())
                .unwrap_or_default();
            order.iter().filter_map(|id| pick(&list, id)).collect()
        }
    }
}
/// Older models get their own heading, except in favourites and search.
fn heading(rows: &[Model], i: usize, plain: bool) -> bool {
    !plain && i > 0 && rows[i - 1].recent && !rows[i].recent
}
pub struct Panel {
    chat: usize,
    shelf: Shelf,
    query: Entity<editor::TextInput>,
    scroll: ScrollHandle,
    index: usize,
    /// Arrow keys move in the efforts rather than in the models.
    efforts: bool,
}
impl Panel {
    pub fn belongs_to(&self, chat: usize) -> bool {
        self.chat == chat
    }
    pub fn composing(&self, cx: &App) -> bool {
        self.query.read(cx).composing()
    }
}
impl Chat {
    pub fn value(&self, key: &str) -> &str {
        option(&self.config, key)
            .and_then(|o| o["currentValue"].as_str())
            .unwrap_or_default()
    }
    pub fn can_configure(&self) -> bool {
        matches!(self.status, "Prêt" | "Réglage…" | "Connexion…")
            || self.shared() && self.status == "Déconnecté"
    }
    /// Settings are applied one by one, when the agent can take them.
    pub fn wish(&mut self, key: &str, value: &str) {
        self.wishes.retain(|(k, _)| k != key);
        self.wishes.push_back((key.into(), value.into()));
    }
    pub fn grant(&mut self) -> bool {
        if self.status != "Prêt" {
            return false;
        }
        let Some((key, value)) = self.wishes.pop_front() else {
            return false;
        };
        let known = option(&self.config, &key);
        if known.is_some_and(|o| o["currentValue"] == value.as_str()) {
            return true;
        }
        let offered = known.is_some_and(|o| match o["options"].as_array() {
            Some(list) => list.iter().any(|v| v["value"] == value.as_str()),
            None => true,
        });
        if !offered {
            // The new model may simply not have this setting.
            if key == "model" {
                self.draft.error = "Ce modèle n’est plus proposé par cet agent.".into();
            }
        } else if self.agent.tx.send(Input::Set(key, value)).is_ok() {
            self.status = "Réglage…"
        }
        true
    }
}
const ROW: f32 = 36.;
impl Desk {
    pub fn toggle_models(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // The click that closed the panel from outside also reaches its button.
        let closed = self
            .models_closed
            .is_some_and(|t| t.elapsed() < Duration::from_millis(350));
        self.models_closed = None;
        if self.models.is_some() || closed {
            self.close_models(w, cx);
        } else {
            self.open_models("", w, cx)
        }
    }
    pub fn open_models(&mut self, query: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() || self.settings.is_some() {
            return;
        }
        let Some(c) = self
            .chats
            .get_mut(self.index)
            .filter(|c| !c.dormant && !c.browsing && c.can_configure())
        else {
            return;
        };
        c.dismiss(cx);
        let active = c.value("model").to_owned();
        let family = brand(&c.config);
        let starred = shelf(Shelf::Starred).iter().any(|m| m.id == active);
        let input = editor::compact_field(cx, "Rechercher un modèle…", query.into(), false);
        cx.observe(&input, |s, _, cx| {
            if let Some(p) = &mut s.models {
                p.index = 0;
                p.efforts = false;
                p.scroll = ScrollHandle::new();
            }
            cx.notify()
        })
        .detach();
        w.focus(&input.focus_handle(cx));
        let mut panel = Panel {
            chat: self.index,
            shelf: if starred {
                Shelf::Starred
            } else {
                Shelf::Family(family)
            },
            query: input,
            scroll: ScrollHandle::new(),
            index: 0,
            efforts: false,
        };
        if query.is_empty() {
            let rows = shelf(panel.shelf);
            panel.index = rows.iter().position(|m| m.id == active).unwrap_or(0);
            let top = panel
                .index
                .saturating_sub(3)
                .min(rows.len().saturating_sub(7));
            panel
                .scroll
                .set_offset(point(px(0.), px(-(top as f32) * ROW)));
        }
        self.models = Some(panel);
        cx.notify()
    }
    pub fn close_models(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.models.take().is_none() {
            return false;
        }
        if let Some(c) = self.chats.get(self.index) {
            w.focus(&c.editor.focus_handle(cx))
        }
        cx.notify();
        true
    }
    fn found(&self, cx: &App) -> Vec<Model> {
        let Some(p) = &self.models else {
            return vec![];
        };
        let query = search::fold(p.query.read(cx).content.trim());
        if query.is_empty() {
            return shelf(p.shelf);
        }
        let mut found: Vec<_> = all().into_iter().filter(|m| matches(m, &query)).collect();
        // The family in use first, then recent models of every family.
        let now = self.chats.get(p.chat).map_or("", |c| brand(&c.config));
        found.sort_by_key(|m| (m.mark.0 != now, !m.recent));
        found
    }
    fn efforts(&self) -> (Vec<String>, usize) {
        let Some(c) = self.models.as_ref().and_then(|p| self.chats.get(p.chat)) else {
            return (vec![], 0);
        };
        let list: Vec<String> = option(&c.config, "thought_level")
            .and_then(|o| o["options"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|v| v["value"].as_str().map(str::to_owned))
            .collect();
        let now = list
            .iter()
            .position(|v| v == c.value("thought_level"))
            .unwrap_or(0);
        (list, now)
    }
    /// Arrow keys: models move a cursor, efforts apply at once.
    pub fn move_models(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        let rows = self.found(cx);
        let count = rows.len();
        let (efforts, now) = self.efforts();
        let Some(p) = &mut self.models else {
            return false;
        };
        let turn = |i: usize, n: usize| (i as isize + step).rem_euclid(n.max(1) as isize) as usize;
        if p.efforts {
            if let Some(value) = efforts.get(turn(now, efforts.len())) {
                let (chat, value) = (p.chat, value.clone());
                self.set_choice(chat, "thought_level", &value, cx);
            }
        } else if count > 0 {
            p.index = turn(p.index.min(count - 1), count);
            let plain = p.shelf == Shelf::Starred || !p.query.read(cx).content.trim().is_empty();
            let above = (0..=p.index).filter(|i| heading(&rows, *i, plain)).count();
            p.scroll.scroll_to_item(p.index + above);
        }
        cx.notify();
        true
    }
    pub fn switch_column(&mut self, cx: &mut Context<Self>) -> bool {
        let some = !self.efforts().0.is_empty();
        let Some(p) = &mut self.models else {
            return false;
        };
        p.efforts = some && !p.efforts;
        cx.notify();
        true
    }
    /// Enter takes the model under the cursor and goes back to the draft.
    pub fn confirm_models(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(p) = &self.models else {
            return false;
        };
        let (index, efforts) = (p.index, p.efforts);
        if !efforts {
            self.take_model(index, cx);
        }
        self.close_models(w, cx)
    }
    pub fn take_model(&mut self, i: usize, cx: &mut Context<Self>) -> bool {
        let Some(m) = self.found(cx).into_iter().nth(i) else {
            return self.models.is_some();
        };
        let Some(p) = &mut self.models else {
            return false;
        };
        p.index = i;
        if let Some(c) = self.chats.get_mut(p.chat) {
            c.wish("model", &m.id)
        }
        cx.notify();
        true
    }
    fn set_choice(&mut self, chat: usize, key: &str, value: &str, cx: &mut Context<Self>) {
        if let Some(c) = self.chats.get_mut(chat) {
            c.wish(key, value)
        }
        cx.notify()
    }
    /// Of the button below, with its gap.
    pub fn models_width(&self, c: &Chat, compact: bool, w: &Window) -> f32 {
        let wide = |t: &str| pill::measure(t, 12.5, FontWeight::NORMAL, w);
        if preferences::accounts::missing()
            && preferences::accounts::usable(c.value("model")) == Some(false)
        {
            return wide("Connecter un compte") + 40.;
        }
        let name = match name(&c.config) {
            n if !n.is_empty() => n,
            _ => "Connexion…".into(),
        };
        let level = picker::effort(c.value("thought_level"));
        let level = if level.is_empty() {
            0.
        } else {
            wide(level) + 36.
        };
        wide(&name).min(if compact { 104. } else { 178. }) + 32. + level
    }
    pub fn models_button(&self, c: &Chat, compact: bool, cx: &mut Context<Self>) -> Div {
        let shown = self.models.is_some();
        let ready = c.can_configure();
        let name = match name(&c.config) {
            n if !n.is_empty() => n,
            _ if c.status == "Connexion…" => "Connexion…".into(),
            _ => "Modèle".into(),
        };
        let mark = current(&c.config).map_or(icons::Mark("model7", DIM), icons::model);
        let level = picker::effort(c.value("thought_level")).to_owned();
        let chip = |id: &'static str, active: bool| {
            row()
                .id(id)
                .h(px(25.))
                .px(px(6.))
                .gap(px(6.))
                .rounded(px(7.))
                .text_size(px(12.5))
                .when(active, |d| d.bg(rgba(0xffffff17)))
                .when(!ready, |d| d.opacity(0.6))
                .when(ready, |d| {
                    d.cursor_pointer().hover(|d| d.bg(rgba(0xffffff0f)))
                })
        };
        if preferences::accounts::missing()
            && preferences::accounts::usable(c.value("model")) == Some(false)
        {
            // A model that nobody can use is not worth showing.
            return row().flex_shrink_0().child(
                row()
                    .id("composer-connect")
                    .h(px(25.))
                    .px(px(8.))
                    .gap(px(6.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .bg(rgba(0x86defc1c))
                    .hover(|d| d.bg(rgba(0x86defc30)))
                    .child(ui::glyph("accounts", 14., ICE))
                    .child(
                        label("Connecter un compte")
                            .text_size(px(12.5))
                            .text_color(rgb(ICE))
                            .whitespace_nowrap(),
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.show_accounts(w, cx))),
            );
        }
        let effort_open = self.models.as_ref().is_some_and(|p| p.efforts);
        let button = row()
            .gap(px(4.))
            .child(
                chip("composer-models", shown && !effort_open)
                    .child(mark.small(14.))
                    .child(
                        label(chrome::caption(
                            name,
                            if compact { 104. } else { 178. },
                            12.5,
                            cx,
                        ))
                        .text_size(px(12.5))
                        .text_color(rgb(look::SOFT))
                        .whitespace_nowrap(),
                    )
                    .when(!shown, |d| {
                        d.tooltip(|_, cx| cx.new(|_| ui::Tip("Modèle et effort  ⌘ E")).into())
                    })
                    .when(ready, |d| {
                        d.on_click(cx.listener(|s, _, w, cx| s.toggle_models(w, cx)))
                    }),
            )
            .when(!level.is_empty(), |d| {
                d.child(
                    chip("composer-effort", effort_open)
                        .child(ui::glyph("gauge", 14., DIM))
                        .child(label(level).text_size(px(12.5)).whitespace_nowrap())
                        .when(ready, |d| {
                            d.on_click(cx.listener(|s, _, w, cx| {
                                s.toggle_models(w, cx);
                                s.switch_column(cx);
                            }))
                        }),
                )
            });
        row()
            .relative()
            .flex_shrink_0()
            .child(button)
            .when(shown, |d| {
                d.child(
                    div()
                        .absolute()
                        .right_0()
                        .top_0()
                        .size(px(0.))
                        .child(deferred(
                            anchored()
                                .anchor(Corner::BottomRight)
                                .offset(point(px(0.), px(-8.)))
                                .snap_to_window_with_margin(px(10.))
                                .child(self.models_panel(c, compact, cx)),
                        )),
                )
            })
    }
    fn models_panel(&self, c: &Chat, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(p) = &self.models else {
            return div().into_any_element();
        };
        let height = if compact { 316. } else { 344. };
        let body = div()
            .flex()
            .h(px(height))
            .child(self.shelves(p, cx))
            .child(self.model_list(p, c, cx))
            .child(self.effort_list(p, c, compact, cx));
        let panel = ui::popover()
            .relative()
            .w(px(if compact { 500. } else { 556. }))
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                if s.models.take().is_some() {
                    s.models_closed = Some(Instant::now());
                    cx.notify()
                }
            }))
            .child(body)
            .child(self.model_footer(c));
        motion::appear(panel, "models-panel", 150, 4.)
    }
    fn shelves(&self, p: &Panel, cx: &mut Context<Self>) -> Div {
        let searching = !p.query.read(cx).content.trim().is_empty();
        let item = |id: usize, on: bool, icon: AnyElement, hint: String| {
            row()
                .id(("shelf", id))
                .relative()
                .size(px(36.))
                .justify_center()
                .rounded(px(9.))
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0xffffff0d)))
                .child(icon)
                .when(on, |d| {
                    d.child(
                        div()
                            .absolute()
                            .right(px(-4.))
                            .top(px(9.))
                            .w(px(2.))
                            .h(px(18.))
                            .rounded_full()
                            .bg(rgb(TEXT)),
                    )
                })
                .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(hint.clone())).into())
        };
        let on = |s: Shelf| !searching && p.shelf == s;
        let star = on(Shelf::Starred);
        let mut rail = col()
            .w(px(45.))
            .flex_shrink_0()
            .items_center()
            .py(px(7.))
            .gap(px(3.))
            .border_r_1()
            .border_color(rgba(0xffffff12))
            .child(
                item(
                    0,
                    star,
                    ui::glyph("star-fill", 17., if star { TEXT } else { DIM }).into_any_element(),
                    "Favoris".into(),
                )
                .on_click(cx.listener(|s, _, w, cx| s.show_shelf(Shelf::Starred, w, cx))),
            )
            .child(div().h(px(1.)).w(px(22.)).my(px(2.)).bg(rgba(0xffffff14)));
        for (i, m) in families(&all()).into_iter().enumerate() {
            let b = m.0;
            rail = rail.child(
                item(
                    i + 1,
                    on(Shelf::Family(b)),
                    m.small(18.).into_any_element(),
                    family(b),
                )
                .on_click(cx.listener(move |s, _, w, cx| s.show_shelf(Shelf::Family(b), w, cx))),
            )
        }
        rail.child(div().flex_1()).child(
            item(
                99,
                false,
                ui::glyph("plus", 17., DIM).into_any_element(),
                "Connecter un fournisseur".into(),
            )
            .on_click(cx.listener(|s, _, w, cx| {
                s.close_models(w, cx);
                s.open_providers(w, cx)
            })),
        )
    }
    fn show_shelf(&mut self, to: Shelf, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.models else { return };
        p.shelf = to;
        p.index = 0;
        p.efforts = false;
        p.scroll = ScrollHandle::new();
        let query = p.query.clone();
        query.update(cx, |v, cx| v.clear(cx));
        w.focus(&query.focus_handle(cx));
        cx.notify()
    }
    fn model_list(&self, p: &Panel, c: &Chat, cx: &mut Context<Self>) -> Div {
        let rows = self.found(cx);
        let searching = !p.query.read(cx).content.trim().is_empty();
        let plain = searching || p.shelf == Shelf::Starred;
        let wanted = c.wishes.iter().find(|(k, _)| k == "model");
        let active = wanted.map_or_else(|| c.value("model"), |(_, v)| v.as_str());
        let chosen = p.index.min(rows.len().saturating_sub(1));
        let mut list = col()
            .id("model-rows")
            .track_scroll(&p.scroll)
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .px(px(8.))
            .pb(px(8.));
        if rows.is_empty() {
            let text = match p.shelf {
                _ if searching => "Aucun modèle trouvé".to_owned(),
                Shelf::Starred => {
                    "Aucun favori · clique sur l’étoile d’un modèle pour le garder ici.".into()
                }
                Shelf::Family(_) if c.config.is_null() => "Lecture des modèles…".into(),
                Shelf::Family(_) => "Aucun modèle · connecte un fournisseur avec +".into(),
            };
            list = list.child(label(text).p_2().line_height(px(19.)));
        }
        let names: Vec<_> = rows.iter().map(|m| m.name.clone()).collect();
        let breaks: Vec<_> = (0..rows.len()).map(|i| heading(&rows, i, plain)).collect();
        for (i, m) in rows.into_iter().enumerate() {
            if breaks[i] {
                list = list.child(
                    label("Versions précédentes")
                        .flex_shrink_0()
                        .text_size(px(11.5))
                        .px_2()
                        .pt(px(12.))
                        .pb(px(5.)),
                )
            }
            let on = m.id == active;
            let (id, star) = (m.id.clone(), m.favorite);
            let group = SharedString::from(format!("model-row-{i}"));
            // The provider only matters when the same model comes from two accounts.
            let twice = names.iter().filter(|n| **n == m.name).count() > 1;
            let note = if twice {
                m.provider.clone()
            } else {
                String::new()
            };
            let hint = format!("{} · {}", m.name, m.provider);
            list = list.child(
                row()
                    .id(("model", i))
                    .group(group.clone())
                    .cursor_pointer()
                    .flex_shrink_0()
                    .h(px(ROW))
                    .px_2()
                    .gap_2()
                    .rounded(px(8.))
                    .when(on, |d| d.bg(rgba(0xffffff12)))
                    .when(i == chosen && !p.efforts && !on, |d| d.bg(rgba(0xffffff09)))
                    .hover(|d| d.bg(rgba(0xffffff0e)))
                    .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(hint.clone())).into())
                    .child(m.mark.small(16.))
                    .child(div().min_w_0().truncate().text_size(px(13.5)).child(m.name))
                    .when(on, |d| d.child(ui::glyph("check", 14., DIM)))
                    .child(div().flex_1())
                    .when(!note.is_empty(), |d| {
                        d.child(label(note).text_size(px(11.5)).whitespace_nowrap())
                    })
                    .child(
                        row()
                            .id(("star", i))
                            .size(px(22.))
                            .justify_center()
                            .flex_shrink_0()
                            .rounded_md()
                            .when(!star, |d| {
                                d.opacity(0.).group_hover(group, |d| d.opacity(0.75))
                            })
                            .child(ui::glyph(
                                if star { "star-fill" } else { "star" },
                                14.,
                                if star { 0xf2b544 } else { DIM },
                            ))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                toggle_favorite(&id);
                                cx.notify()
                            })),
                    )
                    .when(i < 9, |d| d.child(ui::keycap(format!("⌘{}", i + 1))))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.take_model(i, cx);
                    })),
            )
        }
        col()
            .flex_1()
            .min_w_0()
            .child(
                row()
                    .mx(px(11.))
                    .mb(px(9.))
                    .h(px(42.))
                    .gap_1()
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(rgb(ICE))
                    .child(ui::glyph("search", 15., DIM))
                    .child(div().flex_1().min_w_0().child(p.query.clone())),
            )
            .child(list)
    }
    fn effort_list(&self, p: &Panel, c: &Chat, compact: bool, cx: &mut Context<Self>) -> Div {
        let (levels, _) = self.efforts();
        let wanted = c.wishes.iter().find(|(k, _)| k == "thought_level");
        let now = wanted.map_or_else(|| c.value("thought_level"), |(_, v)| v.as_str());
        let name = name(&c.config);
        let width = if compact { 158. } else { 190. };
        let mut list = col()
            .id("effort-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(6.));
        if levels.is_empty() {
            let text = if c.config.is_null() {
                "Connexion à l’agent…"
            } else {
                "Ce modèle règle son effort lui-même."
            };
            list = list.child(label(text).p_2().line_height(px(18.)));
        }
        let chat = p.chat;
        for (i, level) in levels.into_iter().enumerate() {
            let on = level == now;
            list = list.child(
                row()
                    .id(("effort", i))
                    .h(px(34.))
                    .px(px(10.))
                    .flex_shrink_0()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(0xffffff0e)))
                    .when(on && p.efforts, |d| d.bg(rgba(0xffffff12)))
                    .text_size(px(13.5))
                    .child(picker::effort(&level).to_owned())
                    .child(div().flex_1())
                    .when(on, |d| d.child(ui::glyph("check", 14., SOFT)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.set_choice(chat, "thought_level", &level, cx)
                    })),
            )
        }
        col()
            .w(px(width))
            .flex_shrink_0()
            .border_l_1()
            .border_color(rgba(0xffffff12))
            .child(
                row()
                    .h(px(42.))
                    .mx(px(10.))
                    .flex_shrink_0()
                    .justify_between()
                    .gap_2()
                    .border_b_1()
                    .border_color(rgba(0xffffff12))
                    .child(label("Réflexion").text_size(px(13.)))
                    .child(
                        label(chrome::caption(name, width - 92., 13., cx))
                            .text_size(px(13.))
                            .whitespace_nowrap(),
                    ),
            )
            .child(list)
    }
    /// Facts given by the CLI about the active model.
    fn model_footer(&self, c: &Chat) -> Div {
        let mut facts = vec![];
        if let Some(v) = current(&c.config) {
            let m = &v["_meta"]["unharnessed"]["model"];
            if let Some(p) = m["provider"].as_str() {
                facts.push(p.to_owned())
            }
            if let Some(n) = m["contextWindow"].as_u64() {
                facts.push(match n {
                    1_000_000.. => format!("contexte {:.0} M", n as f64 / 1e6),
                    _ => format!("contexte {} k", n / 1000),
                })
            }
        }
        row()
            .h(px(38.))
            .px(px(12.))
            .gap(px(5.))
            .border_t_1()
            .border_color(rgba(0xffffff12))
            .child(label(facts.join("  ·  ")).text_size(px(11.5)))
            .child(div().flex_1())
            .child(ui::keycap("Tab"))
            .child(label("Effort").text_size(px(11.5)).mr_1())
            .child(ui::keycap("↵"))
            .child(label("Choisir").text_size(px(11.5)))
    }
    #[cfg(debug_assertions)]
    pub fn demo_models(&mut self, arg: &str, w: &mut Window, cx: &mut Context<Self>) {
        match arg {
            "open" => self.open_models("", w, cx),
            "star" => {
                if let Some(m) = self.found(cx).into_iter().nth(2) {
                    toggle_favorite(&m.id)
                }
            }
            "favorites" => self.show_shelf(Shelf::Starred, w, cx),
            _ => {
                if let Some(b) = families(&all()).into_iter().find(|b| b.0 == arg) {
                    self.show_shelf(Shelf::Family(b.0), w, cx)
                } else if let Ok(i) = arg.parse() {
                    self.take_model(i, cx);
                } else if let Some((key, value)) = arg.split_once(' ') {
                    self.set_choice(self.index, key, value, cx)
                }
            }
        }
    }
}
const SOFT: u32 = look::SOFT;
#[cfg(test)]
mod tests {
    use super::{matches, pick, search, sorted, version};
    use serde_json::{Value, json};
    fn catalog() -> Vec<Value> {
        let row = |p: &str, id: &str, name: &str| json!({"value":json!([p, id]).to_string(),"name":format!("{name} ({p})")});
        vec![
            row("anthropic", "claude-fable-5-2", "Claude Fable 5.2"),
            row("anthropic", "claude-opus-4-5", "Claude Opus 4.5 (latest)"),
            row("anthropic", "claude-opus-4-5-20251101", "Claude Opus 4.5"),
            row("anthropic", "claude-opus-5-5", "Claude Opus 5.5"),
            row("openai-codex", "gpt-5.1-codex-max", "GPT-5.1 Codex Max"),
            row("openai-codex", "gpt-6-luna", "GPT-6 Luna"),
            row("openai-codex", "gpt-6.3-astra", "GPT-6.3 Astra"),
            row("xai", "grok-4.20", "Grok 4.20 (Reasoning)"),
            row("xai", "grok-4.7", "Grok 4.7"),
            row(
                "google-antigravity",
                "gemini-3.8-flash-low",
                "Gemini 3.8 Flash",
            ),
            row("anthropic", "claude-opus-5-6", "Claude Opus 5.6"),
        ]
    }
    #[test]
    fn families_then_recent_models_then_versions() {
        let names: Vec<_> = sorted(&catalog(), &[])
            .into_iter()
            .map(|m| (m.name, m.recent))
            .collect();
        let expected = [
            ("Claude Opus 5.6", true),
            ("Claude Fable 5.2", true),
            ("Claude Opus 5.5", false),
            ("Claude Opus 4.5", false),
            ("GPT-6.3 Astra", true),
            ("GPT-6 Luna", true),
            ("GPT-5.1 Codex Max", false),
            ("Gemini 3.8 Flash", true),
            ("Grok 4.7", true),
            ("Grok 4.20 (Reasoning)", false),
        ];
        assert_eq!(names, expected.map(|(n, r)| (n.to_owned(), r)));
    }
    #[test]
    fn a_role_follows_the_newest_model_of_its_family() {
        let list = sorted(&catalog(), &[]);
        assert_eq!(
            pick(&list, "latest:claude").unwrap().name,
            "Claude Opus 5.6"
        );
        assert_eq!(pick(&list, "latest:openai").unwrap().name, "GPT-6.3 Astra");
        assert!(pick(&list, "latest:mistral").is_none() && pick(&list, "").is_none());
        assert!(matches(&list[0], &search::fold("OPUS anthropic")));
        assert_eq!(version("Grok 4.20 (Reasoning)"), ("grok".into(), 4.2));
    }
}
