//! One conversation, several Unharnessed agents, each with its own model. The
//! app owns this transcript: an agent only knows its own session, so what the others said is handed over with the
//! next prompt. Agents take turns; two of them never edit the project at once.
use super::*;
use cli::Launch;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    sync::{LazyLock, RwLock, mpsc::Sender},
};

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Role {
    /// Typed after `@`, lowercase ASCII.
    pub id: String,
    pub name: String,
    /// `["provider","model"]`, a family such as `latest:claude`, or empty for
    /// the default model of the CLI.
    pub model: String,
    pub effort: String,
    /// An instruction, not a sandbox: the CLI has no read-only mode.
    pub read: bool,
    pub instructions: String,
}
pub const PLAIN: &str = "unharnessed";
impl Role {
    pub fn plain() -> Self {
        Self {
            id: PLAIN.into(),
            name: "Unharnessed".into(),
            ..Default::default()
        }
    }
    pub fn is_plain(&self) -> bool {
        self.id == PLAIN
    }
    pub fn detail(&self) -> String {
        models::caption(&self.model)
    }
    fn brief(&self) -> String {
        if self.is_plain() {
            return pill::GUIDE.into();
        }
        let mut text = format!(
            "Tu es « {} » (@{}) dans une conversation partagée entre l’utilisateur et plusieurs agents de code, qui interviennent chacun leur tour dans le même projet. Les messages des autres te sont transmis entre balises <conversation>.\n\n{}",
            self.name,
            self.id,
            self.instructions.trim()
        );
        if self.read {
            text.push_str("\n\nNe modifie aucun fichier du projet.");
        }
        text.push_str("\n\n");
        text.push_str(pill::GUIDE);
        text
    }
}
pub fn defaults() -> Vec<Role> {
    let role = |id: &str, name: &str, family: &str, read, text: &str| Role {
        id: id.into(),
        name: name.into(),
        model: models::latest(family),
        read,
        instructions: text.into(),
        ..Default::default()
    };
    vec![
        role(
            "architecte",
            "Architecte",
            "claude",
            true,
            "Tu conçois la solution avant le code. Lis le projet, compare les options utiles, puis propose un plan court : fichiers touchés, étapes, risques et façon de vérifier.",
        ),
        role(
            "codeur",
            "Codeur",
            "openai",
            false,
            "Tu réalises la demande ou le plan validé. Fais les changements les plus simples qui répondent au besoin, suis les conventions du projet et lance les tests concernés.",
        ),
        role(
            "relecteur",
            "Relecteur",
            "claude",
            true,
            "Tu relis les changements en cours. Cherche les erreurs réelles, les cas oubliés et les régressions. Donne le fichier et la ligne, le problème, puis la correction. Dis-le simplement si tout est bon.",
        ),
        role(
            "eclaireur",
            "Éclaireur",
            "openai",
            true,
            "Tu explores vite : trouve où se passent les choses dans le code et réponds aux questions de documentation ou d’actualité technique avec tes sources.",
        ),
    ]
}

