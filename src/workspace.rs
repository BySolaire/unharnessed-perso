//! Local UI state only. ACP owns the transcript; we never write to a CLI session.
use super::*;
use crate::sys::Careful;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::Path,
    time::Instant,
};

pub fn directory() -> Option<PathBuf> {
    std::env::var_os("UH_PERSO_STATE_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(sys::data)
}
#[derive(Default, Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Meta {
    pub name: String,
    pub preview: String,
    pub pinned: bool,
    pub archived: bool,
    pub file: Option<PathBuf>,
    pub has_messages: bool,
    pub interrupted: bool,
    /// Transcript owned by this app, for conversations shared by several agents.
    pub thread: String,
    /// Last exchange, in Unix seconds. Zero when it is not known.
    pub touched: u64,
    /// Model families that worked here, the last used at the end.
    pub brands: Vec<String>,
    pub access: access::Access,
    pub unread: bool,
    /// Set aside until then, in Unix seconds. Zero when it is in the list.
    pub until: u64,
    /// Erased. The place stays taken until the next start: every other thread
    /// is known by its own.
    pub deleted: bool,
}
#[derive(Serialize, Deserialize, PartialEq, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub id: String,
    pub meta: Meta,
    pub draft: String,
    #[serde(default)]
    pub queue: Vec<String>,
    #[serde(default)]
    pub queue_files: Vec<Vec<pictures::Attachment>>,
    pub dock: bool,
    pub tab: dock::Tab,
    #[serde(default)]
    pub layout: files::Layout,
}
#[derive(Serialize, Deserialize, PartialEq, Clone)]
pub struct Snapshot {
    version: u8,
    pub left: f32,
    pub right: f32,
    pub sidebar: bool,
    pub collapsed: HashSet<PathBuf>,
    pub selected: Option<usize>,
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub welcome: String,
    #[serde(default)]
    pub tabs: Vec<usize>,
    #[serde(default)]
    pub closed_tabs: chrome::ClosedTabs,
    #[serde(default)]
    pub by_status: bool,
    /// Set once the inbox has become the usual sidebar.
    #[serde(default)]
    pub inbox: bool,
    /// Set once projects and discussions have become the usual sidebar.
    #[serde(default)]
    pub threads: bool,
    /// Access of the next new thread: the last one chosen.
    #[serde(default)]
    pub access: access::Access,
    #[serde(default)]
    pub field_paused: bool,
    #[serde(default)]
    pub mat: bool,
    /// Set when new versions must not be looked up.
    #[serde(default)]
    pub no_updates: bool,
    #[serde(default)]
    pub no_quota_alerts: bool,
    #[serde(default)]
    pub no_suggestions: bool,
    /// Warnings already given, so that a restart does not repeat them.
    #[serde(default)]
    pub quota_sent: Vec<String>,
    #[serde(default)]
    pub essential: bool,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            version: 1,
            left: 204.,
            right: 360.,
            sidebar: true,
            collapsed: Default::default(),
            selected: None,
            entries: vec![],
            welcome: String::new(),
            tabs: vec![],
            closed_tabs: Default::default(),
            by_status: false,
            inbox: false,
            threads: false,
            access: Default::default(),
            field_paused: false,
            no_updates: false,
            no_quota_alerts: false,
            no_suggestions: false,
            quota_sent: vec![],
            mat: false,
            essential: true,
        }
    }
}
// Keep one previous, validated generation. Never infer a downgrade from readable JSON.
const CAP: u64 = 32 * 1024 * 1024;
fn read_state(path: &Path) -> io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let f = match OpenOptions::new().read(true).no_follow().open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !f.metadata()?.is_file() {
        return Err(io::Error::other("Fichier d’espace irrégulier"));
    }
    let mut bytes = Vec::new();
    f.take(CAP + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > CAP {
        return Err(io::Error::other("Espace supérieur à 32 Mio"));
    }
    Ok(Some(bytes))
}
fn temporary(path: &Path, bytes: &[u8]) -> io::Result<tempfile::NamedTempFile> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("Chemin invalide"))?;
    let mut f = tempfile::Builder::new()
        .prefix(".workspace-")
        .tempfile_in(dir)?;
    f.write_all(bytes)?;
    f.as_file().sync_all()?;
    Ok(f)
}
pub fn atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    temporary(path, bytes)?.persist(path).map_err(|e| e.error)?;
    Ok(())
}
fn backup(path: &Path) -> PathBuf {
    path.with_extension("previous.json")
}
impl Snapshot {
    fn decode(bytes: &[u8]) -> io::Result<Self> {
        let mut state: Self = serde_json::from_slice(bytes)?;
        if state.version != 1
            || state.entries.iter().any(|e| {
                !e.path.is_absolute() || e.meta.file.as_ref().is_some_and(|p| !p.is_absolute())
            })
        {
            return Err(io::Error::other("Format d’espace incompatible"));
        }
        state.left = state.left.clamp(179., 410.);
        state.right = state.right.clamp(300., 620.);
        Ok(state)
    }
    #[cfg(test)]
    fn load(path: &Path) -> io::Result<Self> {
        match read_state(path)? {
            Some(b) => Self::decode(&b),
            None => Ok(Self::default()),
        }
    }
    fn recover(path: &Path) -> io::Result<(Self, bool)> {
        let Some(raw) = read_state(path)? else {
            let Some(prev) = read_state(&backup(path))? else {
                return Ok((Self::default(), false));
            };
            let state = Self::decode(&prev)?;
            temporary(path, &prev)?
                .persist_noclobber(path)
                .map_err(|e| e.error)?;
            return Ok((state, true));
        };
        match Self::decode(&raw) {
            Ok(state) => Ok((state, false)),
            Err(err) => {
                // A syntactically valid but incompatible schema must remain untouched.
                if serde_json::from_slice::<serde::de::IgnoredAny>(&raw).is_ok()
                    || !err
                        .get_ref()
                        .and_then(|e| e.downcast_ref::<serde_json::Error>())
                        .is_some_and(|e| e.is_eof() || e.is_syntax())
                {
                    return Err(err);
                }
                let Some(prev) = read_state(&backup(path))? else {
                    return Err(err);
                };
                let state = Self::decode(&prev)?;
                let damaged = path.with_extension(format!(
                    "damaged-{}.json",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos()
                ));
                temporary(path, &raw)?
                    .persist_noclobber(&damaged)
                    .map_err(|e| e.error)?;
                if read_state(path)?.as_deref() != Some(raw.as_slice()) {
                    return Err(io::Error::other("Espace modifié pendant la récupération"));
                }
                atomic(path, &prev)?;
                Ok((state, true))
            }
        }
    }
    /// Leave erased threads out, and give the others the place they will have.
    fn sweep(&mut self) {
        if !self.entries.iter().any(|e| e.meta.deleted) {
            return;
        }
        let mut next = 0;
        let places: Vec<Option<usize>> = self
            .entries
            .iter()
            .map(|e| {
                let kept = !e.meta.deleted;
                next += kept as usize;
                kept.then(|| next - 1)
            })
            .collect();
        let place = |i: usize| places.get(i).copied().flatten();
        self.entries.retain(|e| !e.meta.deleted);
        self.selected = self.selected.and_then(place);
        self.tabs = self.tabs.iter().filter_map(|&i| place(i)).collect();
        self.closed_tabs.renumber(place);
    }
    fn write(&self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > CAP {
            return Err(io::Error::other("Espace supérieur à 32 Mio"));
        }
        Self::decode(&bytes)?;
        if let Some(old) = read_state(path)? {
            Self::decode(&old)?;
            if old == bytes {
                return Ok(());
            }
            atomic(&backup(path), &old)?
        } else {
            atomic(&backup(path), &bytes)?
        }
        atomic(path, &bytes)
    }
}
pub struct Store {
    file: Option<(File, PathBuf)>,
    previous: Snapshot,
    pending: Option<Receiver<(Snapshot, io::Result<()>)>>,
    last: Instant,
    pub recovered: bool,
    pub warning: Option<&'static str>,
}
impl Store {
    pub fn writable(&self) -> bool {
        self.file.is_some()
    }
    pub fn open() -> (Self, Snapshot) {
        Self::open_in(directory())
    }
    fn open_in(dir: Option<PathBuf>) -> (Self, Snapshot) {
        let opened = (|| -> io::Result<_> {
            let dir = dir.ok_or_else(|| io::Error::other("Aucun dossier de préférences"))?;
            fs::create_dir_all(&dir)?;
            let lock = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .no_follow()
                .truncate(false)
                .private()
                .open(dir.join("workspace.lock"))?;
            lock.try_lock().map_err(io::Error::from)?;
            let path = dir.join("workspace.json");
            let (snapshot, recovered) = Snapshot::recover(&path)?;
            Ok(((lock, path), snapshot, recovered))
        })();
        let (file, snapshot, warning, recovered) = match opened {
            Ok((f, s, r)) => (Some(f), s, None, r),
            Err(e) => {
                eprintln!("Espace non modifié : {e}");
                (
                    None,
                    Snapshot::default(),
                    Some("Sauvegarde désactivée · espace occupé ou illisible"),
                    false,
                )
            }
        };
        (
            Self {
                file,
                previous: snapshot.clone(),
                pending: None,
                last: Instant::now(),
                warning,
                recovered,
            },
            snapshot,
        )
    }
}
impl Chat {
    pub fn title(&self) -> String {
        if !self.meta.name.is_empty() {
            return self.meta.name.clone();
        }
        if let Some((_, first)) = self.log.iter().find(|(role, _)| *role == "Vous") {
            let t = first
                .split_whitespace()
                .take(24)
                .collect::<Vec<_>>()
                .join(" ");
            if !t.is_empty() {
                return t.chars().take(96).collect();
            }
        }
        if !self.meta.preview.is_empty() {
            return self.meta.preview.clone();
        }
        "Nouveau fil".into()
    }
}
enum TabIntent {
    Activate,
    RevealOnly,
}
impl Desk {
    pub fn persist(&mut self, cx: &App, force: bool) {
        let Some((_, path)) = &self.store.file else {
            return;
        };
        // At most one outstanding write. Closing waits for it before the final snapshot.
        if let Some(rx) = &self.store.pending {
            let response = if force {
                rx.recv().ok()
            } else {
                match rx.try_recv() {
                    Ok(r) => Some(r),
                    Err(std::sync::mpsc::TryRecvError::Empty) => return,
                    Err(_) => None,
                }
            };
            self.store.pending = None;
            match response {
                Some((s, Ok(()))) => {
                    self.store.previous = s;
                    self.store.warning = None
                }
                _ => self.store.warning = Some("Échec de sauvegarde locale"),
            }
        }
        if !force && (self.store.last.elapsed() < Duration::from_millis(650) || self.drag.is_some())
        {
            return;
        }
        self.store.last = Instant::now();
        let entries = self
            .chats
            .iter()
            .map(|c| {
                let mut meta = c.meta.clone();
                meta.interrupted |= c.run.start.is_some();
                meta.unread = c.unread;
                if c.log.iter().any(|(role, _)| *role == "Vous") {
                    meta.has_messages = true;
                    if meta.name.is_empty() {
                        meta.preview = c.title()
                    }
                }
                Entry {
                    path: c.path.clone(),
                    id: c.saved_id.clone(),
                    meta,
                    draft: c.editor.read(cx).content.to_string(),
                    queue: c.queue.snapshot(),
                    queue_files: c.queue.files(),
                    dock: c.show_dock,
                    tab: c.dock.tab,
                    layout: c.dock.book.layout(c.dock.wide, c.dock.width),
                }
            })
            .collect();
        let front = self.front();
        let mut snapshot = Snapshot {
            version: 1,
            left: self.left,
            right: self.right,
            collapsed: self.collapsed.clone(),
            sidebar: front.sidebar,
            selected: (front.index < self.chats.len()).then_some(front.index),
            entries,
            welcome: self.welcome.read(cx).content.to_string(),
            tabs: front.tabs,
            closed_tabs: front.closed,
            by_status: self.by_status,
            inbox: true,
            threads: true,
            access: self.access,
            field_paused: self.field_paused,
            no_updates: !self.auto_update,
            no_quota_alerts: !self.quota_alerts,
            no_suggestions: !self.suggest,
            quota_sent: self.quota.sent.clone(),
            mat: self.style_mat,
            essential: true,
        };
        snapshot.sweep();
        if self.store.previous == snapshot
            && self.store.warning.is_none()
            && (!force || self.chats.is_empty())
        {
            return;
        }
        if !force {
            let path = path.clone();
            let (tx, rx) = channel();
            self.store.pending = Some(rx);
            if std::thread::Builder::new()
                .name("workspace-save".into())
                .spawn(move || {
                    let result = snapshot.write(&path);
                    let _ = tx.send((snapshot, result));
                })
                .is_err()
            {
                self.store.pending = None;
                self.store.warning = Some("Échec de sauvegarde locale");
            }
            return;
        }
        match snapshot.write(path) {
            Ok(()) => {
                self.store.previous = snapshot;
                self.store.warning = None
            }
            Err(e) => {
                self.store.warning = Some("Échec de sauvegarde locale");
                eprintln!("Espace : {e}")
            }
        }
    }
    pub fn restore(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.by_status = snapshot.by_status && snapshot.threads;
        self.field_paused = snapshot.field_paused;
        self.auto_update = !snapshot.no_updates;
        self.quota_alerts = !snapshot.no_quota_alerts;
        self.suggest = !snapshot.no_suggestions;
        self.quota.sent = snapshot.quota_sent;
        self.style_mat = snapshot.mat;
        self.left = if !snapshot.essential && snapshot.left == 248. {
            204.
        } else {
            snapshot.left
        };
        self.access = snapshot.access;
        self.right = snapshot.right;
        self.sidebar = snapshot.sidebar;
        self.collapsed = snapshot.collapsed;
        for entry in snapshot.entries {
            let mut chat = Self::tab(entry.path, entry.draft, cx);
            chat.unread = entry.meta.unread;
            chat.meta = entry.meta;
            chat.queue = queue::Queue::restore(entry.queue, entry.queue_files);
            chat.saved_id = entry.id;
            chat.show_dock = entry.dock;
            chat.dock.tab = entry.tab;
            (chat.dock.wide, chat.dock.width) = chat.dock.book.defer(entry.layout);
            if !chat.meta.thread.is_empty() && !chat.recall() {
                eprintln!("Conversation partagée illisible : {}", chat.meta.thread);
            }
            self.chats.push(chat)
        }
        self.trace(None);
        self.index = snapshot
            .selected
            .filter(|i| self.chats.get(*i).is_some_and(|c| !c.meta.archived))
            .unwrap_or(usize::MAX);
        self.tabs = crate::chrome::valid_tabs(snapshot.tabs, self.index, self.chats.len(), |i| {
            !self.chats[i].meta.archived
        });
        self.closed_tabs = snapshot.closed_tabs.validated(&self.tabs, |i| {
            self.chats.get(i).is_some_and(|c| !c.meta.archived)
        });
    }
    pub fn activate(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.show_tab(index, TabIntent::Activate, w, cx);
    }
    pub fn reveal_tab(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.show_tab(index, TabIntent::RevealOnly, w, cx);
    }
    fn show_tab(
        &mut self,
        index: usize,
        intent: TabIntent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // One thread is never shown twice: its lines are measured for one width.
        if let Some(window) = self.elsewhere(index) {
            scenes::raise(window, cx);
            return;
        }
        if self.index != index
            && let Some(previous) = self.chats.get_mut(self.index)
        {
            previous.dismiss(cx);
            if previous.dormant {
                previous.search_passage = None;
            }
        }
        if self.settings.as_ref().is_some_and(|p| p.editing()) {
            return;
        }
        // Settings stay beside the threads: choosing one leaves them.
        self.settings = None;
        let Some(c) = self.chats.get_mut(index) else {
            return;
        };
        self.recents_open = false;
        self.drag = None;
        self.route.visit(self.index, index);
        self.index = index;
        self.closed_tabs.forget(index);
        if !self.tabs.contains(&index) {
            self.tabs.push(index)
        }
        self.archived = false;
        self.collapsed.remove(&c.path);
        c.browsing = false;
        c.meta.archived = false;
        c.unread = false;
        c.held = false;
        if c.dormant {
            // Reopening a window tab is not permission to start a CLI process,
            // read the project, replay a conversation or resume its queue.
            if matches!(intent, TabIntent::RevealOnly) {
                w.focus(&self.focus);
                cx.notify();
                return;
            }
            if !c.meta.thread.is_empty() {
                let problem = if !c.path.is_dir() {
                    Some("Dossier du projet introuvable")
                } else if !c.shared() {
                    Some("Conversation illisible · fichier conservé dans « threads »")
                } else {
                    None
                };
                if let Some(reason) = problem {
                    c.status = reason;
                    w.focus(&self.focus);
                    cx.notify();
                    return;
                }
                c.connect();
                c.dormant = false;
                c.refresh();
                if c.show_dock {
                    c.reload()
                }
                w.focus(&c.editor.focus_handle(cx));
                self.restore_tabs(index, w, cx);
                cx.notify();
                return;
            }
            let result = resume_target(&c.path, &c.saved_id, &c.meta);
            match result {
                Ok(resume) => {
                    c.status = if resume.is_some() {
                        "Reprise…"
                    } else {
                        "Connexion…"
                    };
                    c.agent = Agent::start(c.path.clone(), resume, c.meta.access);
                    c.dormant = false;
                    c.refresh();
                    if c.show_dock {
                        c.reload()
                    }
                }
                Err(reason) => {
                    c.status = reason;
                    w.focus(&self.focus);
                    cx.notify();
                    return;
                }
            }
        }
        if c.inspecting() && c.peek.focused {
            w.focus(&self.focus)
        } else {
            w.focus(&c.editor.focus_handle(cx));
        }
        self.restore_tabs(index, w, cx);
        cx.notify()
    }
}
fn resume_target(path: &Path, id: &str, meta: &Meta) -> Result<Option<agent::Saved>, &'static str> {
    if !path.is_dir() {
        return Err("Dossier du projet introuvable");
    }
    if let Some(file) = meta.file.as_ref().filter(|p| p.is_file()) {
        if id.is_empty() {
            return Err("Identifiant de session absent");
        }
        return Ok(Some(agent::Saved {
            id: id.to_owned(),
            file: file.clone(),
            title: meta.preview.clone(),
            date: String::new(),
        }));
    }
    if meta.has_messages || meta.interrupted {
        return Err("Session introuvable · vérifie l’historique du projet");
    }
    Ok(None)
}
#[cfg(test)]
mod tests {
    use super::{Entry, Meta, Snapshot, dock, fs, resume_target};
    #[test]
    fn state_roundtrip() {
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let mut s = Snapshot::default();
        s.left = 340.;
        s.welcome = "Essai libre 🧊".into();
        s.tabs = vec![0];
        s.by_status = true;
        s.field_paused = true;
        s.entries.push(Entry {
            path: dir.path().to_owned(),
            id: "123".into(),
            queue: vec!["En attente".into()],
            queue_files: vec![],
            draft: "Été 🦀\nligne".into(),
            dock: true,
            tab: dock::Tab::Git,
            layout: Default::default(),
            meta: Meta {
                pinned: true,
                ..Default::default()
            },
        });
        let mut hidden = s.entries[0].clone();
        hidden.id = "456".into();
        hidden.draft = "Brouillon masqué".into();
        s.entries.push(hidden);
        s.closed_tabs = serde_json::from_str(r#"[{"index":1,"slot":0}]"#).unwrap();
        s.write(&path).unwrap();
        let loaded = Snapshot::load(&path).unwrap();
        assert_eq!(loaded.closed_tabs.last(), Some(1));
        assert_eq!(loaded.entries[1].draft, "Brouillon masqué");
        assert!(s == loaded);
        #[cfg(unix)]
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        fs::write(&path, b"{").unwrap();
        assert!(Snapshot::load(&path).is_err());
    }
    #[test]
    fn erased_threads_leave_without_moving_the_others() {
        let entry = |id: &str, deleted| Entry {
            path: "/p".into(),
            id: id.into(),
            meta: Meta {
                deleted,
                ..Default::default()
            },
            draft: String::new(),
            queue: vec![],
            queue_files: vec![],
            dock: false,
            tab: dock::Tab::Files,
            layout: Default::default(),
        };
        let mut s = Snapshot::default();
        s.entries = vec![
            entry("a", false),
            entry("b", true),
            entry("c", false),
            entry("d", false),
        ];
        s.tabs = vec![3, 0];
        s.selected = Some(3);
        s.closed_tabs =
            serde_json::from_str(r#"[{"index":1,"slot":0},{"index":2,"slot":1}]"#).unwrap();
        s.sweep();
        let ids: Vec<_> = s.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["a", "c", "d"]);
        assert_eq!((s.tabs, s.selected), (vec![2, 0], Some(2)));
        assert_eq!(s.closed_tabs.last(), Some(1));
    }
    #[test]
    fn missing_transcript_never_starts_an_empty_chat() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = Meta::default();
        assert!(resume_target(dir.path(), "id", &m).unwrap().is_none());
        m.has_messages = true;
        assert!(resume_target(dir.path(), "id", &m).is_err());
    }

