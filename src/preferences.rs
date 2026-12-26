//! ACP configuration, separate from prompt/queue and workspace persistence.
pub mod accounts;
mod custom;
mod view;
use super::*;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::mpsc::{Sender, TryRecvError},
    time::Instant,
};
const GET: &str = "settings/get";
const SET: &str = "settings/set";
const PROVIDERS: &str = "providers/list";
const LOGIN: &str = "providers/login";
const KEY: &str = "providers/set_api_key";
const LOGOUT: &str = "providers/logout";
const ANSWER: &str = "providers/login_answer";
const OPEN: &str = "providers/login_open";
const RELOAD: &str = "providers/reload";
const MCP: &str = "mcp/list";
const TOKEN: &str = "mcp/set_token";
const UNLINK: &str = "mcp/logout";
const SKILLS: &str = "skills/list";
const ENABLE: &str = "skills/set";
const CREATE: &str = "skills/create";
/// Pages stored by this app: nothing to ask the CLI.
const LOCAL: &str = "";
const DISCONNECTED: &str = "CLI indisponible · ferme les réglages et réessaie.";
const FAILED: &str = "Opération refusée ou non prise en charge par le CLI.";
const FLAGS: [(&str, &str, &str); 6] = [
    (
        "compaction.enabled",
        "Compacter le contexte",
        "Résumer les messages anciens quand le contexte se remplit.",
    ),
    (
        "retry.enabled",
        "Réessayer après une erreur",
        "Relancer les requêtes en cas d’erreur temporaire.",
    ),
    (
        "retry.failover.enabled",
        "Fournisseur de secours",
        "Permettre au CLI de basculer si le fournisseur échoue.",
    ),
    (
        "retry.provider.waitForUsage.pauseUntilReset",
        "Attendre le retour du quota",
        "Suspendre les requêtes jusqu’au renouvellement du quota.",
    ),
    (
        "images.autoResize",
        "Redimensionner les images",
        "Réduire les grandes images avant leur envoi.",
    ),
    (
        "images.blockImages",
        "Bloquer les images",
        "Ne pas transmettre d’images au modèle.",
    ),
];
const COUNTS: [(&str, &str, u64, u64); 4] = [
    (
        "compaction.reserveTokens",
        "Réserve de tokens",
        1024,
        2000000,
    ),
    (
        "compaction.keepRecentTokens",
        "Tokens récents conservés",
        1000,
        2000000,
    ),
    ("retry.maxRetries", "Nombre de tentatives", 1, 100),
    ("retry.baseDelayMs", "Délai initial (ms)", 250, 3600000),
];
fn strv(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().into()
}
fn rows<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn clean_result(method: &str, r: &Value) -> Result<Value, &'static str> {
    if matches!(method, KEY | LOGIN | LOGOUT) && r["outcome"] != "done" {
        return Err(if r["outcome"] == "cancelled" {
            "Connexion annulée."
        } else {
            "Connexion ou modification non confirmée par le CLI."
        });
    }
    let mut out = json!({});
    match method {
        GET | SET => {
            for group in ["values", "defaults"] {
                if !r[group].is_object() {
                    return Err(FAILED);
                }
                for key in FLAGS
                    .iter()
                    .map(|x| x.0)
                    .chain(COUNTS.iter().map(|x| x.0))
                    .chain(["auxiliaryModel", "imageModel"])
                {
                    out[group][key] = r[group][key].clone()
                }
            }
            out["restart"] = r["restart"].clone();
        }
        SKILLS | ENABLE | CREATE => {
            if !r["skills"].is_array() {
                return Err(FAILED);
            }
            out = json!({"skills":r["skills"],"issues":rows(r,"problems").len(),"restart":r["restart"]});
        }
        PROVIDERS | KEY | LOGIN | LOGOUT | RELOAD => {
            let mut items = r["providers"].as_array().ok_or(FAILED)?.clone();
            for p in &mut items {
                let local = p["local"].is_object();
                let count = rows(&p["local"], "models").len();
                *p = json!({"id":p["id"],"name":p["name"],"login":p["login"],"connected":p["connected"],"removable":p["removable"],"warning":p["warning"],"local":local,"models":count})
            }
            items.sort_by_key(|r| r["connected"] != true);
            out["providers"] = json!(items)
        }
        MCP | TOKEN | UNLINK => {
            let mut items = r["servers"].as_array().ok_or(FAILED)?.clone();
            for p in &mut items {
                *p = json!({"id":p["id"],"label":p["label"],"source":p["source"],"status":p["status"],"description":p["description"],"signIn":p["signIn"],"signedIn":p["signedIn"],"paste":p["token"].is_string()})
            }
            out["servers"] = json!(items)
        }
        ANSWER | OPEN => {}
        _ => return Err(FAILED),
    }
    Ok(out)
}
enum Reply {
    Update(Value),
    Done(Result<Value, &'static str>),
}
pub struct Call {
    method: &'static str,
    params: Value,
    tx: Sender<Reply>,
}
struct Waiting {
    method: &'static str,
    provider: String,
    tx: Sender<Reply>,
    since: Instant,
}
#[derive(Default)]
pub struct Router {
    serial: u64,
    waiting: HashMap<String, Waiting>,
}
impl Router {
    pub fn frame(&mut self, c: Call) -> Value {
        self.serial += 1;
        let id = format!("prefs:{}", self.serial);
        self.waiting
            .retain(|_, v| v.since.elapsed() < Duration::from_secs(660));
        if c.method == LOGIN {
            self.waiting.retain(|_, w| w.method != LOGIN)
        }
        self.waiting.insert(
            id.clone(),
            Waiting {
                method: c.method,
                provider: strv(&c.params, "providerId"),
                tx: c.tx,
                since: Instant::now(),
            },
        );
        json!({"id":id,"jsonrpc":"2.0","method":format!("_unharnessed/{}",c.method),"params":c.params})
    }
    pub fn route(&mut self, v: &Value) -> bool {
        if v["method"] == "_unharnessed/providers/login_update" && v["id"].is_null() {
            let p = &v["params"];
            if let Some(c) = self
                .waiting
                .values()
                .find(|c| c.method == LOGIN && p["providerId"] == c.provider)
            {
                let u = &p["update"];
                let _=c.tx.send(Reply::Update(json!({"kind":u["kind"],"promptId":u["promptId"],"teams":u["teams"],"optional":u["optional"],"instructions":u["instructions"],"message":u["message"]})));
            }
            return true;
        }
        let Some(id) = v["id"]
            .as_str()
            .filter(|s| s.starts_with("prefs:") && v["method"].is_null())
        else {
            return false;
        };
        if let Some(c) = self.waiting.remove(id) {
            let result = if v.get("error").is_some() {
                Err(FAILED)
            } else {
                clean_result(c.method, &v["result"])
            };
            let _ = c.tx.send(Reply::Done(result));
        }
        true
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    General,
    Providers,
    Models,
    Mcp,
    Skills,
    Agents,
    Look,
    Keys,
}
use Page::*;
impl Page {
    /// What people look for, beyond the title of the section.
    fn words(self) -> &'static str {
        match self {
            General => "compaction contexte budget tentatives reprise images limite",
            Providers => "claude gpt gemini grok cle api abonnement connexion",
            Models => "effort reflexion auxiliaire image",
            Mcp => "serveur outils connexion",
            Skills => "competences",
            Agents => "architecte codeur relecteur consignes",
            Look => "theme couleur accent fond texte taille largeur verre animation",
            Keys => "clavier touches",
        }
    }
    fn info(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            General => (
                "Général",
                "adjust",
                "Comportement du CLI pour tous les projets.",
                GET,
            ),
            Providers => (
                "Fournisseurs",
                "accounts",
                "Comptes, abonnements et clés gérés par le CLI.",
                PROVIDERS,
            ),
            Models => (
                "Modèles",
                "model7",
                "Le CLI mémorise aussi le modèle et l’effort pour les prochaines sessions.",
                GET,
            ),
            Mcp => (
                "Serveurs MCP",
                "mcp",
                "Connexions et catalogue du CLI · actifs au prochain démarrage.",
                MCP,
            ),
            Skills => (
                "Skills",
                "skill7",
                "Les changements s’appliquent au lancement d’un nouvel agent.",
                SKILLS,
            ),
            Agents => (
                "Rôles",
                "layers",
                "Des agents Unharnessed avec leur modèle et leurs consignes, appelés avec @.",
                LOCAL,
            ),
            Look => (
                "Apparence",
                "image",
                "Couleurs et confort de lecture. Les changements sont immédiats.",
                LOCAL,
            ),
            Keys => (
                "Raccourcis",
                "command-key",
                "Clique sur un raccourci, puis tape le nouveau. Échap annule.",
                LOCAL,
            ),
        }
    }
}
#[derive(Clone)]
struct Intent {
    method: &'static str,
    id: String,
    label: String,
    warning: String,
}
impl Intent {
    fn new(method: &'static str, id: String, label: String) -> Self {
        Self {
            method,
            id,
            label,
            warning: String::new(),
        }
    }
}
struct Request {
    method: &'static str,
    rx: Receiver<Reply>,
    start: Instant,
    timeout: Duration,
    restart: bool,
}
#[derive(Default)]
struct Login {
    url: bool,
    info: String,
    prompt: Option<Value>,
    cancelled: bool,
}
fn secret_request(op: &Intent, login: &Login, text: &str) -> Option<(&'static str, Value)> {
    let secret = text.trim();
    if secret.is_empty() || secret.len() > 16384 || secret.chars().any(char::is_control) {
        return None;
    }
    Some(match op.method {
        KEY => (KEY, json!({"providerId":op.id,"apiKey":secret})),
        TOKEN => (TOKEN, json!({"id":op.id,"token":secret})),
        LOGIN => {
            let p = login.prompt.as_ref()?;
            if p["kind"] != "prompt" {
                return None;
            }
            (
                ANSWER,
                json!({"promptId":p["promptId"].as_u64()?,"answer":{"kind":"text","value":secret}}),
            )
        }
        _ => return None,
    })
}
struct Form {
    title: Entity<editor::TextInput>,
    detail: Entity<editor::TextInput>,
}
pub struct Panel {
    /// The list of sections, before one is chosen.
    index: bool,
    page: Page,
    tx: Sender<Input>,
    control: Option<Agent>,
    source: Option<usize>,
    query: Entity<editor::TextInput>,
    scroll: ScrollHandle,
    request: Option<Request>,
    extra: Option<Receiver<Reply>>,
    data: Value,
    confirm: Option<Intent>,
    login: Option<Login>,
    note: Option<(&'static str, bool)>,
    form: Option<Form>,
    role: Option<custom::RoleForm>,
    recording: Option<&'static str>,
    message: Option<(String, bool)>,
    scope: usize,
    limit: usize,
    needs_reload: bool,
    /// Opened for one account: its sign-in page opens without another click.
    direct: bool,
    /// An account has just been connected here.
    linked: bool,
    model_pending: Option<(&'static str, String)>,
    focus: FocusHandle,
    previous: Option<FocusHandle>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        if self.login.is_some() {
            let _ = self.tx.send(Input::CancelLogin);
        }
    }
}
impl Panel {
    fn send(&self, method: &'static str, params: Value) -> Receiver<Reply> {
        let (tx, rx) = channel();
        let _ = self
            .tx
            .send(Input::Preferences(Call { method, params, tx }));
        rx
    }
    fn start(&mut self, method: &'static str, params: Value) {
        if self.request.is_some() {
            return;
        }
        let restart = matches!(method, ENABLE | CREATE | UNLINK | TOKEN)
            || method == SET && rows(&self.data, "restart").contains(&params["key"]);
        self.note = None;
        self.request = Some(Request {
            method,
            rx: self.send(method, params),
            start: Instant::now(),
            timeout: Duration::from_secs(if method == LOGIN { 600 } else { 40 }),
            restart,
        });
    }
    fn load(&mut self) {
        if self.editing() {
            return;
        }
        let method = self.page.info().3;
        if method == LOCAL {
            self.data = json!({});
            return;
        }
        self.data = Value::Null;
        self.start(method, json!({}))
    }
    pub fn editing(&self) -> bool {
        self.request
            .as_ref()
            .is_some_and(|r| !matches!(r.method, GET | PROVIDERS | MCP | SKILLS | RELOAD))
    }
    fn poll(&mut self) -> bool {
        if let Some(ctrl) = &self.control {
            while let Ok(ev) = ctrl.rx.try_recv() {
                if matches!(ev, Event::Error(_)) {
                    self.note = Some((DISCONNECTED, true));
                    self.request = None;
                    self.login = None;
                    self.confirm = None;
                    return true;
                }
            }
        }
        let mut dirty = false;
        if let Some(rx) = &self.extra {
            match rx.try_recv() {
                Ok(Reply::Done(Ok(_))) => {
                    self.extra = None;
                    self.note = None;
                    dirty = true
                }
                Err(TryRecvError::Empty) => {}
                _ => {
                    self.extra = None;
                    self.note = Some((FAILED, true));
                    dirty = true
                }
            }
        }
        let Some(r) = &self.request else { return dirty };
        let method = r.method;
        let restart = r.restart;
        let result = match r.rx.try_recv() {
            Ok(Reply::Update(u)) => {
                let mut open = false;
                if let Some(login) = &mut self.login {
                    match u["kind"].as_str() {
                        Some("url") => {
                            open = self.direct && !login.url;
                            login.url = true;
                            login.info = strv(&u, "instructions")
                        }
                        Some("team" | "prompt") if u["promptId"].is_u64() => login.prompt = Some(u),
                        Some("progress" | "waiting") if login.info.is_empty() => {
                            login.info = strv(&u, "message")
                        }
                        _ => {}
                    }
                }
                if open && self.extra.is_none() {
                    self.extra = Some(self.send(OPEN, json!({})))
                }
                return true;
            }
            Ok(Reply::Done(result)) => result,
            Err(TryRecvError::Disconnected) => Err(DISCONNECTED),
            Err(TryRecvError::Empty) => {
                if r.start.elapsed() < r.timeout {
                    return dirty;
                }
                if method == LOGIN {
                    let _ = self.tx.send(Input::CancelLogin);
                }
                Err("Délai dépassé · actualise avant de réessayer.")
            }
        };
        self.request = None;
        self.extra = None;
        self.login = None;
        self.confirm = None;
        match result {
            Err(msg) => {
                // Opened for one account: the list was never read.
                if self.data.is_null() && method == LOGIN {
                    self.load()
                }
                self.note = Some((msg, true))
            }
            Ok(data) => {
                if matches!(method, KEY | LOGIN | LOGOUT) {
                    quota::forget();
                    self.needs_reload = true
                }
                if self.page == Providers {
                    accounts::learn(&data);
                    self.linked |= matches!(method, KEY | LOGIN);
                }
                self.form = None;
                if method == LOGIN && self.page == Mcp {
                    self.load();
                    self.note = Some(("Connexion terminée · nouvel agent requis.", false));
                    return true;
                }
                self.data = data;
                if !matches!(method, GET | PROVIDERS | SKILLS | MCP | RELOAD) {
                    self.note = Some((
                        if restart {
                            "Enregistré · effectif au prochain démarrage de l’agent."
                        } else {
                            "Modification confirmée par le CLI."
                        },
                        false,
                    ))
                }
            }
        }
        true
    }
    fn abort(&mut self) {
        if let Some(login) = &mut self.login {
            if !login.cancelled {
                login.cancelled = true;
                let _ = self.tx.send(Input::CancelLogin);
                if let Some(r) = &mut self.request {
                    r.start = Instant::now();
                    r.timeout = Duration::from_secs(5)
                }
            }
        } else if !self.editing() {
            self.confirm = None;
            self.form = None;
            if self.data.is_null() {
                self.load()
            }
            self.note = None
        }
    }
    fn confirm(&mut self, cx: &mut App) {
        if self.extra.is_some()
            || self.login.as_ref().is_some_and(|l| l.cancelled)
            || (self.login.is_none() && self.request.is_some())
        {
            return;
        }
        let Some(op) = self.confirm.as_ref() else {
            return;
        };
        let id = op.id.clone();
        match op.method {
            LOGIN if self.login.is_none() => {
                self.login = Some(Login::default());
                self.start(LOGIN, json!({"providerId":id}))
            }
            LOGOUT => self.start(LOGOUT, json!({"providerId":id})),
            UNLINK => self.start(UNLINK, json!({"id":id})),
            LOGIN | KEY | TOKEN => {
                if op.method == LOGIN
                    && !self
                        .login
                        .as_ref()
                        .and_then(|l| l.prompt.as_ref())
                        .is_some_and(|v| v["kind"] == "prompt" && v["promptId"].is_u64())
                {
                    return;
                }
                let value = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .unwrap_or_default();
                let Some((method, params)) =
                    secret_request(op, self.login.as_ref().unwrap_or(&Login::default()), &value)
                else {
                    self.note = Some(("Copie une valeur non vide sur une seule ligne.", true));
                    return;
                };
                if method == ANSWER {
                    self.extra = Some(self.send(method, params));
                    self.login.as_mut().unwrap().prompt = None
                } else {
                    self.start(method, params)
                }
            }
            _ => {}
        }
    }
    fn to_index(&mut self, w: &mut Window, cx: &mut App) {
        if self.editing() {
            return;
        }
        self.switch(General, w, cx);
        self.index = true;
        w.focus(&self.query.focus_handle(cx));
    }
    fn switch(&mut self, page: Page, w: &mut Window, cx: &mut App) {
        if self.editing() {
            return;
        }
        self.index = false;
        self.request = None;
        self.confirm = None;
        self.form = None;
        self.role = None;
        self.recording = None;
        self.message = None;
        self.page = page;
        self.scope = 0;
        self.limit = 60;
        self.query.update(cx, |v, cx| v.clear(cx));
        w.focus(&self.focus);
        self.scroll = ScrollHandle::new();
        self.load()
    }
}
impl Desk {
    pub fn tour_providers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.tour.is_some() && self.settings.is_none() && self.cli.is_some() {
            self.toggle_settings(w, cx);
        }
    }
    /// From anywhere, the settings included.
    pub fn show_providers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_none() {
            self.toggle_settings(w, cx)
        }
        self.panel_mut().switch(Providers, w, cx);
        cx.notify()
    }
    pub fn toggle_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() {
            self.exit_settings(w, cx);
            return;
        }
        self.close_overlay(w, cx);
        self.recents_open = false;
        if let Some(c) = self.chats.get_mut(self.index) {
            c.dismiss(cx);
        }
        self.drag = None;
        let current = self.chats.get(self.index).filter(|c| {
            self.tour.is_none() && !c.dormant && c.status != "Déconnecté" && !c.browsing
        });
        let control = if current.is_none() {
            Some(Agent::control(
                sys::home().unwrap_or_else(std::env::temp_dir),
            ))
        } else {
            None
        };
        let tx = current
            .map(|c| c.agent.tx.clone())
            .unwrap_or_else(|| control.as_ref().unwrap().tx.clone());
        let query = editor::compact_field(cx, "Rechercher…", String::new(), false);
        cx.observe(&query, |s, _, cx| {
            if let Some(p) = &mut s.settings {
                p.limit = 60;
                p.scroll.set_offset(point(px(0.), px(0.)));
                cx.notify()
            }
        })
        .detach();
        let focus = cx.focus_handle();
        let previous = w.focused(cx);
        w.focus(&focus);
        let mut p = Panel {
            index: self.tour.is_none(),
            page: if self.tour.is_some() {
                Providers
            } else {
                General
            },
            source: current.map(|_| self.index),
            tx,
            control,
            query,
            focus,
            previous,
            scroll: ScrollHandle::new(),
            data: Value::Null,
            request: None,
            extra: None,
            note: None,
            confirm: None,
            login: None,
            form: None,
            role: None,
            recording: None,
            message: None,
            scope: 0,
            limit: 60,
            needs_reload: false,
            direct: false,
            linked: false,
            model_pending: None,
        };
        p.load();
        self.settings = Some(p);
        cx.notify()
    }
    fn exit_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.settings.as_mut() else {
            return;
        };
        if p.editing() {
            p.note = Some((
                "Opération en cours · attends la confirmation ou annule la connexion.",
                true,
            ));
            cx.notify();
            return;
        }
        let p = self.settings.take().unwrap();
        w.focus(p.previous.as_ref().unwrap_or(&self.focus));
        if p.linked {
            self.refresh_empty()
        }
        cx.notify()
    }
    pub fn settings_tick(&mut self) -> bool {
        let mut changed = false;
        if let Some(p) = &mut self.settings {
            changed = p.poll();
            if let Some((key, value)) = &p.model_pending {
                if let Some(c) = p.source.and_then(|i| self.chats.get(i)) {
                    if c.status != "Réglage…" {
                        let ok = c.config.as_array().is_some_and(|list| {
                            list.iter()
                                .any(|o| o["id"] == *key && o["currentValue"] == value.as_str())
                        });
                        if p.page == Models {
                            p.note = Some((
                                if ok {
                                    "Choix appliqué par le CLI."
                                } else {
                                    "Choix non confirmé · vérifie la connexion au fournisseur."
                                },
                                !ok,
                            ))
                        }
                        p.model_pending = None;
                        changed = true
                    }
                }
            }
            if std::mem::take(&mut p.needs_reload) {
                for (i, c) in self.chats.iter_mut().enumerate() {
                    if !c.dormant && Some(i) != p.source {
                        c.reload_auth = true
                    }
                }
            }
        }
        for c in &mut self.chats {
            if c.reload_auth && c.status == "Prêt" && !c.queue.automatic() {
                c.reload_auth = false;
                let _ = c.agent.tx.send(Input::Preferences(Call {
                    method: RELOAD,
                    params: json!({}),
                    tx: channel().0,
                }));
            }
        }
        changed
    }
    fn panel_mut(&mut self) -> &mut Panel {
        self.settings.as_mut().unwrap()
    }
}

