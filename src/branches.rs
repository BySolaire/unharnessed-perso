//! Local ref operations only. No checkout, reset or clean in the source directory.
use crate::git::{command, output};
use crate::sys;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};
#[derive(Default, Clone)]
pub struct Catalog {
    pub head: String,
    pub branches: Vec<String>,
    pub trees: Vec<(PathBuf, String)>,
    pub base: PathBuf,
    pub repo: PathBuf,
}
fn run(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut cmd = command(root);
    cmd.args(args);
    output(cmd)
}
fn path_line(raw: &[u8]) -> PathBuf {
    sys::path(raw.strip_suffix(b"\n").unwrap_or(raw))
}
pub fn catalog(root: &Path) -> Result<Catalog, String> {
    let base = path_line(&run(root, &["rev-parse", "--show-toplevel"])?);
    let repo = path_line(&run(root, &["rev-parse", "--absolute-git-dir"])?);
    let head = String::from_utf8_lossy(
        &run(root, &["rev-parse", "--verify", "HEAD^{commit}"])
            .map_err(|_| "Crée un premier commit avant de créer une branche.")?,
    )
    .trim()
    .to_owned();
    if ![40, 64].contains(&head.len()) || !head.bytes().all(|v| v.is_ascii_hexdigit()) {
        return Err("Révision Git invalide".into());
    }
    let raw = run(
        root,
        &["for-each-ref", "--format=%(refname:lstrip=2)", "refs/heads"],
    )?;
    let branches = String::from_utf8_lossy(&raw)
        .lines()
        .map(str::to_owned)
        .collect();
    let data = run(root, &["worktree", "list", "--porcelain", "-z"])?;
    let mut trees = vec![];
    for field in data.split(|b| *b == 0) {
        if let Some(p) = field.strip_prefix(b"worktree ") {
            trees.push((sys::path(p), "HEAD détachée".to_string()))
        } else if let Some(b) = field.strip_prefix(b"branch refs/heads/") {
            if let Some(last) = trees.last_mut() {
                last.1 = String::from_utf8_lossy(b).into_owned()
            }
        }
    }
    Ok(Catalog {
        base,
        repo,
        head,
        branches,
        trees,
    })
}
pub fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 96
        && name != "HEAD"
        && name != "@"
        && !name.starts_with('-')
        && !name.starts_with('/')
        && !name.ends_with('/')
        && !name.contains("//")
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
        && name
            .split('/')
            .all(|s| !s.starts_with('.') && !s.ends_with('.') && !s.ends_with(".lock"))
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Branch,
    Tree,
    Existing,
}
pub fn create(
    root: &Path,
    source: &Catalog,
    mode: Mode,
    name: &str,
) -> Result<Option<PathBuf>, String> {
    if !valid(name) {
        return Err("Nom invalide · exemple : feature/revue".into());
    }
    let now = catalog(root)?;
    if now.head != source.head || now.base != source.base || now.repo != source.repo {
        return Err("La révision a changé · actualise avant de créer.".into());
    }
    if mode == Mode::Existing {
        if !source.branches.iter().any(|b| b == name)
            || !now.branches.iter().any(|b| b == name)
            || now.trees.iter().any(|(_, b)| b == name)
        {
            return Err("Branche absente ou déjà ouverte dans un worktree".into());
        }
    } else if now.branches.iter().any(|b| b.eq_ignore_ascii_case(name)) {
        return Err("Cette branche existe déjà.".into());
    }
    run(root, &["check-ref-format", "--branch", name])
        .map_err(|_| "Nom de branche refusé par Git")?;
    if mode == Mode::Branch {
        run(root, &["branch", "--no-track", "--", name, &source.head])
            .map_err(|_| "Branche non créée · vérifie le nom et les droits.")?;
        return Ok(None);
    }
    let parent = now.base.parent().ok_or("Dossier parent indisponible")?;
    let slug = format!(
        "{}-{}-",
        now.base.file_name().unwrap_or_default().to_string_lossy(),
        name.replace('/', "-")
    );
    let tree = tempfile::Builder::new()
        .prefix(&slug)
        .tempdir_in(parent)
        .map_err(|_| "Impossible de réserver un dossier voisin.")?
        .keep();
    // The directory is exclusively reserved; never recursively remove it, even on failure.
    let mut cmd = command(root);
    cmd.args(["worktree", "add", "--quiet"]);
    if mode == Mode::Existing {
        cmd.arg("--").arg(&tree).arg(name);
    } else {
        cmd.args(["-b", name, "--"]).arg(&tree).arg(&now.head);
    }
    cmd.stdout(Stdio::null());
    if !cmd.status().is_ok_and(|s| s.success()) {
        let _ = std::fs::remove_dir(&tree);
        return Err(format!(
            "Création incomplète · vérifie la branche et {}",
            tree.display()
        ));
    }
    Ok(Some(tree))
}