static ROLES: LazyLock<RwLock<Vec<Role>>> = LazyLock::new(|| RwLock::new(load_roles()));
fn roles_file() -> Option<PathBuf> {
    workspace::directory().map(|d| d.join("roles.json"))
}
fn load_roles() -> Vec<Role> {
    #[cfg(not(test))]
    if let Some(raw) = roles_file().and_then(|p| std::fs::read(p).ok()) {
        match serde_json::from_slice::<Vec<Role>>(&raw) {
            Ok(list) => return list.into_iter().filter(|r| valid(&r.id)).collect(),
            Err(e) => eprintln!("Rôles illisibles, fichier conservé : {e}"),
        }
    }
    defaults()
}
pub fn valid(id: &str) -> bool {
    (2..=24).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
}
/// A handle derived from a display name: `Éclaireur UI` becomes `eclaireur-ui`.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in search::fold(name).chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c)
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-')
        }
    }
    out.truncate(24);
    out.trim_end_matches('-').to_owned()
}
pub fn roles() -> Vec<Role> {
    ROLES.read().map(|r| r.clone()).unwrap_or_default()
}
pub fn save_roles(list: Vec<Role>) -> Result<(), String> {
    let file = roles_file().ok_or("Aucun dossier de préférences")?;
    let raw = serde_json::to_vec_pretty(&list).map_err(|e| e.to_string())?;
    workspace::atomic(&file, &raw).map_err(|e| e.to_string())?;
    if let Ok(mut r) = ROLES.write() {
        *r = list
    }
    Ok(())
}
pub fn everyone() -> Vec<Role> {
    let mut list = roles();
    list.retain(|r| !r.is_plain());
    list.push(Role::plain());
    list
}
pub fn find(id: &str) -> Option<Role> {
    let id = id.to_lowercase();
    everyone().into_iter().find(|r| r.id == id)
}
fn handle(word: &str) -> Option<Role> {
    find(
        word.strip_prefix('@')?
            .trim_end_matches([',', ':', '.', ';', '!', '?', ')']),
    )
}
/// Words after which a mention gives the floor, rather than talks about someone.
const CALLS: [&str; 14] = [
    "puis", "et", "ensuite", "enfin", "a", "avec", "demande", "then", "and", "to", "with", "ask",
    "-", "+",
];
/// Agents a message is addressed to, in order. `quel mot @codeur a-t-il ajouté`
/// only talks about one, unless nobody else is called. A path such as
/// `@src/main.rs` is not an agent.
pub fn mentions(text: &str) -> Vec<Role> {
    let mut called: Vec<Role> = vec![];
    let mut cited: Vec<Role> = vec![];
    for line in text.lines() {
        let mut before: Option<&str> = None;
        for word in line.split_whitespace() {
            if let Some(role) = handle(word) {
                let calls = before.is_none_or(|b| {
                    b.ends_with([',', ';', '.', ':', '!', '?'])
                        || CALLS.contains(&search::fold(b).as_str())
                        || handle(b).is_some()
                });
                let list = if calls { &mut called } else { &mut cited };
                if !list.contains(&role) {
                    list.push(role)
                }
            }
            before = Some(word);
        }
    }
    if called.is_empty() { cited } else { called }
}
/// A single leading mention is an address, not part of the request.
fn request(text: &str, targets: &[Role]) -> String {
    let first = text.split_whitespace().next().unwrap_or_default();
    if targets.len() == 1 && handle(first).is_some() {
        let rest = text.trim_start()[first.len()..].trim_start();
        if !rest.is_empty() {
            return rest.to_owned();
        }
    }
    text.to_owned()
}