fn valid_skill(name: &str, desc: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !desc.is_empty()
        && desc.chars().count() <= 1024
        && !desc.chars().any(char::is_control)
}
#[cfg(test)]
mod tests {
    use super::{
        ANSWER, Call, GET, Intent, KEY, LOGIN, Login, MCP, PROVIDERS, Reply, Router, SET, TOKEN,
        channel, clean_result, json, secret_request, valid_skill,
    };
    #[test]
    #[ignore]
    fn settings_can_be_queued_before_control_ready() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join(".fixture-agent/sessions")).unwrap();
        let a = crate::Agent::control(crate::sys::real(t.path()));
        let (tx, rx) = channel();
        a.tx.send(crate::Input::Preferences(Call {
            method: PROVIDERS,
            params: json!({}),
            tx,
        }))
        .unwrap();
        let wait = std::time::Duration::from_secs(12);
        assert!(
            matches!(a.rx.recv_timeout(wait),Ok(crate::Event::Ready(_,id,None)) if id.is_empty())
        );
        assert!(
            matches!(rx.recv_timeout(wait),Ok(Reply::Done(Ok(v))) if v["providers"].is_array())
        );
    }
    #[test]
    fn no_secret_settings_in_panel() {
        let data=clean_result(GET,&json!({"values":{"retry.enabled":false,"mcpServers":{"db":{"token":"SECRET"}},"modelInstructions":["SECRET"]},"defaults":{"retry.enabled":true}})).unwrap();
        assert_eq!(data["values"]["retry.enabled"], false);
        assert!(!data.to_string().contains("SECRET"));
        let providers = clean_result(
            PROVIDERS,
            &json!({"providers":[{"id":"p","local":{"baseUrl":"SECRET"},"note":"SECRET"}]}),
        )
        .unwrap();
        assert!(!providers.to_string().contains("SECRET"));
        let mcp = clean_result(MCP, &json!({"servers":[{"id":"p","token":"SECRET"}]})).unwrap();
        assert_eq!(mcp["servers"][0]["paste"], true);
        assert!(!mcp.to_string().contains("SECRET"));
    }
    #[test]
    fn route_only_own_responses() {
        let mut r = Router::default();
        let (tx, a) = channel();
        let first = r.frame(Call {
            method: GET,
            params: json!({}),
            tx,
        });
        let (tx, b) = channel();
        let second = r.frame(Call {
            method: SET,
            params: json!({}),
            tx,
        });
        assert!(!r.route(&json!({"id":2,"result":{}})));
        assert!(r.route(&json!({"id":second["id"],"error":{"message":"SECRET"}})));
        assert!(matches!(b.try_recv(),Ok(Reply::Done(Err(s))) if !s.contains("SECRET")));
        assert!(a.try_recv().is_err());
        assert!(r.route(&json!({"id":first["id"],"result":{"values":{},"defaults":{}}})));
        assert!(matches!(a.try_recv(), Ok(Reply::Done(Ok(_)))));
    }
    #[test]
    fn cancelled_login_never_succeeds() {
        let mut r = Router::default();
        let (tx, rx) = channel();
        let frame = r.frame(Call {
            method: LOGIN,
            params: json!({"providerId":"demo"}),
            tx,
        });
        let mut u = json!({"method":"_unharnessed/providers/login_update","params":{"providerId":"other","update":{"kind":"url","url":"SECRET"}}});
        r.route(&u);
        assert!(rx.try_recv().is_err());
        u["params"]["providerId"] = json!("demo");
        r.route(&u);
        assert!(matches!(rx.try_recv(),Ok(Reply::Update(v))if !v.to_string().contains("SECRET")));
        r.route(&json!({"id":frame["id"],"result":{"outcome":"cancelled","providers":[]}}));
        assert!(matches!(rx.try_recv(), Ok(Reply::Done(Err(_)))));
    }
    #[test]
    fn separate_key_token_and_prompt() {
        let mut op = Intent::new(KEY, "a".into(), "A".into());
        let mut login = Login::default();
        assert!(secret_request(&op, &login, "  ").is_none());
        assert!(secret_request(&op, &login, "a\nb").is_none());
        assert_eq!(
            secret_request(&op, &login, " test\n").unwrap().1,
            json!({"providerId":"a","apiKey":"test"})
        );
        op.method = TOKEN;
        assert_eq!(
            secret_request(&op, &login, "test").unwrap().1,
            json!({"id":"a","token":"test"})
        );
        op.method = LOGIN;
        assert!(secret_request(&op, &login, "test").is_none());
        login.prompt = Some(json!({"kind":"prompt","promptId":9}));
        let (method, params) = secret_request(&op, &login, "test").unwrap();
        assert_eq!(method, ANSWER);
        assert_eq!(params["promptId"], 9);
    }
    #[test]
    fn skill_names() {
        for s in ["-hello", "a--b", "a/../b", "x-", "AB", ""] {
            assert!(!valid_skill(s, "test"))
        }
        assert!(valid_skill("revue-1", "Vérifie le code."));
    }
}