/// A worktree for a copy of a thread, on a branch named after it. Returns the
/// same subfolder of the project as `path`.
pub fn beside(path: &Path, title: &str) -> Result<PathBuf, String> {
    let source = catalog(path)?;
    let slug = crate::team::slug(title);
    let stem = format!("fil/{}", if slug.is_empty() { "copie" } else { &slug });
    let taken = |name: &str| source.branches.iter().any(|b| b.eq_ignore_ascii_case(name));
    let mut name = stem.clone();
    let mut n = 1;
    while taken(&name) {
        n += 1;
        name = format!("{stem}-{n}");
    }
    let tree = create(path, &source, Mode::Tree, &name)?.ok_or("Worktree absent")?;
    let inside = path
        .canonicalize()
        .and_then(|p| Ok((p, source.base.canonicalize()?)))
        .ok()
        .and_then(|(p, base)| p.strip_prefix(base).map(Path::to_owned).ok())
        .filter(|inside| !inside.as_os_str().is_empty())
        .map(|inside| tree.join(inside));
    Ok(inside.filter(|p| p.is_dir()).unwrap_or(tree))
}

#[cfg(test)]
mod tests {
    use super::{Mode, beside, catalog, create, valid};
    use crate::turn::capture;
    use std::{
        fs,
        path::{Path, PathBuf},
    };
    fn git(root: &Path, args: &[&str]) -> Vec<u8> {
        let out = crate::sys::command(crate::sys::git())
            .current_dir(root)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=Tester",
                "-c",
                "user.email=test@example.org",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out.stderr);
        out.stdout
    }
    fn repo() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let p = crate::sys::real(t.path()).join("Project with spaces");
        fs::create_dir(&p).unwrap();
        git(&p, &["init", "-q", "-b", "main"]);
        fs::write(p.join("file"), "initial\n").unwrap();
        git(&p, &["add", "file"]);
        git(&p, &["commit", "-qm", "initial"]);
        (t, p)
    }
    #[test]
    fn ref_names() {
        for s in [
            "../origin",
            "--force",
            "feat/../x",
            "a//b",
            "HEAD",
            "x.lock",
            "/a",
            "a/",
            "x\ny",
            "foo bar",
            "@{-1}",
            "",
            "a.",
        ] {
            assert!(!valid(s), "{s}")
        }
        assert!(valid("feat/UI-1.2"));
    }
    #[test]
    fn local_branch_no_checkout_or_overwrite() {
        let (_t, p) = repo();
        fs::write(p.join("file"), "dirty").unwrap();
        let c = catalog(&p).unwrap();
        assert_eq!(c.trees[0].1, "main");
        assert!(create(&p, &c, Mode::Branch, "fix/test").unwrap().is_none());
        assert!(create(&p, &c, Mode::Branch, "fix/test").is_err());
        assert!(create(&p, &c, Mode::Tree, "MAIN").is_err());
        assert_eq!(git(&p, &["branch", "--show-current"]), b"main\n");
        assert_eq!(fs::read(p.join("file")).unwrap(), b"dirty");
    }
    #[test]
    fn a_copied_thread_gets_a_free_branch_and_its_subfolder() {
        let (_t, p) = repo();
        fs::create_dir(p.join("app")).unwrap();
        fs::write(p.join("app/a"), "a").unwrap();
        git(&p, &["add", "app"]);
        git(&p, &["commit", "-qm", "app"]);
        let one = beside(&p.join("app"), "Réparer l’écran !").unwrap();
        assert!(one.ends_with("app") && one.join("a").is_file());
        let two = beside(&p, "Réparer l’écran !").unwrap();
        assert!(two.join("app/a").is_file() && two != one);
        let names = catalog(&p).unwrap().branches;
        assert!(names.iter().any(|b| b == "fil/reparer-l-ecran"));
        assert!(names.iter().any(|b| b == "fil/reparer-l-ecran-2"));
    }
    #[test]
    fn worktree_is_from_commit_only() {
        let (t, p) = repo();
        fs::write(p.join("file"), "staged").unwrap();
        git(&p, &["add", "file"]);
        fs::write(p.join("local"), "extra").unwrap();
        let c = catalog(&p).unwrap();
        let tree = create(&p, &c, Mode::Tree, "feature/isolated")
            .unwrap()
            .unwrap();
        assert!(tree.starts_with(crate::sys::real(t.path())));
        assert_eq!(fs::read(tree.join("file")).unwrap(), b"initial\n");
        assert!(!tree.join("local").exists());
        assert_eq!(git(&p, &["show", ":file"]), b"staged");
        let all = catalog(&tree).unwrap();
        assert!(
            all.trees
                .contains(&(tree.clone(), "feature/isolated".into()))
        );
        assert!(all.trees.contains(&(p, "main".into())));
    }
    #[test]
    fn changed_head_refuses_creation() {
        let (_t, p) = repo();
        let cat = catalog(&p).unwrap();
        git(&p, &["commit", "--allow-empty", "-qm", "after"]);
        assert!(create(&p, &cat, Mode::Tree, "stale").is_err());
        assert_eq!(catalog(&p).unwrap().branches, ["main"]);
    }
    #[test]
    fn restore_before_prompt_not_head_or_index() {
        let (_t, p) = repo();
        let f = p.join("file");
        fs::write(&f, "staged\n").unwrap();
        git(&p, &["add", "file"]);
        fs::write(&f, "user edit\n").unwrap();
        let before = capture(&p);
        fs::write(&f, "agent edit\n").unwrap();
        let report = before.compare(capture(&p));
        assert_eq!(report.pending(), 1);
        let row = &report.rows[0];
        assert_eq!(report.totals(), (1, 1));
        assert_eq!(row.blocks.len(), 1);
        row.restore(&p, &report.identity(), None).unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"user edit\n");
        assert_eq!(git(&p, &["show", ":file"]), b"staged\n");
        assert!(row.restore(&p, &report.identity(), None).is_err());
    }
    #[test]
    fn late_edits_and_branch_switch_are_protected() {
        let (_t, p) = repo();
        let f = p.join("file");
        let before = capture(&p);
        fs::write(&f, "agent").unwrap();
        let r = before.compare(capture(&p));
        fs::write(&f, "other").unwrap();
        assert!(r.rows[0].restore(&p, &r.identity(), None).is_err());
        assert_eq!(fs::read(&f).unwrap(), b"other");
        fs::write(&f, "agent").unwrap();
        git(&p, &["switch", "-qc", "other"]);
        assert!(r.rows[0].restore(&p, &r.identity(), None).is_err());
    }
    #[test]
    fn additions_deletions_and_exclusions() {
        let (_t, p) = repo();
        fs::write(p.join(".gitignore"), "ignored\n").unwrap();
        let before = capture(&p);
        fs::write(p.join("ignored"), "secret").unwrap();
        fs::write(p.join("new"), "new\n").unwrap();
        fs::write(p.join("binary"), b"\0ab").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(p.join("new"), p.join("link")).unwrap();
        fs::remove_file(p.join("file")).unwrap();
        let r = before.compare(capture(&p));
        assert_eq!(r.pending(), 2);
        assert!(r.partial);
        for row in &r.rows {
            assert!(!row.reversible());
            assert!(row.restore(&p, &r.identity(), None).is_err())
        }
        assert!(p.join("new").exists());
        assert!(!p.join("file").exists());
    }
    #[test]
    fn nested_review_is_scoped() {
        let (_t, p) = repo();
        let dir = p.join("inner");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("[x] file"), "before").unwrap();
        let b = capture(&dir);
        fs::write(p.join("file"), "outside").unwrap();
        fs::write(dir.join("[x] file"), "after").unwrap();
        let r = b.compare(capture(&dir));
        assert_eq!(r.pending(), 1);
        assert_eq!(r.rows[0].path, Path::new("[x] file"));
    }

    #[test]
    fn selective_restore_and_index() {
        use crate::turn::Decision::*;
        let (_t, p) = repo();
        let f = p.join("file");
        fs::write(&f, "staged").unwrap();
        git(&p, &["add", "file"]);
        fs::write(&f, "⚡\r\nA\r\nx\r\nB\r\ny\r\nC").unwrap();
        let before = capture(&p);
        fs::write(&f, "⚡\r\na\r\nx\r\ny\r\nc\r\n").unwrap();
        let mut r = before.compare(capture(&p));
        let id = r.identity();
        assert_eq!(r.totals(), (2, 3));
        assert_eq!(r.step(0, 0, false), Some((0, 2)));
        let row = &mut r.rows[0];
        assert_eq!(row.blocks.len(), 3);
        assert!(row.decide(Some(0), Kept));
        assert_eq!(
            row.restore(&p, &id, Some(1)).unwrap(),
            "⚡\r\na\r\nx\r\nB\r\ny\r\nc\r\n"
        );
        assert!(row.decide(Some(1), Reverted));
        assert_eq!(
            row.restore(&p, &id, None).unwrap(),
            "⚡\r\na\r\nx\r\nB\r\ny\r\nC"
        );
        assert_eq!(git(&p, &["show", ":file"]), b"staged");
        fs::write(&f, "outside").unwrap();
        assert!(row.restore(&p, &id, None).is_err());
        assert_eq!(fs::read(&f).unwrap(), b"outside");
    }
    #[test]
    fn limited_never_writes() {
        let (_t, p) = repo();
        let snap = capture(&p);
        let f = p.join("file");
        fs::write(&f, "x".repeat(1300)).unwrap();
        let r = snap.compare(capture(&p));
        assert!(r.partial && r.rows[0].limited);
        assert!(r.rows[0].restore(&p, &r.identity(), None).is_err());
    }
    #[test]
    fn existing_isolated_worktree() {
        let (_t, p) = repo();
        let cat = catalog(&p).unwrap();
        create(&p, &cat, Mode::Branch, "feature/local").unwrap();
        let cat = catalog(&p).unwrap();
        let path = create(&p, &cat, Mode::Existing, "feature/local")
            .unwrap()
            .unwrap();
        assert_eq!(
            git(&path, &["branch", "--show-current"]),
            b"feature/local\n"
        );
        assert!(create(&p, &cat, Mode::Existing, "feature/local").is_err());
        assert_eq!(git(&p, &["branch", "--show-current"]), b"main\n");
    }
}
