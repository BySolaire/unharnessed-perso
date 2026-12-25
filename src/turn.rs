//! ACP boundary snapshots. A change during a turn is not proof of authorship.
use crate::{disk, git, sys};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
const LIMIT: usize = 8 * 1024 * 1024;
const MAX_FILES: usize = 1500;
type Text = Arc<str>;
#[derive(Default)]
pub struct Snapshot {
    files: BTreeMap<PathBuf, Option<Text>>,
    partial: bool,
    truncated: bool,
    identity: Option<Vec<u8>>,
}
pub(crate) fn repository(root: &Path) -> Result<Vec<u8>, String> {
    let mut id = git::git(
        root,
        &["rev-parse", "--absolute-git-dir", "--show-prefix"],
        None,
    )?;
    for flag in ["--verify", "--symbolic-full-name"] {
        id.push(0);
        if let Ok(head) = git::git(root, &["rev-parse", flag, "HEAD"], None) {
            id.extend(head)
        }
    }
    Ok(id)
}
pub fn capture(root: &Path) -> Snapshot {
    let mut snap = Snapshot::default();
    let mut size = 0;
    let Ok(id) = repository(root) else {
        return snap;
    };
    let Ok(list) = git::git(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        None,
    ) else {
        return snap;
    };
    snap.identity = Some(id);
    // Only the files count: starting Git alone can take that long on Windows,
    // where antivirus software also slows every read.
    let start = Instant::now();
    let limit = Duration::from_millis(if sys::WINDOWS { 900 } else { 300 });
    for name in list.split(|b| *b == 0).filter(|b| !b.is_empty()) {
        if snap.files.len() >= MAX_FILES || start.elapsed() > limit {
            snap.partial = true;
            snap.truncated = true;
            break;
        }
        let p = &*sys::path(name);
        if p.to_str().is_none_or(|s| s.chars().any(char::is_control))
            || p.components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            snap.partial = true;
            continue;
        }
        let text = match disk::load(root, p) {
            Err(_) if matches!(root.join(p).symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound) =>
            {
                continue;
            }
            Ok(text) if text.len() + size <= LIMIT => {
                size += text.len();
                Some(Arc::from(text))
            }
            _ => {
                snap.partial = true;
                None
            }
        };
        snap.files.insert(p.to_owned(), text);
    }
    snap
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Decision {
    Pending,
    Kept,
    Reverted,
}
#[derive(Clone)]
pub struct FileChange {
    pub path: PathBuf,
    pub before: Option<Text>,
    pub after: Option<Text>,
    pub blocks: Vec<Block>,
    pub added: usize,
    pub removed: usize,
    pub limited: bool,
}
#[derive(Default)]
pub struct Report {
    pub rows: Vec<FileChange>,
    pub partial: bool,
    pub available: bool,
    identity: Vec<u8>,
}
impl Snapshot {
    pub fn compare(self, after: Self) -> Report {
        let Some(identity) = self
            .identity
            .filter(|id| Some(id) == after.identity.as_ref())
        else {
            return Report::default();
        };
        let mut r = Report {
            available: true,
            partial: self.partial || after.partial,
            identity,
            ..Default::default()
        };
        let deadline = Instant::now() + Duration::from_millis(220);
        for p in self
            .files
            .keys()
            .chain(after.files.keys())
            .collect::<BTreeSet<_>>()
        {
            let a = self.files.get(p);
            let b = after.files.get(p);
            if (self.truncated && a.is_none())
                || (after.truncated && b.is_none())
                || matches!(a, Some(None))
                || matches!(b, Some(None))
                || a == b
            {
                continue;
            }
            if r.rows.len() >= 200 {
                r.partial = true;
                break;
            }
            let file = FileChange::plan(
                p.clone(),
                a.cloned().flatten(),
                b.cloned().flatten(),
                deadline,
            );
            r.partial |= file.limited;
            r.rows.push(file);
        }
        r
    }
}
impl Report {
    pub fn pending(&self) -> usize {
        self.rows.iter().filter(|f| f.pending() > 0).count()
    }
    pub fn identity(&self) -> Vec<u8> {
        self.identity.clone()
    }
    pub fn totals(&self) -> (usize, usize) {
        self.rows
            .iter()
            .fold((0, 0), |(a, b), f| (a + f.added, b + f.removed))
    }
    pub fn step(&self, file: usize, block: usize, forward: bool) -> Option<(usize, usize)> {
        let n = self.rows.len();
        let current = self.rows.get(file)?;
        if forward && block + 1 < current.blocks.len() {
            Some((file, block + 1))
        } else if !forward && block > 0 {
            Some((file, block - 1))
        } else if forward {
            Some(((file + 1) % n, 0))
        } else {
            let i = (file + n - 1) % n;
            Some((i, self.rows[i].blocks.len() - 1))
        }
    }
}
// All ranges refer to the immutable snapshots. Keep the line terminators in
// the edit script: a missing final LF, a blank line and CRLF are distinct.
#[derive(Clone, Debug)]
pub struct Block {
    pub old: Range<usize>,
    pub new: Range<usize>,
    pub decision: Decision,
}
impl FileChange {
    fn plan(path: PathBuf, before: Option<Text>, after: Option<Text>, deadline: Instant) -> Self {
        let mut f = Self {
            path,
            before,
            after,
            added: 0,
            removed: 0,
            blocks: vec![],
            limited: false,
        };
        let a: Vec<_> = f
            .before
            .as_deref()
            .unwrap_or("")
            .split_inclusive('\n')
            .collect();
        let b: Vec<_> = f
            .after
            .as_deref()
            .unwrap_or("")
            .split_inclusive('\n')
            .collect();
        let mut edits = Vec::new();
        let mut limited = a.len() + b.len() > 60000 || Instant::now() >= deadline;
        if !limited {
            for op in similar::capture_diff_slices_deadline(
                similar::Algorithm::Myers,
                &a,
                &b,
                Some(deadline),
            ) {
                let (tag, old, new) = op.as_tag_tuple();
                if tag == similar::DiffTag::Equal {
                    continue;
                }
                f.added += new.len();
                f.removed += old.len();
                edits.push(Block {
                    old,
                    new,
                    decision: Decision::Pending,
                });
            }
            limited = Instant::now() >= deadline
                || edits.len() > 300
                || f.added + f.removed > 1200
                || a.iter()
                    .chain(&b)
                    .any(|l| l.len() > 1200 || l.contains('\r') && !l.ends_with("\r\n"));
        }
        if edits.is_empty() || limited {
            // Fail closed rather than let a partial or timed-out edit script drive writes.
            if limited {
                f.added = 0;
                f.removed = 0;
            }
            edits = vec![Block {
                old: 0..a.len(),
                new: 0..b.len(),
                decision: Decision::Pending,
            }];
        }
        f.blocks = edits;
        f.limited = limited;
        f
    }
    pub fn pending(&self) -> usize {
        self.blocks
            .iter()
            .filter(|b| b.decision == Decision::Pending)
            .count()
    }
    pub fn reversible(&self) -> bool {
        self.before.is_some() && self.after.is_some() && !self.limited
    }
    pub fn verdict(&self) -> &'static str {
        if self.limited {
            "Limité"
        } else if self.pending() > 0 {
            "À revoir"
        } else if self.blocks.iter().all(|b| b.decision == Decision::Kept) {
            "Conservé"
        } else if self.blocks.iter().all(|b| b.decision == Decision::Reverted) {
            "Restauré"
        } else {
            "Mixte"
        }
    }
    // None means *only the still pending* blocks of this file.
    pub fn decide(&mut self, which: Option<usize>, value: Decision) -> bool {
        if self.limited
            || value == Decision::Pending
            || value == Decision::Reverted && !self.reversible()
        {
            return false;
        }
        let mut changed = false;
        for (i, b) in self.blocks.iter_mut().enumerate() {
            if b.decision == Decision::Pending && which.is_none_or(|k| k == i) {
                b.decision = value;
                changed = true;
            }
        }
        changed
    }
    fn materialize(&self) -> Result<String, String> {
        let (Some(a), Some(b)) = (&self.before, &self.after) else {
            return Err("Création ou suppression · lecture seule".into());
        };
        let a: Vec<_> = a.split_inclusive('\n').collect();
        let b: Vec<_> = b.split_inclusive('\n').collect();
        let mut out = String::new();
        let (mut i, mut j) = (0, 0);
        let invalid = || "Comparaison incohérente · restauration refusée".to_owned();
        for block in &self.blocks {
            let same = a.get(i..block.old.start).ok_or_else(invalid)?;
            if same != b.get(j..block.new.start).ok_or_else(invalid)? {
                return Err(invalid());
            }
            out.extend(same.iter().copied());
            let old = a.get(block.old.clone()).ok_or_else(invalid)?;
            let new = b.get(block.new.clone()).ok_or_else(invalid)?;
            out.extend(
                if block.decision == Decision::Reverted {
                    old
                } else {
                    new
                }
                .iter()
                .copied(),
            );
            (i, j) = (block.old.end, block.new.end);
        }
        if a[i..] != b[j..] {
            return Err(invalid());
        }
        out.extend(b[j..].iter().copied());
        Ok(out)
    }
    pub fn restore(&self, root: &Path, id: &[u8], which: Option<usize>) -> Result<String, String> {
        let mut next = self.clone();
        if !next.decide(which, Decision::Reverted) || repository(root)? != id {
            return Err("Dépôt ou décision modifiés · restauration refusée".into());
        }
        let expected = self.materialize()?;
        let result = next.materialize()?;
        disk::save(root, &self.path, &expected, &result)?;
        Ok(result)
    }
}
