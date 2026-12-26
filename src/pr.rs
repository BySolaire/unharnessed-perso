//! A pull request, from the uncommitted work to the merge, on one card in the
//! thread. This app runs Git and `gh` itself, one visible step after the other;
//! the agent only writes the text and settles the conflicts. Nothing leaves the
//! computer, and nothing is merged, without a click on what is shown.
use super::*;
pub mod card;
pub mod github;
pub mod graph;
pub mod repo;
use github::{Fate, Pull, Repo, Verdict};
use graph::Graph;
use repo::{Conflict, Local};
use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, Sender, channel},
    time::Instant,
};

/// The role of the row that holds the card in a thread.
pub const ROLE: &str = "PR";
/// A step stays long enough to be read, even when Git takes a millisecond.
const READ: Duration = Duration::from_millis(620);
const GUIDE: &str = r#"You write the text of a pull request from its diff. Reply with one JSON object and nothing else:
{"title":"...","branch":"...","commit":"...","body":"..."}
- title: at most 70 characters, in the language and the convention of the recent titles you are given (same prefixes, same case). It says what changes for the user of the project.
- branch: short kebab-case name in English or in the language of the titles, with a prefix such as feat/ or fix/, only a-z 0-9 / and -.
- commit: one line for the uncommitted changes alone, same convention. If there are none, repeat the title.
- body: short Markdown in the same language. One sentence on the purpose, then two to five bullets on what changes. Only what the diff shows: never claim a test, a check or a result. No heading, no signature."#;

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Branch(String),
    Commit(usize),
    Push(usize),
    Open,
    Fetch(String),
    Check,
    Join(String),
    /// The agent is at work on the conflicts.
    Settle,
    Seal,
    Merge(String),
}
impl Step {
    pub fn text(&self) -> String {
        let many = |n: usize, one: &str, more: &str| match n {
            1 => format!("1 {one}"),
            n => format!("{n} {more}"),
        };
        match self {
            Self::Branch(name) => format!("Création de la branche {name}"),
            Self::Commit(n) => format!("Commit de {}", many(*n, "fichier", "fichiers")),
            Self::Push(0) => "Envoi vers GitHub".into(),
            Self::Push(n) => format!("Envoi de {}", many(*n, "commit", "commits")),
            Self::Open => "Ouverture de la pull request".into(),
            Self::Fetch(base) => format!("Récupération de {base}"),
            Self::Check => "Vérification de la fusion".into(),
            Self::Join(base) => format!("Fusion de {base} dans la branche"),
            Self::Settle => "Résolution des conflits".into(),
            Self::Seal => "Enregistrement de la fusion".into(),
            Self::Merge(base) => format!("Fusion dans {base}"),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text {
    pub title: String,
    pub branch: String,
    pub commit: String,
    pub body: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Rest,
    /// Everything that would be sent is shown, and waits for a click.
    Preview,
    Busy(Step),
}
type Mail = Sender<(u64, News)>;
enum News {
    Look(Option<Local>, Option<Repo>),
    Pull(Option<Pull>),
    Graph(Graph),
    Conflicts(Vec<Conflict>),
    Text(Text),
    Step(Step),
    Left(HashMap<String, usize>),
    /// The merge has started: over to the agent.
    Joined(Vec<String>),
    /// What was shown is no longer true: show it again.
    Stale,
    End(Result<(), String>),
}
pub struct State {
    pub local: Option<Local>,
    repo: Option<Repo>,
    pub pull: Option<Pull>,
    pub graph: Graph,
    pub conflicts: Vec<Conflict>,
    /// Conflicts still in the files while the agent works, by file.
    left: Option<HashMap<String, usize>>,
    /// They have all been settled, and the merge is on its way.
    settled: bool,
    /// GitHub starts its checks a moment after a push.
    pushed: Option<Instant>,
    pub phase: Phase,
    text: Option<Text>,
    title: Option<Entity<editor::TextInput>>,
    /// The row of the live card. Older cards are only a line.
    card: Option<usize>,
    note: Option<String>,
    /// The first click on the merge button.
    sure: bool,
    unfolded: bool,
    peek: bool,
    looking: bool,
    next: Option<Instant>,
    asked: Option<Instant>,
    counted: Option<Instant>,
    /// Answers to an earlier question are dropped.
    epoch: u64,
    tx: Mail,
    rx: Receiver<(u64, News)>,
    motion: std::cell::RefCell<card::Motion>,
}
impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            local: None,
            repo: None,
            pull: None,
            graph: Default::default(),
            conflicts: vec![],
            left: None,
            settled: false,
            pushed: None,
            phase: Phase::Rest,
            text: None,
            title: None,
            card: None,
            note: None,
            sure: false,
            unfolded: false,
            peek: false,
            looking: false,
            next: None,
            asked: None,
            counted: None,
            epoch: 0,
            tx,
            rx,
            motion: Default::default(),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tone {
    #[default]
    Quiet,
    Good,
    Warn,
    Bad,
    Done,
}
impl State {
    /// The pull request of the work that is in the folder now.
    fn current(&self) -> Option<&Pull> {
        let l = self.local.as_ref()?;
        let p = self.pull.as_ref().filter(|p| p.branch == l.branch)?;
        // More work after a merge is for another pull request.
        (p.fate == Fate::Open || l.files.is_empty() && l.head == p.head).then_some(p)
    }
    fn waiting(&self) -> bool {
        self.current().is_some_and(|p| {
            p.fate == Fate::Open && (p.count(Verdict::Waiting) > 0 || self.early(p))
        })
    }
    /// Too early to call it ready: GitHub has not caught up with the last push.
    fn early(&self, p: &Pull) -> bool {
        let fresh = |s: u64| {
            self.pushed
                .is_some_and(|t| t.elapsed() < Duration::from_secs(s))
        };
        let sent = self
            .local
            .as_ref()
            .is_some_and(|l| l.unsent == 0 && l.head != p.head);
        p.checks.is_empty() && fresh(25) || (p.unsure || sent) && fresh(120)
    }
    /// Work of this folder that the pull request does not have yet.
    fn unsent(&self) -> usize {
        let l = self.local.as_ref();
        l.map_or(0, |l| l.files.len() + l.unsent)
    }
    fn open_conflicts(&self) -> usize {
        match &self.left {
            _ if self.settled => 0,
            Some(left) => left.values().sum(),
            None => self.conflicts.len(),
        }
    }
    /// Where the pull request stands, in a few words.
    pub fn standing(&self) -> Option<(String, Tone)> {
        let p = self.current()?;
        let n = self.conflicts.len();
        Some(match p.fate {
            Fate::Merged => ("Fusionnée".into(), Tone::Done),
            Fate::Closed => ("Fermée".into(), Tone::Quiet),
            Fate::Open if n == 1 => ("1 conflit".into(), Tone::Warn),
            Fate::Open if n > 1 => (format!("{n} conflits"), Tone::Warn),
            Fate::Open if p.dirty => ("Conflits".into(), Tone::Warn),
            Fate::Open if self.unsent() > 0 => ("À compléter".into(), Tone::Warn),
            Fate::Open if self.early(p) => ("Vérification".into(), Tone::Quiet),
            Fate::Open => match (p.count(Verdict::Failed), p.count(Verdict::Waiting)) {
                (0, 0) if p.draft => ("Brouillon".into(), Tone::Quiet),
                (0, 0) => match p.blocked {
                    Some(why) => (why.into(), Tone::Quiet),
                    None => ("Prête".into(), Tone::Good),
                },
                (0, n) => {
                    let all = p.checks.len();
                    let text = format!("Vérifications {}/{all}", all - n);
                    (text, Tone::Quiet)
                }
                (1, _) => ("1 échec".into(), Tone::Bad),
                (n, _) => (format!("{n} échecs"), Tone::Bad),
            },
        })
    }
    /// A new pull request can be proposed.
    fn offers(&self) -> bool {
        self.repo.as_ref().is_some_and(|r| r.writes)
            && self.local.as_ref().is_some_and(|l| l.worth() && !l.merging)
            && self.current().is_none()
    }
    /// What the composer shows, if anything.
    pub fn shown(&self) -> bool {
        self.phase != Phase::Rest || self.current().is_some() || self.offers()
    }
}
fn plan_text(raw: &str) -> Option<Text> {
    let (from, to) = (raw.find('{')?, raw.rfind('}')?);
    let v: serde_json::Value = serde_json::from_str(raw.get(from..=to)?).ok()?;
    let get = |k: &str| v[k].as_str().unwrap_or_default().trim().to_owned();
    let line = |k: &str| {
        let text = get(k);
        let first = text.lines().next().unwrap_or_default();
        first.chars().take(100).collect::<String>()
    };
    let title = line("title");
    (!title.is_empty()).then(|| Text {
        branch: slug(&get("branch")),
        commit: Some(line("commit"))
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| title.clone()),
        body: get("body").chars().take(8000).collect(),
        title,
    })
}
/// A name that Git accepts, whatever was proposed.
fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in search::fold(text).chars().take(60) {
        match c {
            'a'..='z' | '0'..='9' => out.push(c),
            '/' if !out.is_empty() && !out.contains('/') => {
                out = out.trim_end_matches('-').into();
                out.push('/')
            }
            _ if !out.is_empty() && !out.ends_with(['-', '/']) => out.push('-'),
            _ => {}
        }
    }
    let out = out.trim_matches(['-', '/']).to_owned();
    if branches::valid(&out) {
        out
    } else {
        "changements".into()
    }
}
struct Plan {
    path: PathBuf,
    shown: Local,
    text: Text,
    pull: Option<u64>,
}
/// One step after the other. The first that fails says why, and what is already
/// done stays done: trying again goes on from there.
struct Work {
    tx: Mail,
    epoch: u64,
    began: Option<Instant>,
}
impl Work {
    fn step(&mut self, s: Step) {
        self.pause();
        self.say(News::Step(s));
        self.began = Some(Instant::now());
    }
    fn pause(&mut self) {
        if let Some(left) = self
            .began
            .take()
            .and_then(|t| READ.checked_sub(t.elapsed()))
        {
            std::thread::sleep(left)
        }
    }
    fn say(&self, n: News) {
        let _ = self.tx.send((self.epoch, n));
    }
    fn end(mut self, r: Result<(), String>) {
        self.pause();
        self.say(News::End(r))
    }
    fn look(&self, path: &std::path::Path, base: &str) -> Option<Local> {
        let l = repo::local(path, Some(base));
        if let Some(l) = &l {
            self.say(News::Graph(repo::graph(l)))
        }
        self.say(News::Look(l.clone(), None));
        l
    }
    /// The state of the merge, after the branch or its base has changed.
    fn compare(&mut self, l: &Local, number: u64) -> Result<(), String> {
        let gh = github::binary();
        self.step(Step::Fetch(l.base.clone()));
        repo::fetch(&l.root, &l.base, gh.as_deref())?;
        self.look(&l.root, &l.base);
        self.step(Step::Check);
        self.say(News::Conflicts(repo::conflicts(&l.root, &l.base)?));
        self.say(News::Pull(github::pull(&l.slug, &number.to_string())?));
        Ok(())
    }
    fn publish(&mut self, plan: &Plan) -> Result<(), String> {
        let shown = &plan.shown;
        let now = repo::local(&plan.path, Some(&shown.base)).ok_or("Dépôt illisible")?;
        if now.branch != shown.branch || now.files != shown.files || now.merging {
            self.say(News::Look(Some(now), None));
            self.say(News::Stale);
            return Err("Les fichiers ont changé entre-temps : vérifie la liste".into());
        }
        let (root, gh) = (&now.root, github::binary());
        let mut branch = now.branch.clone();
        if now.on_base() {
            branch = repo::unique(&now, &plan.text.branch);
            self.step(Step::Branch(branch.clone()));
            repo::branch(root, &branch)?;
            self.look(root, &now.base);
        }
        let mut count = now.unsent;
        if !now.files.is_empty() {
            self.step(Step::Commit(now.files.len()));
            repo::commit(root, &now.files, &plan.text.commit)?;
            self.look(root, &now.base);
            count += 1
        }
        if count > 0 || !now.published {
            self.step(Step::Push(count));
            repo::push(root, &branch, gh.as_deref())?;
        }
        let number = match plan.pull {
            Some(n) => n,
            None => {
                self.step(Step::Open);
                let t = &plan.text;
                let n = github::create(&now.slug, &now.base, &branch, &t.title, &t.body)?;
                self.say(News::Pull(github::pull(&now.slug, &n.to_string())?));
                n
            }
        };
        self.compare(&now, number)
    }
    fn join(&mut self, l: &Local) -> Result<Vec<String>, String> {
        self.step(Step::Fetch(l.base.clone()));
        repo::fetch(&l.root, &l.base, github::binary().as_deref())?;
        self.step(Step::Join(l.base.clone()));
        repo::merge(&l.root, &l.base)?;
        self.look(&l.root, &l.base);
        Ok(repo::unmerged(&l.root))
    }
    fn seal(&mut self, l: &Local, number: u64) -> Result<(), String> {
        self.step(Step::Seal);
        if repo::merging(&l.root) {
            let message = format!("Merge branch '{}' into {}", l.base, l.branch);
            repo::seal(&l.root, &repo::unmerged(&l.root), &message)?;
        } else if !repo::conflicts(&l.root, &l.base)?.is_empty() {
            return Err("La fusion a été abandonnée".into());
        }
        self.look(&l.root, &l.base);
        self.step(Step::Push(1));
        repo::push(&l.root, &l.branch, github::binary().as_deref())?;
        self.compare(l, number)
    }
    fn merge(&mut self, l: &Local, p: &Pull, method: github::Method) -> Result<(), String> {
        self.step(Step::Merge(p.base.clone()));
        github::merge(&l.slug, p, method)?;
        let number = p.number.to_string();
        // GitHub answers before its own page is up to date.
        for wait in [0, 1, 2, 4] {
            std::thread::sleep(Duration::from_secs(wait));
            let now = github::pull(&l.slug, &number)?;
            if now.as_ref().is_some_and(|p| p.fate == Fate::Merged) {
                self.say(News::Pull(now));
                let _ = repo::fetch(&l.root, &l.base, github::binary().as_deref());
                return Ok(());
            }
        }
        Err("GitHub a accepté la fusion, mais ne la montre pas encore".into())
    }
}
impl Chat {
    fn pr_work(&mut self, first: Step, job: impl FnOnce(Work) + Send + 'static) {
        self.pr_turn_page();
        let p = &mut self.pr;
        p.phase = Phase::Busy(first);
        p.note = None;
        p.sure = false;
        let work = Work {
            tx: p.tx.clone(),
            epoch: p.epoch,
            began: None,
        };
        std::thread::spawn(move || job(work));
    }
    /// What is still on its way is about the past.
    fn pr_turn_page(&mut self) {
        self.pr.epoch += 1;
        self.pr.looking = false;
    }
    /// Look again soon: the files or the branch may have changed.
    pub fn pr_stir(&mut self) {
        self.pr.next = None
    }
    fn pr_look(&mut self) {
        let path = self.path.clone();
        let mail = Work {
            tx: self.pr.tx.clone(),
            epoch: self.pr.epoch,
            began: None,
        };
        let base = self.pr.repo.as_ref().map(|r| r.base.clone());
        let known = self.pr.pull.clone();
        let due = self.pr.asked.is_none_or(|t| {
            t.elapsed() > Duration::from_secs(if self.pr.waiting() { 9 } else { 55 })
        });
        if due {
            self.pr.asked = Some(Instant::now())
        }
        self.pr.looking = true;
        std::thread::spawn(move || {
            let mut local = repo::local(&path, base.as_deref());
            let repo = local.as_ref().and_then(|l| github::repo(&l.slug));
            if let (Some(l), Some(r)) = (&local, &repo)
                && l.base != r.base
            {
                local = repo::local(&path, Some(&r.base))
            }
            mail.say(News::Look(local.clone(), repo));
            let Some(l) = local.filter(|l| l.published && !l.on_base()) else {
                return;
            };
            let same = known.filter(|p| p.branch == l.branch);
            let pull = if due {
                let Ok(p) = github::pull(&l.slug, &l.branch) else {
                    return;
                };
                mail.say(News::Pull(p.clone()));
                p
            } else {
                same
            };
            let Some(p) = pull else { return };
            if p.fate != Fate::Open {
                if let Some(merge) = p.merged.filter(|_| p.head == l.head) {
                    mail.say(News::Graph(repo::graph_before(&l, &merge)))
                }
                return;
            }
            mail.say(News::Graph(repo::graph(&l)));
            if l.merging {
                return;
            }
            let mut found = repo::conflicts(&l.root, &l.base).unwrap_or_default();
            if found.is_empty() && p.dirty && due {
                // GitHub knows of newer commits on the base.
                let _ = repo::fetch(&l.root, &l.base, github::binary().as_deref());
                found = repo::conflicts(&l.root, &l.base).unwrap_or_default()
            }
            mail.say(News::Conflicts(found));
        });
    }
    /// `shown`: the thread is in front of the user.
    pub fn pr_tick(&mut self, shown: bool, cx: &mut Context<Desk>) -> bool {
        let mut dirty = false;
        while let Ok((epoch, n)) = self.pr.rx.try_recv() {
            if epoch == self.pr.epoch {
                dirty = true;
                self.pr_news(n, cx)
            }
        }
        if self.pr.phase == Phase::Busy(Step::Settle)
            && self
                .pr
                .counted
                .is_none_or(|t| t.elapsed() > Duration::from_millis(700))
            && let Some(l) = &self.pr.local
        {
            self.pr.counted = Some(Instant::now());
            let (root, tx, epoch) = (l.root.clone(), self.pr.tx.clone(), self.pr.epoch);
            let mut files: Vec<_> = self.pr.conflicts.iter().map(|c| c.file.clone()).collect();
            files.dedup();
            std::thread::spawn(move || {
                tx.send((epoch, News::Left(repo::remaining(&root, &files))))
            });
        }
        let calm = matches!(self.pr.phase, Phase::Rest | Phase::Preview);
        if shown
            && calm
            && !self.pr.looking
            && self.run.start.is_none()
            && self.pr.next.is_none_or(|t| t <= Instant::now())
            && github::binary().is_some()
            && sys::has_git()
        {
            let wait = if self.pr.waiting() { 10 } else { 40 };
            self.pr.next = Some(Instant::now() + Duration::from_secs(wait));
            self.pr_look()
        }
        dirty
    }
    fn pr_news(&mut self, n: News, cx: &mut Context<Desk>) {
        let p = &mut self.pr;
        match n {
            News::Look(local, repo) => {
                p.looking = false;
                let moved = |a: &Local, b: &Local| a.branch != b.branch || a.root != b.root;
                if let (Some(a), Some(b)) = (&p.local, &local)
                    && moved(a, b)
                    && !matches!(p.phase, Phase::Busy(_))
                {
                    p.phase = Phase::Rest;
                    p.pull = None;
                    p.conflicts.clear();
                    p.graph = Graph::default();
                    p.asked = None;
                    p.next = None;
                }
                p.local = local;
                p.repo = repo.or(p.repo.take())
            }
            News::Pull(pull) => p.pull = pull,
            News::Graph(g) => {
                // Once merged, the branch has nothing left of its own: keep it
                // as it was.
                if g.rows.iter().any(|r| r.lane == graph::Lane::Own) || p.pull.is_none() {
                    p.graph = g
                }
            }
            News::Conflicts(list) => {
                p.conflicts = list;
                p.left = None;
                p.settled = false
            }
            News::Text(t) => {
                let line = if p.current().is_some() {
                    &t.commit
                } else {
                    &t.title
                };
                let line = line.clone();
                p.title = Some(editor::compact_field(cx, "Titre", line, false));
                p.text = Some(t)
            }
            News::Step(s) => {
                // Git has taken the merge: no file held a conflict any more.
                p.settled |= p.phase == Phase::Busy(Step::Seal) && matches!(s, Step::Push(_));
                if matches!(s, Step::Push(_)) {
                    p.pushed = Some(Instant::now())
                }
                p.phase = Phase::Busy(s)
            }
            News::Left(left) => {
                if p.phase == Phase::Busy(Step::Settle) {
                    p.left = Some(left)
                }
            }
            News::Joined(files) => {
                p.phase = Phase::Busy(Step::Settle);
                p.counted = None;
                let text = self.pr_request(&files);
                self.queue.first(text)
            }
            News::Stale => {}
            News::End(r) => {
                p.phase = Phase::Rest;
                p.left = None;
                p.settled = false;
                p.asked = None;
                p.next = None;
                p.looking = false;
                p.note = r.err();
                // The remaining work is shown again: one click goes on.
                if p.note.is_some() && p.current().is_none() && p.text.is_some() {
                    p.phase = Phase::Preview
                } else {
                    p.text = None;
                    p.title = None
                }
                self.read_facts()
            }
        }
    }
    fn pr_request(&self, files: &[String]) -> String {
        let p = &self.pr;
        let base = p.local.as_ref().map_or("main", |l| l.base.as_str());
        let number = p.pull.as_ref().map_or(0, |p| p.number);
        let list = match files {
            [one] => one.clone(),
            [most @ .., last] => format!("{} et {last}", most.join(", ")),
            [] => "le projet".into(),
        };
        format!(
            "Résous les conflits de la PR #{number} avec {base}.\n\nLa fusion est déjà commencée ici, avec les marqueurs dans {list}. Garde l’intention des deux côtés et lance les vérifications utiles du projet. Ne fais ni commit, ni push, et n’abandonne pas la fusion : l’app s’en charge ensuite. Termine en disant en une ou deux phrases ce que tu as gardé."
        )
    }
    /// The agent has stopped: finish the merge if every conflict is gone.
    pub fn pr_turn(&mut self) {
        self.pr_stir();
        if self.pr.phase == Phase::Busy(Step::Settle) {
            // The rest happens on the card: under the answer, not far above it.
            self.pr_bring();
            self.pr_seal()
        }
    }
    /// Move the card to the end of the thread, without playing it again.
    fn pr_bring(&mut self) {
        let last = self.log.len().checked_sub(1);
        if self.pr.card.is_none() || self.pr.card == last {
            return;
        }
        self.pr.card = Some(self.log.len());
        self.log.push((ROLE, String::new()))
    }
    fn pr_seal(&mut self) {
        let (Some(l), Some(p)) = (self.pr.local.clone(), self.pr.pull.clone()) else {
            return;
        };
        self.pr_work(Step::Seal, move |mut w| {
            let r = w.seal(&l, p.number);
            w.end(r)
        })
    }
    /// The graph at once, then the words, from the model of the thread.
    fn pr_text(&mut self) {
        let (model, thread) = (self.value("model").to_owned(), self.title());
        self.pr_turn_page();
        let mail = Work {
            tx: self.pr.tx.clone(),
            epoch: self.pr.epoch,
            began: None,
        };
        let Some(l) = self.pr.local.clone() else {
            return;
        };
        std::thread::spawn(move || {
            let graph = repo::graph(&l);
            let last = graph.rows.iter().find(|r| r.lane == graph::Lane::Own);
            let last = last.map(|r| r.title.clone());
            mail.say(News::Graph(graph));
            let said =
                suggest::oneshot(&model, GUIDE, &repo::material(&l), Duration::from_secs(45));
            let text = said.as_deref().and_then(plan_text).unwrap_or_else(|| {
                // Without an answer: the words that are already there.
                let title = last.filter(|_| l.files.is_empty()).unwrap_or(thread);
                let title: String = title.chars().take(70).collect();
                Text {
                    branch: slug(&title),
                    commit: title.clone(),
                    body: String::new(),
                    title,
                }
            });
            mail.say(News::Text(text));
        });
    }
}
impl Desk {
    /// Bring the card in front, or make one at the end of the thread.
    pub fn pr_open(&mut self, cx: &mut Context<Self>) {
        let i = self.index;
        let Some(c) = self.chats.get_mut(i) else {
            return;
        };
        if c.pr.phase == Phase::Rest
            && c.run.start.is_none()
            && (c.pr.current().is_none() || c.pr.unsent() > 0)
        {
            self.pr_preview(cx)
        }
        let c = &mut self.chats[i];
        let last = c.log.len().checked_sub(1);
        // A row in the middle of an answer would cut it in two.
        let quiet = c.run.start.is_none();
        if c.pr.card.is_none() && !quiet {
            if let Some(p) = c.pr.current() {
                cx.open_url(&p.url)
            }
            return;
        }
        if c.pr.card != last && quiet {
            // At the end: what happens next is read from there.
            c.pr.card = Some(c.log.len());
            c.log.push((ROLE, String::new()));
            *c.pr.motion.borrow_mut() = Default::default();
        }
        c.thread.bottom();
        c.away = false;
        cx.notify()
    }
    fn pr_preview(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.chats[self.index];
        if c.pr.local.as_ref().is_none_or(|l| l.merging) {
            return;
        }
        c.pr.phase = Phase::Preview;
        c.pr.note = None;
        c.pr.sure = false;
        c.pr.text = None;
        c.pr.title = None;
        c.pr_text();
        cx.notify()
    }
    /// Another agent may be changing the same files.
    fn pr_free(&self) -> bool {
        let c = &self.chats[self.index];
        !self
            .chats
            .iter()
            .any(|o| o.path == c.path && (o.run.start.is_some() || o.queue.automatic()))
    }
    fn pr_confirm(&mut self, cx: &mut Context<Self>) {
        let free = self.pr_free();
        let c = &mut self.chats[self.index];
        if c.pr.phase != Phase::Preview {
            return;
        }
        if !free {
            c.pr.note =
                Some("Un agent travaille dans ce dossier : attends la fin de son tour".into());
            cx.notify();
            return;
        }
        let (Some(shown), Some(mut text)) = (c.pr.local.clone(), c.pr.text.clone()) else {
            return;
        };
        let typed =
            c.pr.title
                .as_ref()
                .map(|t| t.read(cx).content.trim().to_owned());
        let pull = c.pr.current().map(|p| p.number);
        if let Some(typed) = typed.filter(|t| !t.is_empty()) {
            if pull.is_some() {
                text.commit = typed
            } else {
                // A single commit says the same as its pull request.
                if text.commit == text.title {
                    text.commit = typed.clone()
                }
                text.title = typed
            }
        }
        let plan = Plan {
            path: c.path.clone(),
            shown,
            text,
            pull,
        };
        let first = if plan.shown.files.is_empty() {
            Step::Push(plan.shown.unsent)
        } else {
            Step::Commit(plan.shown.files.len())
        };
        c.pr_work(first, move |mut w| {
            let r = w.publish(&plan);
            w.end(r)
        });
        cx.notify()
    }
    fn pr_resolve(&mut self, cx: &mut Context<Self>) {
        let free = self.pr_free();
        let c = &mut self.chats[self.index];
        let why = if !free {
            Some("Un agent travaille dans ce dossier : attends la fin de son tour")
        } else if c.status != "Prêt" {
            Some("L’agent n’est pas prêt")
        } else if c.meta.access == access::Access::Read {
            Some("Accès en lecture seule : l’agent ne peut pas modifier les fichiers")
        } else {
            None
        };
        if let Some(why) = why {
            c.pr.note = Some(why.into());
            cx.notify();
            return;
        }
        let (Some(l), Some(p)) = (c.pr.local.clone(), c.pr.pull.clone()) else {
            return;
        };
        if l.merging {
            // Started earlier: go on from what is left in the files.
            c.pr_turn_page();
            c.pr.note = None;
            let files = repo::unmerged(&l.root);
            let held = repo::remaining(&l.root, &files);
            if held.is_empty() {
                c.pr_seal()
            } else {
                let _ = c.pr.tx.send((c.pr.epoch, News::Joined(files)));
            }
            cx.notify();
            return;
        }
        c.pr_work(Step::Fetch(l.base.clone()), move |mut w| match w.join(&l) {
            // The base has changed again, and nothing is left to settle.
            Ok(files) if files.is_empty() => {
                let r = w.seal(&l, p.number);
                w.end(r)
            }
            Ok(files) => {
                w.pause();
                w.say(News::Joined(files))
            }
            Err(e) => w.end(Err(e)),
        });
        cx.notify()
    }
    fn pr_give_up(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.chats[self.index];
        let Some(l) = c.pr.local.clone() else { return };
        c.pr_work(Step::Check, move |mut w| {
            w.step(Step::Check);
            let r = repo::abort(&l.root);
            w.look(&l.root, &l.base);
            if let Ok(list) = repo::conflicts(&l.root, &l.base) {
                w.say(News::Conflicts(list))
            }
            w.end(r)
        });
        cx.notify()
    }
    fn pr_merge(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.chats[self.index];
        if !c.pr.sure {
            c.pr.sure = true;
            cx.notify();
            return;
        }
        let (Some(l), Some(p), Some(r)) = (c.pr.local.clone(), c.pr.current().cloned(), &c.pr.repo)
        else {
            return;
        };
        let method = r.method;
        c.pr_work(Step::Merge(p.base.clone()), move |mut w| {
            let r = w.merge(&l, &p, method);
            w.end(r)
        });
        cx.notify()
    }
}
#[cfg(test)]
mod tests {
    use super::{
        Fate, Local, Phase, Pull, Repo, State, Step, Tone, github, plan_text, repo::Change, slug,
    };
    fn state(files: usize, unsent: usize) -> State {
        let file = Change {
            path: "a".into(),
            new: false,
            staged: false,
        };
        State {
            local: Some(Local {
                branch: "feat/x".into(),
                base: "main".into(),
                head: "h1".into(),
                ahead: 1,
                unsent,
                files: vec![file; files],
                ..Default::default()
            }),
            repo: Some(Repo {
                base: "main".into(),
                method: github::Method::Merge,
                writes: true,
            }),
            ..Default::default()
        }
    }
    fn pull(fate: Fate) -> Option<Pull> {
        Some(Pull {
            number: 7,
            branch: "feat/x".into(),
            head: "h1".into(),
            fate,
            ..Default::default()
        })
    }
    #[test]
    fn a_name_git_accepts() {
        assert_eq!(slug("feat/Séries à venir !"), "feat/series-a-venir");
        assert_eq!(slug("fix/a/b"), "fix/a-b");
        assert_eq!(slug("--//"), "changements");
        assert!(crate::branches::valid(&slug(&"é ".repeat(80))));
    }
    #[test]
    fn the_text_comes_from_the_json_alone() {
        let t = plan_text("Voici :\n```json\n{\"title\":\"feat: x\\ny\",\"branch\":\"feat/X y\",\"body\":\"B\"}\n```").unwrap();
        assert_eq!(
            (t.title.as_str(), t.commit.as_str()),
            ("feat: x", "feat: x")
        );
        assert_eq!((t.branch.as_str(), t.body.as_str()), ("feat/x-y", "B"));
        assert!(plan_text("pas de json").is_none() && plan_text("{\"title\":\"\"}").is_none());
    }
    #[test]
    fn what_is_offered_follows_the_work() {
        let mut s = state(2, 1);
        assert!(s.shown() && s.standing().is_none());
        s.repo.as_mut().unwrap().writes = false;
        assert!(!s.shown());
        s = state(0, 0);
        s.pull = pull(Fate::Merged);
        assert_eq!(s.standing().unwrap(), ("Fusionnée".into(), Tone::Done));
        assert!(!s.offers());
        // New work on the same branch after the merge.
        s.local.as_mut().unwrap().head = "h2".into();
        assert!(s.offers());
        s.pull = pull(Fate::Open);
        assert_eq!(s.standing().unwrap().0, "Prête");
        s.pull.as_mut().unwrap().dirty = true;
        assert_eq!(s.standing().unwrap().0, "Conflits");
        let mut s = state(1, 0);
        s.pull = pull(Fate::Open);
        assert_eq!(s.standing().unwrap().0, "À compléter");
        s.phase = Phase::Busy(Step::Open);
        assert!(s.shown());
    }
}
