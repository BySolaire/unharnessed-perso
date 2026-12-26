//! What Git knows, and the few things it is asked to do for a pull request:
//! a branch, one commit, one push, one merge. Nothing is ever forced or reset.
use super::graph::{Commit, Graph, Lane};
use crate::{cli, sys};
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::mpsc::channel,
    time::Duration,
};

const QUICK: Duration = Duration::from_secs(20);
/// Hooks of the project run on a commit and on a push: they can take a while.
const SLOW: Duration = Duration::from_secs(600);
const CAP: u64 = 4 << 20;
/// Bigger new files are left aside: GitHub refuses them soon after.
const HEAVY: u64 = 20 << 20;

/// Like the user in their terminal, hooks included, but it never asks anything.
fn command(root: &Path) -> std::process::Command {
    let mut c = sys::command(sys::git());
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_PREFIX",
    ] {
        c.env_remove(key);
    }
    c.current_dir(root)
        .env("PATH", cli::search_path())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .env("LC_ALL", "C")
        .args(["--literal-pathspecs", "-c", "color.ui=false"]);
    c
}
pub struct Out {
    pub code: i32,
    pub text: String,
    pub error: String,
}
/// Run to the end, or stop it after `limit`.
pub fn finish(
    mut c: std::process::Command,
    input: Option<Vec<u8>>,
    limit: Duration,
) -> Result<Out, String> {
    let mut child = c
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let (Some(mut pipe), Some(bytes)) = (child.stdin.take(), input) {
        std::thread::spawn(move || pipe.write_all(&bytes));
    }
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut bytes = vec![];
            if let Some(p) = pipe {
                let _ = p.take(CAP).read_to_end(&mut bytes);
            }
            let _ = tx.send(String::from_utf8_lossy(&bytes).into_owned());
        });
        rx
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as _));
    let err = read(child.stderr.take().map(|p| Box::new(p) as _));
    let Ok(text) = out.recv_timeout(limit) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Délai dépassé".into());
    };
    let status = child.wait().map_err(|e| e.to_string())?;
    let error = err.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    Ok(Out {
        code: status.code().unwrap_or(-1),
        text,
        error,
    })
}
/// The line that says why, without the prefixes of Git.
pub fn reason(o: &Out) -> String {
    let lines = o.error.lines().chain(o.text.lines()).map(str::trim);
    let lines: Vec<_> = lines.filter(|l| !l.is_empty()).collect();
    let telling = |l: &&&str| {
        ["fatal:", "error:", "remote: error", "! ["]
            .iter()
            .any(|p| l.starts_with(p))
    };
    let line = lines.iter().find(telling).or(lines.last());
    let line = line.map_or("Git n’a pas donné de raison", |l| l);
    let line = line
        .trim_start_matches("fatal:")
        .trim_start_matches("error:");
    line.trim().chars().take(220).collect()
}
fn run(root: &Path, args: &[&str]) -> Result<String, String> {
    let mut c = command(root);
    c.args(args);
    let o = finish(c, None, QUICK)?;
    if o.code == 0 {
        Ok(o.text)
    } else {
        Err(reason(&o))
    }
}
fn one(root: &Path, args: &[&str]) -> Option<String> {
    let text = run(root, args).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub path: String,
    pub new: bool,
    /// Already in the index as it is on disk.
    pub staged: bool,
}
/// The working copy, compared with the branch it would be merged into.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Local {
    pub root: PathBuf,
    /// `owner/name` on GitHub.
    pub slug: String,
    pub branch: String,
    pub base: String,
    pub ahead: usize,
    /// The branch exists on GitHub, and this many commits are not there yet.
    pub published: bool,
    pub unsent: usize,
    pub head: String,
    pub plus: usize,
    pub minus: usize,
    pub files: Vec<Change>,
    /// New files that look like secrets, or are too big: never sent.
    pub aside: Vec<String>,
    /// A merge or a rebase is in progress.
    pub merging: bool,
}
impl Local {
    pub fn on_base(&self) -> bool {
        self.branch == self.base
    }
    pub fn worth(&self) -> bool {
        self.ahead > 0 || !self.files.is_empty()
    }
}
/// A new file that has no place in a pull request without a clear decision.
pub fn secret(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let example = [".example", ".sample", ".template", ".dist"];
    if name.starts_with(".env") {
        return !example.iter().any(|e| name.ends_with(e));
    }
    [
        ".pem",
        ".key",
        ".p12",
        ".pfx",
        ".jks",
        ".keystore",
        ".mobileprovision",
        ".ovpn",
    ]
    .iter()
    .any(|e| name.ends_with(e))
        || [
            "id_rsa",
            "id_ed25519",
            "id_ecdsa",
            ".netrc",
            ".npmrc",
            ".pypirc",
            "credentials",
            "credentials.json",
            "secrets.json",
            "secrets.yml",
            "secrets.yaml",
        ]
        .contains(&name.as_str())
        || name.starts_with("service-account") && name.ends_with(".json")
}
fn changes(root: &Path) -> Result<Vec<Change>, String> {
    let args = [
        "status",
        "--porcelain=v1",
        "-z",
        "--no-renames",
        "--untracked-files=all",
    ];
    let text = run(root, &args)?;
    Ok(text
        .split('\0')
        .filter_map(|row| {
            let (flags, path) = (row.get(..2)?, row.get(3..)?);
            Some(Change {
                path: path.into(),
                new: flags == "??" || flags.starts_with('A'),
                staged: flags.ends_with(' '),
            })
        })
        .collect())
}
fn total(numstat: &str) -> (usize, usize) {
    numstat.lines().fold((0, 0), |(p, m), l| {
        let mut n = l.split('\t').map(|v| v.parse::<usize>().unwrap_or(0));
        (p + n.next().unwrap_or(0), m + n.next().unwrap_or(0))
    })
}
/// `None` without a GitHub remote, or without a branch.
pub fn local(path: &Path, known_base: Option<&str>) -> Option<Local> {
    let root = PathBuf::from(one(path, &["rev-parse", "--show-toplevel"])?);
    let url = one(&root, &["remote", "get-url", "origin"])?;
    let slug = crate::git::github(&url)?;
    let slug = slug.strip_prefix("https://github.com/")?.to_owned();
    let branch = one(&root, &["symbolic-ref", "--short", "-q", "HEAD"])?;
    let base = known_base.map(str::to_owned).or_else(|| {
        let head = one(&root, &["symbolic-ref", "-q", "refs/remotes/origin/HEAD"])?;
        Some(head.strip_prefix("refs/remotes/origin/")?.to_owned())
    })?;
    let remote = format!("refs/remotes/origin/{base}");
    let fork = one(&root, &["merge-base", "HEAD", &remote])?;
    let range = format!("{remote}..HEAD");
    let ahead = one(&root, &["rev-list", "--count", &range])?.parse().ok()?;
    let there = format!("refs/remotes/origin/{branch}");
    let unsent = one(&root, &["rev-list", "--count", &format!("{there}..HEAD")]);
    let head = one(&root, &["rev-parse", "HEAD"])?;
    let (mut files, mut aside) = (vec![], vec![]);
    for c in changes(&root).ok()? {
        let size = || root.join(&c.path).metadata().map_or(0, |m| m.len());
        if c.new && (secret(&c.path) || size() > HEAVY) {
            aside.push(c.path)
        } else {
            files.push(c)
        }
    }
    let (mut plus, minus) = total(&run(&root, &["diff", "--numstat", &fork]).ok()?);
    for c in files.iter().filter(|c| c.new).take(200) {
        let bytes = std::fs::read(root.join(&c.path)).unwrap_or_default();
        if !bytes.contains(&0) {
            plus += bytes.iter().filter(|b| **b == b'\n').count()
        }
    }
    Some(Local {
        merging: merging(&root),
        root,
        slug,
        branch,
        base,
        ahead,
        published: unsent.is_some(),
        unsent: unsent.and_then(|n| n.parse().ok()).unwrap_or(ahead),
        head,
        plus,
        minus,
        files,
        aside,
    })
}
pub fn merging(root: &Path) -> bool {
    [
        "MERGE_HEAD",
        "rebase-merge",
        "rebase-apply",
        "CHERRY_PICK_HEAD",
    ]
    .iter()
    .any(|p| one(root, &["rev-parse", "--git-path", p]).is_some_and(|f| root.join(f).exists()))
}
const SEP: char = '\u{1f}';
const FORMAT: &str = "--format=%H%x1f%P%x1f%ct%x1f%an%x1f%ae%x1f%s";
/// GitHub signs with another address, but with the same name.
struct Me {
    mail: String,
    name: String,
}
fn commits(root: &Path, args: &[&str], most: usize, lane: Lane, me: &Me) -> Vec<Commit> {
    let count = format!("-n{most}");
    let mut all = vec!["log", FORMAT, &count];
    all.extend(args);
    let text = run(root, &all).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let mut f = l.split(SEP);
            let id = f.next()?.to_owned();
            let parents = f.next()?.split_whitespace().count();
            let at = f.next()?.parse().ok()?;
            let (author, mail) = (f.next()?.to_owned(), f.next()?);
            Some(Commit {
                id,
                title: f.collect::<Vec<_>>().join(" "),
                mine: !me.mail.is_empty()
                    && (mail.eq_ignore_ascii_case(&me.mail) || author == me.name),
                author,
                at,
                lane: lane.clone(),
                merge: parents > 1,
            })
        })
        .collect()
}
/// The commits of the branch, what arrived on the base since it started, and the
/// most recent branch of someone else.
pub fn graph(l: &Local) -> Graph {
    graph_from(l, &format!("refs/remotes/origin/{}", l.base))
}
/// Once merged, the base as it was just before.
pub fn graph_before(l: &Local, merge: &str) -> Graph {
    let before = format!("{merge}^1");
    match one(&l.root, &["rev-parse", "--verify", "-q", &before]) {
        Some(id) => graph_from(l, &id),
        None => Graph::default(),
    }
}
fn graph_from(l: &Local, base: &str) -> Graph {
    let root = &l.root;
    let me = Me {
        mail: one(root, &["config", "user.email"]).unwrap_or_default(),
        name: one(root, &["config", "user.name"]).unwrap_or_default(),
    };
    let range = format!("{base}..HEAD");
    let own = commits(root, &["--first-parent", &range], 7, Lane::Own, &me);
    let all = one(root, &["rev-list", "--count", "--first-parent", &range]);
    let all = all.and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    let hidden = all.saturating_sub(own.len());
    // The branch may have received the base since: start from its first commit.
    let first = one(root, &["rev-list", "--first-parent", "--reverse", &range]);
    let fork = first
        .as_deref()
        .and_then(|t| t.lines().next())
        .and_then(|id| one(root, &["rev-parse", &format!("{id}^")]))
        .or_else(|| one(root, &["merge-base", "HEAD", base]));
    let Some(fork) = fork else {
        return Graph::default();
    };
    let news = format!("{fork}..{base}");
    let main = commits(root, &["--first-parent", &news], 4, Lane::Base, &me);
    let start = commits(root, &[&fork], 1, Lane::Base, &me);
    let since = start.first().map_or(0, |c| c.at);
    let mut other = vec![];
    let mut other_name = None;
    let refs = [
        "for-each-ref",
        "--sort=-committerdate",
        "--count=12",
        "--format=%(refname)",
        "refs/remotes/origin",
    ];
    for name in run(root, &refs).unwrap_or_default().lines() {
        let short = name.trim_start_matches("refs/remotes/origin/");
        if short == "HEAD" || short == l.base || short == l.branch {
            continue;
        }
        let range = format!("{base}..{name}");
        let args = ["--first-parent", range.as_str()];
        let mut found = commits(root, &args, 2, Lane::Other, &me);
        // Older work would only sit under the start of the branch.
        found.retain(|c| c.at > since && !own.iter().any(|o| o.id == c.id));
        if !found.is_empty() {
            (other, other_name) = (found, Some(short.to_owned()));
            break;
        }
    }
    Graph::weave(own, main, other, start, hidden, other_name)
}
pub fn unique(l: &Local, wanted: &str) -> String {
    let taken = |name: &str| {
        let there = |r: String| run(&l.root, &["show-ref", "--verify", "-q", &r]).is_ok();
        there(format!("refs/heads/{name}")) || there(format!("refs/remotes/origin/{name}"))
    };
    let mut names =
        std::iter::once(wanted.to_owned()).chain((2..50).map(|n| format!("{wanted}-{n}")));
    names.find(|n| !taken(n)).unwrap_or_else(|| wanted.into())
}
/// Uncommitted work follows: the files do not change.
pub fn branch(root: &Path, name: &str) -> Result<(), String> {
    run(root, &["switch", "-c", name]).map(|_| ())
}
fn add(root: &Path, files: &[Change]) -> Result<(), String> {
    // As it is now: a first try may have filled the index, and Git does not find
    // a removal that is already there.
    let now = changes(root)?;
    let left = |c: &&Change| now.iter().any(|n| n.path == c.path && !n.staged);
    let list = files.iter().filter(left);
    let list = list.map(|c| c.path.as_str()).collect::<Vec<_>>();
    if list.is_empty() {
        return Ok(());
    }
    let mut c = command(root);
    c.args(["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"]);
    let o = finish(c, Some(list.join("\0").into_bytes()), QUICK)?;
    if o.code == 0 { Ok(()) } else { Err(reason(&o)) }
}
fn record(root: &Path, only: Option<&[Change]>, message: &str) -> Result<(), String> {
    let mut note = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
    note.write_all(message.as_bytes())
        .map_err(|e| e.to_string())?;
    let mut c = command(root);
    c.args(["commit", "-q", "-F"]).arg(note.path());
    let list = only.map(|files| {
        c.args(["--only", "--pathspec-from-file=-", "--pathspec-file-nul"]);
        let paths = files.iter().map(|c| c.path.as_str());
        paths.collect::<Vec<_>>().join("\0").into_bytes()
    });
    let o = finish(c, list, SLOW)?;
    if o.code == 0 { Ok(()) } else { Err(reason(&o)) }
}
/// Exactly the files that were shown, whatever else is in the index.
pub fn commit(root: &Path, files: &[Change], message: &str) -> Result<(), String> {
    add(root, files)?;
    record(root, Some(files), message)
}
/// With the account of `gh` for an `https` address: it may not be the one that
/// Git remembers.
fn online(root: &Path, gh: Option<&Path>) -> std::process::Command {
    let mut c = command(root);
    if let Some(gh) = gh {
        let helper = format!("!'{}' auth git-credential", gh.display());
        c.args(["-c", "credential.https://github.com.helper="]);
        c.arg("-c");
        c.arg(format!("credential.https://github.com.helper={helper}"));
    }
    c
}
pub fn push(root: &Path, branch: &str, gh: Option<&Path>) -> Result<(), String> {
    let mut c = online(root, gh);
    c.args(["push", "-q", "-u", "origin"]);
    c.arg(format!("HEAD:refs/heads/{branch}"));
    let o = finish(c, None, SLOW)?;
    if o.code == 0 { Ok(()) } else { Err(reason(&o)) }
}
pub fn fetch(root: &Path, base: &str, gh: Option<&Path>) -> Result<(), String> {
    let mut c = online(root, gh);
    c.args(["fetch", "-q", "--no-tags", "origin"]);
    c.arg(format!("+refs/heads/{base}:refs/remotes/origin/{base}"));
    let o = finish(c, None, Duration::from_secs(120))?;
    if o.code == 0 { Ok(()) } else { Err(reason(&o)) }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conflict {
    pub file: String,
    /// In the version of the base.
    pub line: usize,
    pub ours: Vec<String>,
    pub theirs: Vec<String>,
    /// The commit of the base that wrote these lines, and its author.
    pub commit: String,
    pub author: String,
}
#[derive(Debug, PartialEq)]
struct Hunk {
    ours: Vec<String>,
    theirs: Vec<String>,
}
fn hunks(text: &str) -> Vec<Hunk> {
    let mut found = vec![];
    let mut part = 0;
    let mut now = Hunk {
        ours: vec![],
        theirs: vec![],
    };
    for l in text.lines() {
        if l.starts_with("<<<<<<< ") {
            part = 1
        } else if part == 1 && l.starts_with("||||||| ") {
            part = 3
        } else if matches!(part, 1 | 3) && l == "=======" {
            part = 2
        } else if part == 2 && l.starts_with(">>>>>>> ") {
            let empty = Hunk {
                ours: vec![],
                theirs: vec![],
            };
            found.push(std::mem::replace(&mut now, empty));
            part = 0
        } else if part == 1 {
            now.ours.push(l.into())
        } else if part == 2 {
            now.theirs.push(l.into())
        }
    }
    found
}
/// Whether the branch would merge, worked out in memory: no file is touched.
pub fn conflicts(root: &Path, base: &str) -> Result<Vec<Conflict>, String> {
    let remote = format!("refs/remotes/origin/{base}");
    let mut c = command(root);
    c.args(["merge-tree", "--write-tree", "--no-messages", "--name-only"]);
    c.args(["-z", "HEAD", &remote]);
    let o = finish(c, None, QUICK)?;
    if o.code == 0 {
        return Ok(vec![]);
    }
    if o.code != 1 {
        return Err(reason(&o));
    }
    let mut names = o.text.split('\0').filter(|s| !s.is_empty());
    let tree = names.next().ok_or("Fusion illisible")?.to_owned();
    let mut found = vec![];
    for file in names {
        let writer = |line: Option<usize>| {
            let at = line.map(|n| format!("{n},{n}"));
            let blame = at.as_ref().and_then(|at| {
                let args = ["blame", "--porcelain", "-L", at, &remote, "--", file];
                Some(one(root, &args)?.split_whitespace().next()?.to_owned())
            });
            let range = format!("HEAD..{remote}");
            let new = |id: &String| {
                let args = ["merge-base", "--is-ancestor", id, "HEAD"];
                run(root, &args).is_err()
            };
            // A line that was only removed was not written by anyone recent.
            let id = blame.filter(new).or_else(|| {
                let args = ["log", "-n1", "--format=%H", &range, "--", file];
                one(root, &args)
            });
            let id = id.unwrap_or_default();
            let author = one(root, &["log", "-n1", "--format=%an", &id]);
            (id, author.unwrap_or_default())
        };
        let text = run(root, &["show", &format!("{tree}:{file}")]).unwrap_or_default();
        let theirs = run(root, &["show", &format!("{remote}:{file}")]).unwrap_or_default();
        let theirs: Vec<_> = theirs.lines().collect();
        let list = hunks(&text);
        if list.is_empty() {
            // Removed on one side, changed on the other.
            let (commit, author) = writer(None);
            found.push(Conflict {
                file: file.into(),
                commit,
                author,
                ..Default::default()
            });
        }
        for h in list {
            let place = (!h.theirs.is_empty())
                .then(|| theirs.windows(h.theirs.len()).position(|w| w == h.theirs))
                .flatten();
            let line = place.map(|n| n + 1);
            let (commit, author) = writer(line);
            found.push(Conflict {
                file: file.into(),
                line: line.unwrap_or_default(),
                ours: h.ours,
                theirs: h.theirs,
                commit,
                author,
            })
        }
    }
    Ok(found)
}
/// Start the merge in the working copy. The conflicts are left in the files.
pub fn merge(root: &Path, base: &str) -> Result<(), String> {
    if merging(root) {
        return Err("Une fusion est déjà en cours dans ce dossier".into());
    }
    let dirty = changes(root)?.iter().any(|c| !c.new);
    if dirty {
        return Err("Commite ou mets de côté tes changements avant de fusionner".into());
    }
    let mut c = command(root);
    c.args(["merge", "--no-ff", "--no-commit", "-q"]);
    c.arg(format!("refs/remotes/origin/{base}"));
    let o = finish(c, None, QUICK)?;
    if merging(root) {
        Ok(())
    } else {
        Err(reason(&o))
    }
}
/// Conflicts still in the files, by file.
pub fn remaining(root: &Path, files: &[String]) -> HashMap<String, usize> {
    let left = |f: &String| {
        let text = std::fs::read(root.join(f)).unwrap_or_default();
        let n = hunks(&String::from_utf8_lossy(&text)).len();
        (n > 0).then(|| (f.clone(), n))
    };
    files.iter().filter_map(left).collect()
}
/// The merge commit, once no file holds a conflict any more.
pub fn seal(root: &Path, files: &[String], message: &str) -> Result<(), String> {
    if !merging(root) {
        return Err("La fusion n’est plus en cours".into());
    }
    if !remaining(root, files).is_empty() {
        return Err("Il reste des conflits dans les fichiers".into());
    }
    // What the agent changed too: tracked files, and those of the conflict.
    let mut all = changes(root)?;
    all.retain(|c| !c.new || files.contains(&c.path));
    add(root, &all)?;
    // Git takes no list of files for a merge.
    record(root, None, message)
}
pub fn abort(root: &Path) -> Result<(), String> {
    run(root, &["merge", "--abort"]).map(|_| ())
}
/// Files of a merge in progress that Git still holds as conflicts.
pub fn unmerged(root: &Path) -> Vec<String> {
    let args = ["diff", "--name-only", "-z", "--diff-filter=U"];
    let text = run(root, &args).unwrap_or_default();
    let names = text.split('\0').filter(|s| !s.is_empty());
    names.map(str::to_owned).collect()
}
/// What the text of the pull request is written from. New files that are left
/// aside are not in it.
pub fn material(l: &Local) -> String {
    let base = format!("refs/remotes/origin/{}", l.base);
    let get = |args: &[&str]| run(&l.root, args).unwrap_or_default();
    let recent = get(&["log", "-n8", "--first-parent", "--format=%s", &base]);
    let own = get(&["log", "-n20", "--format=%s", &format!("{base}..HEAD")]);
    let fork = one(&l.root, &["merge-base", "HEAD", &base]).unwrap_or_else(|| "HEAD".into());
    let stat = get(&["diff", "--stat=100", &fork]);
    let diff = get(&["diff", "--no-ext-diff", "--no-textconv", "-U2", &fork]);
    let mut new = String::new();
    for c in l.files.iter().filter(|c| c.new).take(20) {
        let bytes = std::fs::read(l.root.join(&c.path)).unwrap_or_default();
        if !bytes.contains(&0) {
            let text = String::from_utf8_lossy(&bytes);
            let start: String = text.chars().take(1500).collect();
            new.push_str(&format!("\n+++ new file {}\n{start}\n", c.path));
        }
    }
    let pending = if own.trim().is_empty() || l.files.is_empty() {
        String::new()
    } else {
        get(&["diff", "--no-ext-diff", "--no-textconv", "-U2", "HEAD"])
    };
    let cut = |t: String, n: usize| t.chars().take(n).collect::<String>();
    format!(
        "Current branch: {}\nTarget branch: {}\n\nRecent titles on the target branch, for the style:\n{recent}\nCommits of this branch:\n{own}\nChanged files:\n{}\nDiff:\n{}{}\nOnly the uncommitted changes, for \"commit\":\n{}",
        l.branch,
        l.base,
        cut(stat, 4000),
        cut(diff, 20_000),
        cut(new, 8000),
        cut(pending, 8000)
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn git(root: &Path, who: &str, args: &[&str]) -> String {
        let out = sys::command(sys::git())
            .current_dir(root)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", &format!("user.name={who}")])
            .args(["-c", &format!("user.email={who}@example.org")])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().into()
    }
    /// A shared repository, with what `moi` works on and what `lena` pushed.
    fn pair() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let top = sys::real(t.path());
        let (hub, mine, hers) = (top.join("hub.git"), top.join("moi"), top.join("lena"));
        git(
            &top,
            "x",
            &["init", "-q", "--bare", "-b", "main", "hub.git"],
        );
        git(&top, "moi", &["clone", "-q", hub.to_str().unwrap(), "moi"]);
        fs::write(mine.join("a.txt"), "un\ndeux\ntrois\n").unwrap();
        fs::write(mine.join("b.txt"), "b\n").unwrap();
        git(&mine, "moi", &["switch", "-qc", "main"]);
        git(&mine, "moi", &["add", "."]);
        git(&mine, "moi", &["commit", "-qm", "Départ"]);
        git(&mine, "moi", &["push", "-qu", "origin", "main"]);
        git(&mine, "moi", &["remote", "set-head", "origin", "main"]);
        for (k, v) in [("user.name", "moi"), ("user.email", "moi@example.org")] {
            git(&mine, "moi", &["config", k, v]);
        }
        git(
            &top,
            "lena",
            &["clone", "-q", hub.to_str().unwrap(), "lena"],
        );
        (t, mine, hers)
    }
    fn here(root: &Path, branch: &str) -> Local {
        Local {
            root: root.into(),
            slug: "a/b".into(),
            branch: branch.into(),
            base: "main".into(),
            ..Default::default()
        }
    }
    #[test]
    fn secrets_and_examples() {
        for s in [
            ".env",
            "a/.env.local",
            "cle.pem",
            "x/id_rsa",
            "service-account-1.json",
        ] {
            assert!(secret(s), "{s}")
        }
        for s in [".env.example", "src/key.rs", "env.ts", "credentials.md"] {
            assert!(!secret(s), "{s}")
        }
    }
    #[test]
    fn only_the_shown_files_are_committed_and_hooks_run() {
        let (_t, mine, _) = pair();
        git(&mine, "moi", &["switch", "-qc", "feat/x"]);
        fs::write(mine.join("a.txt"), "un\n2\ntrois\n").unwrap();
        fs::write(mine.join("neuf é.txt"), "n\n").unwrap();
        fs::write(mine.join(".env"), "CLE=1").unwrap();
        git(&mine, "moi", &["add", ".env"]);
        fs::remove_file(mine.join("b.txt")).unwrap();
        let mut files = changes(&mine).unwrap();
        files.retain(|c| !secret(&c.path));
        assert_eq!(files.len(), 3);
        let hook = mine.join(".git/hooks/pre-commit");
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::write(
                &hook,
                "#!/bin/sh\necho 'error: le lint refuse' >&2\nexit 1\n",
            )
            .unwrap();
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
            assert_eq!(commit(&mine, &files, "Essai"), Err("le lint refuse".into()));
            fs::remove_file(&hook).unwrap();
        }
        commit(&mine, &files, "Essai\n\nCorps").unwrap();
        let left = changes(&mine).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].path, ".env");
        assert!(!git(&mine, "moi", &["show", "--stat"]).contains(".env"));
        push(&mine, "feat/x", None).unwrap();
        assert_eq!(unique(&here(&mine, "feat/x"), "feat/x"), "feat/x-2");
    }
    #[test]
    fn conflicts_are_found_without_touching_a_file_then_sealed() {
        let (_t, mine, hers) = pair();
        git(&mine, "moi", &["switch", "-qc", "feat/x"]);
        fs::write(mine.join("a.txt"), "un\nle mien\ntrois\n").unwrap();
        git(&mine, "moi", &["commit", "-qam", "Mon travail"]);
        fs::write(hers.join("c.txt"), "c\n").unwrap();
        git(&hers, "lena", &["add", "."]);
        git(&hers, "lena", &["commit", "-qm", "Ajoute c"]);
        fs::write(hers.join("a.txt"), "un\nle sien\ntrois\n").unwrap();
        git(&hers, "lena", &["commit", "-qam", "Change a"]);
        git(&hers, "lena", &["push", "-q", "origin", "main"]);
        assert!(conflicts(&mine, "main").unwrap().is_empty());
        fetch(&mine, "main", None).unwrap();
        let found = conflicts(&mine, "main").unwrap();
        assert_eq!(found.len(), 1);
        let c = &found[0];
        assert_eq!(
            (c.file.as_str(), c.line, c.author.as_str()),
            ("a.txt", 2, "lena")
        );
        assert_eq!(
            (&c.ours[..], &c.theirs[..]),
            (&["le mien".to_owned()][..], &["le sien".to_owned()][..])
        );
        assert_eq!(c.commit, git(&hers, "lena", &["rev-parse", "HEAD"]));
        assert_eq!(
            fs::read_to_string(mine.join("a.txt")).unwrap(),
            "un\nle mien\ntrois\n"
        );
        assert!(changes(&mine).unwrap().is_empty());

        let g = graph(&here(&mine, "feat/x"));
        let titles: Vec<_> = g.rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles.last(), Some(&"Départ"));
        assert_eq!(titles.len(), 4);
        assert!(g.rows.iter().any(|r| r.title == "Mon travail" && r.mine));

        let files = vec!["a.txt".to_owned()];
        merge(&mine, "main").unwrap();
        assert!(merge(&mine, "main").is_err());
        assert_eq!(remaining(&mine, &files)["a.txt"], 1);
        assert!(seal(&mine, &files, "Fusion").is_err());
        fs::write(mine.join("a.txt"), "un\nles deux\ntrois\n").unwrap();
        seal(&mine, &files, "Fusion de main").unwrap();
        assert!(!merging(&mine) && conflicts(&mine, "main").unwrap().is_empty());
        let g = graph(&here(&mine, "feat/x"));
        // What came from the base stays visible after the merge.
        assert_eq!(g.rows.len(), 5);
        assert!(g.rows[0].merge && g.rows[0].lane == Lane::Own);
    }
    #[test]
    fn a_merge_never_starts_over_local_changes_and_can_be_given_up() {
        let (_t, mine, hers) = pair();
        git(&mine, "moi", &["switch", "-qc", "feat/x"]);
        fs::write(mine.join("a.txt"), "un\nA\ntrois\n").unwrap();
        git(&mine, "moi", &["commit", "-qam", "A"]);
        fs::write(hers.join("a.txt"), "un\nB\ntrois\n").unwrap();
        git(&hers, "lena", &["commit", "-qam", "B"]);
        git(&hers, "lena", &["push", "-q", "origin", "main"]);
        fetch(&mine, "main", None).unwrap();
        fs::write(mine.join("b.txt"), "en cours\n").unwrap();
        assert!(merge(&mine, "main").is_err());
        assert!(!merging(&mine));
        fs::write(mine.join("b.txt"), "b\n").unwrap();
        merge(&mine, "main").unwrap();
        abort(&mine).unwrap();
        assert!(!merging(&mine));
        assert_eq!(
            fs::read_to_string(mine.join("a.txt")).unwrap(),
            "un\nA\ntrois\n"
        );
    }
    #[test]
    fn git_errors_are_readable() {
        let o = |e: &str| Out {
            code: 1,
            text: String::new(),
            error: e.into(),
        };
        assert_eq!(reason(&o("hint: x\nfatal: pas de dépôt\n")), "pas de dépôt");
        assert_eq!(
            reason(&o(
                "To github\n ! [rejected] a -> a (fetch first)\nerror: failed to push\n"
            )),
            "! [rejected] a -> a (fetch first)"
        );
    }
}