    #[test]
    fn previous_landscape_choice_never_disables_the_wave() {
        for polar in [false, true] {
            let mut old = serde_json::to_value(Snapshot::default()).unwrap();
            old.as_object_mut().unwrap().remove("field_paused");
            old["polar"] = polar.into();
            old["welcome"] = "Préparer la suite".into();
            let state = Snapshot::decode(&serde_json::to_vec(&old).unwrap()).unwrap();
            assert!(!state.field_paused);
            assert_eq!(state.welcome, "Préparer la suite");
        }
    }
    #[test]
    fn legacy_state_and_queue() {
        let data = r#"{"version":1,"left":248,"right":360,"sidebar":true,"collapsed":[],"selected":0,"entries":[{"path":"/tmp/orion","id":"demo","meta":{"has_messages":true},"draft":"Brouillon 🪐","dock":false,"tab":"Files"}]}"#;
        // An absolute path starts with a drive on Windows.
        let data = data.replace("/tmp", if cfg!(windows) { "C:/tmp" } else { "/tmp" });
        let s = Snapshot::decode(data.as_bytes()).unwrap();
        assert!(s.welcome.is_empty() && s.tabs.is_empty() && !s.by_status && !s.field_paused);
        assert_eq!(s.closed_tabs.last(), None);
        assert!(!s.entries[0].meta.interrupted);
        assert!(s.entries[0].queue.is_empty());
        assert_eq!(s.entries[0].draft, "Brouillon 🪐");
    }
    #[test]
    fn recover_private_previous_generation() {
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("workspace.json");
        let mut s = Snapshot::default();
        s.left = 332.;
        s.write(&p).unwrap();
        let original = fs::read(&p).unwrap();
        s.left = 381.;
        s.write(&p).unwrap();
        assert_eq!(fs::read(super::backup(&p)).unwrap(), original);
        fs::write(&p, b"{\"version\":").unwrap();
        let (copy, recovered) = Snapshot::recover(&p).unwrap();
        assert!(recovered);
        assert_eq!(copy.left, 332.);
        assert_eq!(fs::read(&p).unwrap(), original);
        let mut saved = 0;
        for file in fs::read_dir(dir.path()).unwrap() {
            let f = file.unwrap();
            #[cfg(unix)]
            assert_eq!(f.metadata().unwrap().permissions().mode() & 0o777, 0o600);
            if f.file_name().to_string_lossy().contains("damaged-") {
                assert_eq!(fs::read(f.path()).unwrap(), b"{\"version\":");
                saved += 1
            }
        }
        assert_eq!(saved, 1);
        assert!(!Snapshot::recover(&p).unwrap().1);
    }
    #[test]
    fn missing_primary_recovers_without_overwrite() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("workspace.json");
        assert!(!Snapshot::recover(&p).unwrap().1);
        Snapshot::default().write(&p).unwrap();
        fs::remove_file(&p).unwrap();
        assert!(Snapshot::recover(&p).unwrap().1);
        assert!(p.is_file());
    }
    #[test]
    fn incompatible_or_corrupt_backup_stays_intact() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("workspace.json");
        let s = Snapshot::default();
        s.write(&p).unwrap();
        for data in [
            r#"{"version":2}"#,
            r#"{"version":1,"entries":[]}"#,
            r#"null"#,
        ] {
            fs::write(&p, data).unwrap();
            assert!(Snapshot::recover(&p).is_err());
            assert!(s.write(&p).is_err());
            assert_eq!(fs::read_to_string(&p).unwrap(), data)
        }
        fs::write(&p, "{").unwrap();
        fs::write(super::backup(&p), "[").unwrap();
        assert!(Snapshot::recover(&p).is_err());
        assert_eq!(fs::read(&p).unwrap(), b"{");
    }
    #[test]
    fn second_writer_is_read_only() {
        let d = tempfile::tempdir().unwrap();
        let open = || super::Store::open_in(Some(d.path().to_owned())).0;
        let a = open();
        assert!(a.writable());
        let b = open();
        assert!(!b.writable() && b.warning.is_some());
        drop(a);
        // Another test may be starting a program at this very moment: until it
        // runs, the copy of this process still holds the lock.
        let free = || open().writable();
        assert!((0..50).any(|_| {
            let free = free();
            if !free {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            free
        }));
    }
    #[test]
    fn backup_failure_keeps_primary_and_allows_retry() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("workspace.json");
        let mut s = Snapshot::default();
        s.write(&p).unwrap();
        let b = super::backup(&p);
        fs::remove_file(&b).unwrap();
        fs::create_dir(&b).unwrap();
        s.left = 352.;
        assert!(s.write(&p).is_err());
        assert_eq!(Snapshot::load(&p).unwrap().left, Snapshot::default().left);
        fs::remove_dir(&b).unwrap();
        s.write(&p).unwrap();
        assert_eq!(Snapshot::load(&p).unwrap().left, 352.);
    }
    #[cfg(unix)]
    #[test]
    fn symlink_never_followed() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("workspace.json");
        let target = d.path().join("other");
        Snapshot::default().write(&target).unwrap();
        std::os::unix::fs::symlink(&target, &p).unwrap();
        assert!(Snapshot::recover(&p).is_err());
        assert!(Snapshot::default().write(&p).is_err());
        assert!(p.is_symlink());
    }
}