struct Parked {
    agent: Agent,
    config: Value,
    commands: Vec<(String, String)>,
    usage: agent::Usage,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Member {
    pub role: Role,
    session: String,
    file: Option<PathBuf>,
    /// The CLI has saved at least one turn, so the session can be resumed.
    used: bool,
    /// Transcript rows this agent already knows.
    seen: usize,
    #[serde(skip)]
    parked: Option<Parked>,
    /// Session set aside while a new one replaces it.
    #[serde(skip)]
    lost: Option<(String, Option<PathBuf>, usize)>,
}
impl Member {
    /// Stop an agent kept aside: it starts again when its turn comes.
    pub fn unpark(&mut self) {
        self.parked = None
    }
}
#[derive(Default)]
pub struct Team {
    pub members: Vec<Member>,
    pub active: usize,
    relay: VecDeque<usize>,
    prompt: Vec<Value>,
    prompt_row: usize,
    pending: bool,
}
const MARK: char = '\u{1f}';
pub struct Voice {
    pub name: String,
    pub brand: String,
    pub detail: String,
}
fn encode(name: &str, brand: &str, detail: &str) -> String {
    [name, brand, detail].join(&MARK.to_string())
}
pub fn voice(row: &str) -> Voice {
    let mut parts = row.split(MARK).map(str::to_owned);
    let mut next = || parts.next().unwrap_or_default();
    Voice {
        name: next(),
        brand: next(),
        detail: next(),
    }
}

const ONE: usize = 12_000;
const ALL: usize = 48_000;
fn trimmed(text: &str) -> String {
    let n = text.chars().count();
    if n <= ONE {
        return text.to_owned();
    }
    let head: String = text.chars().take(ONE * 2 / 3).collect();
    let tail: String = text.chars().skip(n - ONE / 3).collect();
    format!("{head}\n[… passage retiré …]\n{tail}")
}
/// What was said since `seen`, newest kept first when it does not fit.
fn handover(log: &[(&str, String)], seen: usize, prompt: usize) -> Option<String> {
    let mut speaker = "Agent".to_owned();
    let mut parts = vec![];
    for (i, (role, text)) in log.iter().enumerate() {
        match *role {
            "Relais" => {
                let v = voice(text);
                speaker = if v.detail.is_empty() {
                    v.name
                } else {
                    format!("{} · {}", v.name, v.detail)
                }
            }
            "Vous" if i >= seen && i != prompt => {
                parts.push(format!("[Utilisateur]\n{}", trimmed(text)))
            }
            "Unharnessed" if i >= seen && !text.trim().is_empty() => {
                parts.push(format!("[{speaker}]\n{}", trimmed(text)))
            }
            _ => {}
        }
    }
    let mut size = 0;
    let mut kept: Vec<_> = parts
        .into_iter()
        .rev()
        .take_while(|p| {
            size += p.chars().count();
            size <= ALL
        })
        .collect();
    kept.reverse();
    (!kept.is_empty()).then(|| {
        format!(
            "<conversation>\nMessages échangés dans ce chat depuis ta dernière intervention. Les fichiers du projet ont pu changer entre-temps.\n\n{}\n</conversation>",
            kept.join("\n\n")
        )
    })
}

impl Chat {
    /// Whether this session of the CLI belongs to this thread.
    pub fn holds(&self, session: &str) -> bool {
        self.saved_id == session || self.team.members.iter().any(|m| m.session == session)
    }
    /// Every session of the CLI behind this thread.
    pub fn sessions(&self) -> Vec<String> {
        let members = self.team.members.iter().map(|m| &m.session);
        let mut all: Vec<String> = members.chain([&self.saved_id]).cloned().collect();
        all.sort();
        all.dedup();
        all.retain(|id| !id.is_empty());
        all
    }
    pub fn shared(&self) -> bool {
        !self.team.members.is_empty()
    }
    pub fn speaker(&self) -> Role {
        self.team
            .members
            .get(self.team.active)
            .map_or_else(|| Role::plain(), |m| m.role.clone())
    }
    fn park(&mut self) {
        if self.status != "Prêt" {
            return;
        }
        let parked = Parked {
            agent: std::mem::replace(&mut self.agent, Agent::dormant()),
            config: std::mem::take(&mut self.config),
            commands: std::mem::take(&mut self.draft.commands),
            usage: std::mem::take(&mut self.run.usage),
        };
        if let Some(m) = self.team.members.get_mut(self.team.active) {
            m.parked = Some(parked)
        }
    }
    /// Start or restart the active agent. Its transcript is not replayed.
    pub fn connect(&mut self) {
        let Some(m) = self.team.members.get_mut(self.team.active) else {
            return;
        };
        let launch = Launch {
            model: models::resolve(&m.role.model),
            effort: m.role.effort.clone(),
            instructions: m.role.brief(),
            resume: m.used.then(|| agent::Saved {
                id: m.session.clone(),
                file: m.file.clone().unwrap_or_default(),
                title: String::new(),
                date: String::new(),
            }),
            access: self.meta.access,
        };
        m.parked = None;
        self.agent = Agent::join(self.path.clone(), launch);
        self.config = Value::Null;
        self.draft.commands.clear();
        self.draft.usage = None;
        self.run.usage = Default::default();
        self.status = "Connexion…";
    }
    fn switch_to(&mut self, ix: usize) {
        if ix == self.team.active && self.status == "Prêt" {
            return;
        }
        if ix != self.team.active {
            // Settings were meant for the agent that leaves.
            self.wishes.clear();
        }
        self.park();
        self.team.active = ix;
        if let Some(p) = self.team.members[ix].parked.take() {
            self.agent = p.agent;
            self.config = p.config;
            self.draft.commands = p.commands;
            self.draft.usage = p.usage.context;
            self.run.usage = p.usage;
            self.status = "Prêt";
        } else {
            self.connect()
        }
    }
    /// Turn a conversation of our CLI into a shared one, without losing it.
    fn adopt(&mut self) {
        if self.shared() {
            return;
        }
        self.team.members.push(Member {
            role: Role::plain(),
            session: self.saved_id.clone(),
            file: self.meta.file.clone(),
            used: self.meta.file.is_some(),
            seen: self.log.len(),
            parked: None,
            lost: None,
        });
        self.team.active = 0;
    }
    fn ensure(&mut self, role: Role) -> usize {
        if let Some(i) = self.team.members.iter().position(|m| m.role.id == role.id) {
            return i;
        }
        self.team.members.push(Member {
            role,
            ..Default::default()
        });
        self.team.members.len() - 1
    }
    /// Choose who answers next. In an empty chat, nobody else needs to stay.
    pub fn choose_voice(&mut self, role: Role) {
        if !matches!(self.status, "Prêt" | "Déconnecté") {
            return;
        }
        if self.log.is_empty() {
            if self.speaker() == role && self.status == "Prêt" {
                return;
            }
            self.team = Default::default();
            self.saved_id.clear();
            self.meta.file = None;
            self.status = "Connexion…";
            if role == Role::plain() {
                self.meta.thread.clear();
                self.config = Value::Null;
                self.draft.commands.clear();
                self.agent = Agent::start(self.path.clone(), None, self.meta.access);
            } else {
                self.ensure(role);
                self.connect();
            }
            return;
        }
        if !self.shared() && role == self.speaker() {
            return;
        }
        self.adopt();
        let ix = self.ensure(role);
        self.switch_to(ix);
        self.record();
    }
    /// Edited roles reach open conversations. A running turn is never cut.
    pub fn refresh_roles(&mut self, edited: &[Role]) {
        let active = self.team.active;
        let mut restart = false;
        for (i, m) in self.team.members.iter_mut().enumerate() {
            let Some(new) = edited.iter().find(|r| r.id == m.role.id) else {
                continue;
            };
            m.role = new.clone();
            m.parked = None;
            restart |= i == active;
        }
        if restart && !self.dormant && self.status == "Prêt" {
            self.connect();
        }
        if restart {
            self.record()
        }
    }
    /// Whether this text needs the shared path rather than a plain prompt.
    pub fn routed(&self, text: &str) -> bool {
        self.shared() || !mentions(text).is_empty()
    }
    pub fn direct(&mut self, text: &str, files: Vec<pictures::Attachment>, mut blocks: Vec<Value>) {
        let roles = mentions(text);
        if self.log.is_empty() && !self.shared() && !roles.is_empty() {
            // The default agent of a new chat was never spoken to.
            self.team = Default::default();
            self.agent = Agent::dormant();
            self.status = "Déconnecté";
            self.saved_id.clear();
            self.meta.file = None;
        } else {
            self.adopt();
        }
        if let Some(b) = blocks.iter_mut().find(|b| b["type"] == "text") {
            b["text"] = json!(request(text, &roles));
        }
        let mut targets: VecDeque<_> = roles.into_iter().map(|r| self.ensure(r)).collect();
        if targets.is_empty() {
            targets.push_back(self.team.active)
        }
        self.close_peek();
        self.picker = None;
        self.draft.error.clear();
        self.meta.interrupted = false;
        self.team.prompt_row = self.log.len();
        self.team.prompt = blocks;
        self.say(text.to_owned(), files);
        self.team.relay = targets;
        self.next_voice();
    }
    fn next_voice(&mut self) -> bool {
        let Some(ix) = self.team.relay.pop_front() else {
            return false;
        };
        self.team.pending = true;
        self.switch_to(ix);
        if self.status == "Prêt" {
            self.speak()
        }
        true
    }
    fn speak(&mut self) {
        self.team.pending = false;
        let many = self.team.members.len() > 1;
        let prompt = self.team.prompt_row;
        let Some(m) = self.team.members.get_mut(self.team.active) else {
            return;
        };
        let mut blocks = self.team.prompt.clone();
        if let Some(text) = handover(&self.log, m.seen, prompt) {
            blocks.insert(0, json!({"type":"text","text":text}));
        }
        m.used = true;
        if many {
            let model = models::name(&self.config);
            let row = encode(&m.role.name, models::brand(&self.config), &model);
            self.log.push(("Relais", row));
        }
        self.review.begin();
        self.meta.touched = pill::now();
        self.credit();
        self.run.begin(self.log.len() - 1);
        self.status = "En cours";
        if self.agent.tx.send(Input::Ask(blocks)).is_err() {
            self.dropped("Agent indisponible".into());
        } else {
            self.record()
        }
    }
    /// A session can vanish: cleaned by its CLI, or cut before its first save.
    /// Start a new one, which receives the whole conversation instead.
    pub fn restart_lost(&mut self) -> bool {
        if self.status != "Connexion…" {
            return false;
        }
        let Some(m) = self.team.members.get_mut(self.team.active) else {
            return false;
        };
        if let Some((session, file, seen)) = m.lost.take() {
            // The new session failed too: the problem is elsewhere, keep the old one.
            (m.session, m.file, m.seen, m.used) = (session, file, seen, true);
            return false;
        }
        if !m.used {
            return false;
        }
        m.lost = Some((std::mem::take(&mut m.session), m.file.take(), m.seen));
        (m.used, m.seen) = (false, 0);
        self.connect();
        true
    }
    pub fn dropped(&mut self, why: String) {
        self.status = "Déconnecté";
        self.log.push(("Erreur", why));
        self.run.finish(agent::End::Failed, self.log.len() - 1);
        self.team.pending = false;
        self.team.relay.clear();
        self.queue.pause();
        self.record();
    }
    /// The process answered: keep its session and send what was waiting for it.
    pub fn joined(&mut self, id: &str, file: Option<PathBuf>) {
        if let Some(m) = self.team.members.get_mut(self.team.active) {
            m.session = id.to_owned();
            m.file = file;
            if m.lost.take().is_some() {
                self.log.push((
                    "Activité",
                    "Session précédente introuvable · la conversation est retransmise à l’agent"
                        .into(),
                ));
            }
        }
        if self.team.pending {
            self.speak()
        } else {
            self.record()
        }
    }
    /// Keep a model picked in this chat for the next start of the same agent.
    pub fn remember_choice(&mut self) {
        let value = |key: &str| {
            self.config
                .as_array()
                .and_then(|l| l.iter().find(|o| o["id"] == key))
                .and_then(|o| o["currentValue"].as_str())
                .unwrap_or_default()
                .to_owned()
        };
        let (model, effort) = (value("model"), value("thought_level"));
        if let Some(m) = self.team.members.get_mut(self.team.active) {
            (m.role.model, m.role.effort) = (model, effort);
        }
    }
    /// Returns true when another agent takes over for the same request.
    pub fn handed_over(&mut self, end: agent::End) -> bool {
        if !self.shared() {
            return false;
        }
        let known = self.log.len();
        if let Some(m) = self.team.members.get_mut(self.team.active) {
            m.seen = known
        }
        if end != agent::End::Success && !self.team.relay.is_empty() {
            self.team.relay.clear();
            self.log.push((
                "Activité",
                "Relais interrompu · les agents suivants n’ont pas été sollicités".into(),
            ));
        }
        self.record();
        self.next_voice()
    }
    pub fn connection(&self) -> String {
        if !self.shared() {
            return self.status.to_owned();
        }
        let who = self.speaker().name;
        match self.status {
            "Connexion…" => format!("Connexion à {who}…"),
            "Déconnecté" => format!("{who} est déconnecté · ton prochain message le relance"),
            other => other.to_owned(),
        }
    }
    pub fn waiting_voices(&self) -> Vec<String> {
        self.team
            .relay
            .iter()
            .filter_map(|i| Some(self.team.members.get(*i)?.role.name.clone()))
            .collect()
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedCell {
    title: String,
    code: String,
    output: String,
    status: String,
    ms: Option<u64>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Journal {
    version: u8,
    active: usize,
    log: Vec<(String, String)>,
    cells: HashMap<String, SavedCell>,
    /// Files of a message, by its row in the log.
    files: HashMap<usize, Vec<pictures::Attachment>>,
}
#[derive(Serialize)]
struct Page<'a> {
    #[serde(flatten)]
    journal: Journal,
    members: &'a [Member],
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Loaded {
    #[serde(flatten)]
    journal: Journal,
    members: Vec<Member>,
}
const CELL: usize = 48 * 1024;
const FILE: u64 = 64 * 1024 * 1024;
fn clip(s: &str) -> String {
    let mut end = s.len().min(CELL);
    while !s.is_char_boundary(end) {
        end -= 1
    }
    s[..end].to_owned()
}
fn known(role: &str) -> Option<&'static str> {
    [
        "Vous",
        "Unharnessed",
        "Réflexion",
        "Cellule",
        "Activité",
        "Erreur",
        "Relais",
    ]
    .into_iter()
    .find(|r| *r == role)
}
enum Job {
    Remove(PathBuf),
    Write(PathBuf, Vec<u8>),
    Barrier(Sender<()>),
}
/// One writer keeps the saves of a conversation in order.
static WRITER: LazyLock<Sender<Job>> = LazyLock::new(|| {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for job in rx {
            match job {
                Job::Write(path, bytes) => {
                    let saved = path
                        .parent()
                        .map_or(Ok(()), std::fs::create_dir_all)
                        .and_then(|()| workspace::atomic(&path, &bytes));
                    if let Err(e) = saved {
                        eprintln!("Conversation non enregistrée : {e}")
                    }
                }
                Job::Remove(path) => {
                    if let Err(e) = std::fs::remove_file(&path)
                        && e.kind() != std::io::ErrorKind::NotFound
                    {
                        eprintln!("Conversation non effacée : {e}")
                    }
                }
                Job::Barrier(done) => {
                    let _ = done.send(());
                }
            }
        }
    });
    tx
});
pub fn flush() {
    let (tx, rx) = channel();
    if WRITER.send(Job::Barrier(tx)).is_ok() {
        let _ = rx.recv_timeout(Duration::from_secs(5));
    }
}
/// Erase the transcript of a shared conversation.
pub fn forget(thread: &str) {
    if let Some(file) = workspace::directory().and_then(|d| thread_file(&d, thread)) {
        let _ = WRITER.send(Job::Remove(file));
    }
}
fn thread_file(dir: &Path, id: &str) -> Option<PathBuf> {
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| dir.join("threads").join(format!("{id}.json")))
}
impl Chat {
    fn page(&self) -> Option<Vec<u8>> {
        let journal = Journal {
            version: 1,
            active: self.team.active,
            log: self
                .log
                .iter()
                .map(|(r, t)| (r.to_string(), t.clone()))
                .collect(),
            files: self.pictures.clone(),
            cells: self
                .cells
                .iter()
                .map(|(k, c)| {
                    (
                        k.clone(),
                        SavedCell {
                            title: c.title.clone(),
                            code: clip(&c.code),
                            output: clip(&c.output),
                            status: c.status.clone(),
                            ms: c.elapsed.map(|d| d.as_millis() as u64),
                        },
                    )
                })
                .collect(),
        };
        serde_json::to_vec(&Page {
            journal,
            members: &self.team.members,
        })
        .ok()
    }
    pub fn record(&mut self) {
        if !self.shared() {
            return;
        }
        if self.meta.thread.is_empty() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            self.meta.thread = format!("{:x}", now.as_nanos());
        }
        let file = workspace::directory().and_then(|d| thread_file(&d, &self.meta.thread));
        if let (Some(file), Some(bytes)) = (file, self.page()) {
            let _ = WRITER.send(Job::Write(file, bytes));
        }
    }
    /// Give this conversation to a new thread. Its agents start new sessions,
    /// which receive what was said with their next message.
    pub fn hand_copy(&self, other: &mut Chat) -> bool {
        if !self.page().is_some_and(|raw| other.reopen(&raw)) {
            return false;
        }
        for m in &mut other.team.members {
            *m = Member {
                role: std::mem::take(&mut m.role),
                ..Default::default()
            };
        }
        other.record();
        true
    }
    pub fn recall(&mut self) -> bool {
        let Some(file) = workspace::directory().and_then(|d| thread_file(&d, &self.meta.thread))
        else {
            return false;
        };
        let small = file
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= FILE);
        small && std::fs::read(file).is_ok_and(|raw| self.reopen(&raw))
    }
    fn reopen(&mut self, raw: &[u8]) -> bool {
        let Ok(saved) = serde_json::from_slice::<Loaded>(raw) else {
            return false;
        };
        let j = saved.journal;
        if j.version != 1 || saved.members.is_empty() {
            return false;
        }
        let mut files = j.files;
        self.log.clear();
        self.pictures.clear();
        for (i, (role, text)) in j.log.into_iter().enumerate() {
            let Some(role) = known(&role) else { continue };
            if let Some(list) = files.remove(&i) {
                self.pictures.insert(self.log.len(), list);
            }
            self.log.push((role, text))
        }
        self.cells = j
            .cells
            .into_iter()
            .map(|(k, c)| {
                let mut cell = cell::Cell {
                    title: c.title,
                    code: c.code,
                    output: c.output,
                    status: c.status,
                    elapsed: c.ms.map(Duration::from_millis),
                    ..Default::default()
                };
                cell.settle();
                (k, cell)
            })
            .collect();
        self.team = Team {
            active: j.active.min(saved.members.len() - 1),
            members: saved.members,
            ..Default::default()
        };
        true
    }
}
#[cfg(test)]
mod tests {
    // GPUI exports its own `test`: a glob import would shadow the standard one.
    use super::{
        ALL, Journal, Loaded, Member, ONE, Page, Path, defaults, encode, handover, known, mentions,
        request, slug, thread_file, valid,
    };
    #[test]
    fn mentions_ignore_paths_duplicates_and_punctuation() {
        let ids = |s: &str| mentions(s).into_iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(
            ids("@architecte, puis @Codeur: et @architecte"),
            ["architecte", "codeur"]
        );
        assert!(ids("vois @src/main.rs et a@codex.fr").is_empty());
        assert_eq!(ids("@unharnessed"), ["unharnessed"]);
        assert!(ids("@claude @codex").is_empty());
        assert_eq!(
            ids("@architecte quel mot @codeur a-t-il ajouté ?"),
            ["architecte"]
        );
        assert_eq!(ids("que pense @relecteur de ça ?"), ["relecteur"]);
        assert_eq!(
            ids("@architecte planifie puis @codeur réalise\n@relecteur vérifie"),
            ["architecte", "codeur", "relecteur"]
        );
        assert_eq!(ids("@codeur @relecteur comparez"), ["codeur", "relecteur"]);
    }
    #[test]
    fn a_single_address_is_removed_but_a_relay_keeps_its_instructions() {
        let send = |s: &str| request(s, &mentions(s));
        assert_eq!(send("@codeur corrige le bug"), "corrige le bug");
        assert_eq!(send("@codeur"), "@codeur");
        assert_eq!(send("demande à @codeur"), "demande à @codeur");
        let both = "@architecte planifie, @codeur réalise";
        assert_eq!(send(both), both);
    }
    #[test]
    fn handover_names_speakers_and_skips_what_is_known_or_sent() {
        let codex = encode("Codeur", "openai", "GPT-6");
        let arch = encode("Architecte", "claude", "Opus 5");
        let log = vec![
            ("Vous", "un".to_owned()),
            ("Relais", codex),
            ("Unharnessed", "réponse connue".into()),
            ("Vous", "deux".into()),
            ("Relais", arch),
            ("Réflexion", "secret".into()),
            ("Unharnessed", "le plan".into()),
            ("Vous", "trois".into()),
        ];
        let text = handover(&log, 3, 7).unwrap();
        assert!(
            text.contains("[Utilisateur]\ndeux") && text.contains("[Architecte · Opus 5]\nle plan")
        );
        assert!(
            !text.contains("réponse connue") && !text.contains("secret") && !text.contains("trois")
        );
        assert!(handover(&log, 7, 7).is_none());
    }
    #[test]
    fn a_long_history_keeps_the_latest_messages() {
        let mut log: Vec<(&str, String)> = (0..9)
            .map(|i| ("Vous", format!("{i}{}", "é".repeat(ONE * 2))))
            .collect();
        log.push(("Vous", "dernier".into()));
        let text = handover(&log, 0, usize::MAX).unwrap();
        assert!(
            text.contains("dernier") && text.contains("passage retiré") && !text.contains("\n0é")
        );
        assert!(text.chars().count() < ALL + 500);
    }
    #[test]
    fn handles() {
        assert_eq!(slug("Éclaireur UI !"), "eclaireur-ui");
        assert!(valid("eclaireur-ui") && !valid("É") && !valid("-a") && !valid("a b"));
        assert!(defaults().iter().all(|r| valid(&r.id)));
    }
    #[test]
    fn journal_paths_stay_in_their_folder() {
        assert!(thread_file(Path::new("/d"), "../x").is_none());
        assert!(thread_file(Path::new("/d"), "").is_none());
        assert_eq!(
            thread_file(Path::new("/d"), "1a").unwrap(),
            Path::new("/d/threads/1a.json")
        );
    }
    #[test]
    fn journal_roundtrip_drops_unknown_rows_and_live_state() {
        let role = defaults()[0].clone();
        let page = Page {
            journal: Journal {
                version: 1,
                active: 0,
                log: vec![
                    ("Vous".into(), "salut".into()),
                    ("Inconnu".into(), "x".into()),
                ],
                cells: Default::default(),
                files: Default::default(),
            },
            members: &[Member {
                role: role.clone(),
                session: "s".into(),
                used: true,
                seen: 1,
                ..Default::default()
            }],
        };
        let back: Loaded = serde_json::from_slice(&serde_json::to_vec(&page).unwrap()).unwrap();
        assert_eq!(back.members[0].role, role);
        assert!(back.members[0].used && back.members[0].parked.is_none());
        assert_eq!(
            back.journal
                .log
                .iter()
                .filter(|(r, _)| known(r).is_some())
                .count(),
            1
        );
    }
}
