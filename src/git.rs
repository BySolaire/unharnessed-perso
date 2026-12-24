//! Git review with explicit, index-only patch application. NUL-delimited paths, literal pathspecs, scoped to project.
use super::*;
use std::{
    io::Read,
    os::unix::ffi::OsStrExt,
    path::Path,
    process::{Command, Stdio},
};
#[derive(Clone, PartialEq, Debug)]
pub struct Change {
    path: PathBuf,
    index: bool,
    status: u8,
}
#[derive(Default)]
pub struct Review {
    identity: Vec<u8>,
    graph: String,
    remote: Option<String>,
    pub selected: Option<Change>,
    pub branch: String,
    pub rows: Vec<Change>,
    pub patch: String,
    pub error: Option<String>,
    pub catalog: Option<Result<crate::branches::Catalog, String>>,
}
pub(crate) fn git(root: &Path, args: &[&str], path: Option<&Path>) -> Result<Vec<u8>, String> {
    let mut cmd = command(root);
    cmd.args(args);
    if args.first() != Some(&"rev-parse") {
        cmd.arg("--").arg(path.unwrap_or(Path::new(".")));
    }
    output(cmd)
}

/// Do not inherit a parent shell's repository or index. Never run checkout hooks.
pub(crate) fn command(root: &Path) -> Command {
    let mut cmd = Command::new("/usr/bin/git");
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_PREFIX",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
    ] {
        cmd.env_remove(key);
    }
    cmd.current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args([
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "color.ui=false",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    cmd
}
pub(crate) fn output(mut cmd: Command) -> Result<Vec<u8>, String> {
    cmd.stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut data = vec![];
    let result = child
        .stdout
        .take()
        .unwrap()
        .take(524289)
        .read_to_end(&mut data);
    if data.len() > 524288 {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    result.map_err(|e| e.to_string())?;
    if data.len() > 524288 {
        return Err("Sortie Git supérieure à 512 Kio".into());
    }
    if !status.success() {
        return Err("Dépôt Git ou diff indisponible".into());
    }
    Ok(data)
}
fn status(bytes: &[u8]) -> Review {
    let mut result = Review::default();
    for row in bytes.split(|b| *b == 0) {
        if row.len() < 4 {
            continue;
        }
        if row.starts_with(b"## ") {
            result.branch = String::from_utf8_lossy(&row[3..]).into_owned();
            continue;
        }
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(&row[3..]));
        if path
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            continue;
        }
        for (i, &flag) in row[..2].iter().enumerate() {
            if flag == b' ' || i == 0 && flag == b'?' {
                continue;
            }
            result.rows.push(Change {
                path: path.clone(),
                index: i == 0,
                status: flag,
            })
        }
    }
    result.rows.sort_by_key(|r| !r.index);
    result
}
fn review(root: &Path, wanted: Option<Change>) -> Result<Review, String> {
    let mut r = status(&git(
        root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--branch",
            "--no-renames",
            "--untracked-files=all",
        ],
        None,
    )?);
    if !r.rows.is_empty() {
        let raw = git(root, &["rev-parse", "--show-prefix"], None)?;
        let prefix = Path::new(std::ffi::OsStr::from_bytes(
            raw.strip_suffix(b"\n").unwrap_or(&raw),
        ));
        for ch in &mut r.rows {
            ch.path = ch
                .path
                .strip_prefix(prefix)
                .map_err(|_| "Chemin Git hors projet")?
                .to_path_buf()
        }
    }
    r.selected = wanted
        .filter(|c| r.rows.contains(c))
        .or_else(|| r.rows.first().cloned());
    r.identity = crate::turn::repository(root)?;
    if let Some(c) = &r.selected {
        if c.status == b'?' {
            r.patch = "Nouveau fichier · ouvrir pour lire".into()
        } else {
            let mut args = vec![
                "diff",
                "--no-ext-diff",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "--full-index",
                "--no-textconv",
                "--no-color",
                "--no-renames",
            ];
            if c.index {
                args.push("--cached")
            }
            match git(root, &args, Some(&c.path)) {
                Ok(data) => r.patch = String::from_utf8_lossy(&data).into_owned(),
                Err(e) => r.patch = e,
            }
        }
    }
    Ok(r)
}
impl Chat {
    pub fn refresh(&mut self) {
        self.read_facts();
        if self.dock.tab != dock::Tab::Git {
            return;
        }
        let root = self.path.clone();
        let wanted = self.git.selected.clone();
        let (tx, rx) = channel();
        self.changes = Some(rx);
        std::thread::spawn(move || {
            let mut result = review(&root, wanted).unwrap_or_else(|e| Review {
                error: Some(e),
                ..Default::default()
            });
            (result.graph, result.remote) = repo_metadata(&root);
            result.catalog = Some(crate::branches::catalog(&root));
            let _ = tx.send(result);
        });
    }
}
pub(crate) fn counts(s: &str) -> (usize, usize) {
    let mut hunks = false;
    let (mut plus, mut minus) = (0, 0);
    for l in s.lines() {
        if l.starts_with("@@") {
            hunks = true
        }
        if hunks {
            plus += l.starts_with('+') as usize;
            minus += l.starts_with('-') as usize
        }
    }
    (plus, minus)
}
impl Desk {
    pub fn repo_view(&self, c: &Chat, cx: &mut Context<Self>) -> Div {
        let g = &c.git;
        let mut body = col().flex_1().min_h_0().gap_2();
        if let Some(e) = &g.error {
            return body.child(label(e.clone()));
        }
        body = body.child(
            row()
                .gap_2()
                .child(ui::icon("branch6", 15.))
                .child(
                    label(g.branch.clone())
                        .flex_1()
                        .truncate()
                        .text_color(rgb(ICE)),
                )
                .child(label(if c.changes.is_some() {
                    "Lecture…".into()
                } else {
                    format!("{} entrées", g.rows.len())
                })),
        );
        let mut tools = row().gap_1().flex_shrink_0().id("git-tools");
        tools = tools.child(icon_btn("Graphe", "branch6", ICE).on_click(cx.listener(
            |s, _, _, cx| {
                let st = &mut s.chats[s.index].review;
                st.graph = !st.graph;
                cx.notify()
            },
        )));
        if g.rows.iter().any(|x| x.index) {
            tools = tools.child(
                btn("Commit IA")
                    .px_1()
                    .tooltip(|_, cx| {
                        cx.new(|_| ui::Tip("Préparer une demande dans le brouillon, sans envoyer"))
                            .into()
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.suggest_commit(w, cx))),
            )
        }
        if let Some(url) = &g.remote {
            for (title, tail) in [("PR ↗", "pulls"), ("+ PR ↗", "compare")] {
                let target = format!("{url}/{tail}");
                tools = tools.child(
                    btn(title)
                        .px_1()
                        .on_click(move |_, _, cx| cx.open_url(&target)),
                )
            }
        }
        body = body.child(tools);
        if c.review.graph {
            let mut rows = col()
                .id("git-log")
                .flex_1()
                .min_h_0()
                .overflow_scroll()
                .font_family("Menlo")
                .text_size(px(12.))
                .line_height(px(21.))
                .whitespace_nowrap();
            for l in g.graph.lines() {
                rows = rows.child(
                    div()
                        .flex_shrink_0()
                        .text_color(rgb(if l.contains("HEAD") { ICE } else { 0xd6d6d9 }))
                        .child(l.to_owned()),
                )
            }
            return body
                .child(label("Historique local · 60 commits maximum"))
                .child(rows);
        }
        if g.rows.is_empty() {
            return body.when(c.changes.is_none(), |d| {
                d.child(label("Aucune modification dans le projet"))
            });
        }
        let mut entries = col()
            .id("changes")
            .max_h(px(130.))
            .overflow_y_scroll()
            .flex_shrink_0();
        for (i, ch) in g.rows.iter().take(500).enumerate() {
            let target = ch.clone();
            let selected = Some(ch) == g.selected.as_ref();
            entries = entries.child(
                row()
                    .id(("git-row", i))
                    .rounded_md()
                    .h(px(26.))
                    .px_2()
                    .gap_2()
                    .cursor_pointer()
                    .flex_shrink_0()
                    .when(selected, |d| d.bg(rgb(0x323539)))
                    .hover(|d| d.bg(rgb(0x28313c)))
                    .child(label((ch.status as char).to_string()).text_color(rgb(
                        if ch.status == b'D' {
                            0xffaaa9
                        } else {
                            0x9bdac4
                        },
                    )))
                    .child(icons::path(&ch.path, 15.))
                    .child(
                        label(ch.path.display().to_string())
                            .truncate()
                            .flex_1()
                            .text_color(rgb(0xe0e0e4)),
                    )
                    .child(label(if ch.index {
                        "Index"
                    } else if ch.status == b'?' {
                        "Nouveau"
                    } else {
                        "Travail"
                    }))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let c = &mut s.chats[s.index];
                        c.git.selected = Some(target.clone());
                        c.git.patch.clear();
                        c.refresh();
                        cx.notify()
                    })),
            )
        }
        body = body.child(entries).when(g.rows.len() > 500, |d| {
            d.child(label("Liste limitée à 500 entrées"))
        });
        let Some(current) = &g.selected else {
            return body;
        };
        let path = current.path.clone();
        let (plus, minus) = counts(&g.patch);
        let head = row()
            .gap_2()
            .child(label(format!("+{plus}")).text_color(rgb(0x96ddb8)))
            .child(label(format!("−{minus}")).text_color(rgb(0xf2a4a4)))
            .child(icons::path(&path, 15.))
            .child(label(path.display().to_string()).truncate().flex_1())
            .when(current.status != b'D', |d| {
                d.child(
                    icon_btn("Ouvrir", "external", DIM)
                        .on_click(cx.listener(move |s, _, w, cx| s.open_code(path.clone(), w, cx))),
                )
            });
        let enabled = c.changes.is_none() && !c.review.busy && stageable(current, &g.patch);
        let head = head.when(enabled, |d| {
            d.child(
                btn(if current.index {
                    "Désindexer…"
                } else {
                    "Indexer…"
                })
                .px_1()
                .text_color(rgb(ICE))
                .on_click(cx.listener(|s, _, w, cx| s.stage_change(None, w, cx))),
            )
        });
        patch(
            body.child(head),
            &g.patch,
            enabled && current.status == b'M',
            current.index,
            cx,
        )
    }
}
fn patch(body: Div, patch: &str, enabled: bool, index: bool, cx: &mut Context<Desk>) -> Div {
    let mut lines = col()
        .id("patch")
        .flex_1()
        .min_h_0()
        .bg(rgb(0x0e1115))
        .rounded_lg()
        .overflow_scroll()
        .font_family("Menlo")
        .text_size(px(12.))
        .line_height(px(19.))
        .whitespace_nowrap();
    let mut number = 0;
    let mut in_patch = false;
    let mut location = None;
    for l in patch.lines().take(1200) {
        if l.starts_with("@@ ") {
            if enabled {
                let k = number;
                number += 1;
                lines = lines.child(
                    row().id(("git-hunk", k)).flex_shrink_0().gap_2().child(
                        btn(if index {
                            "Désindexer ce bloc…"
                        } else {
                            "Indexer ce bloc…"
                        })
                        .text_color(rgb(ICE))
                        .on_click(cx.listener(move |s, _, w, cx| s.stage_change(Some(k), w, cx))),
                    ),
                )
            }
            in_patch = true;
            let mut fields = l.split_ascii_whitespace().skip(1);
            let mut parse = || {
                fields
                    .next()?
                    .get(1..)?
                    .split(',')
                    .next()?
                    .parse::<usize>()
                    .ok()
            };
            location = parse().zip(parse());
        }
        if !in_patch
            && (l.starts_with("diff --")
                || l.starts_with("index ")
                || l.starts_with("--- ")
                || l.starts_with("+++ "))
        {
            continue;
        }
        let (bg, fg) = match l.as_bytes().first() {
            Some(b'+') => (0x20332e, 0xa0eac9),
            Some(b'-') => (0x382629, 0xf5aaaa),
            Some(b'@') => (0x223039, ICE),
            _ => (0x0e1115, 0xcacacf),
        };
        let gutter = if let Some((a, b)) = location.as_mut() {
            match l.as_bytes().first() {
                Some(b'-') => {
                    let s = format!("{a:>4}     ");
                    *a += 1;
                    s
                }
                Some(b'+') => {
                    let s = format!("     {b:>4}");
                    *b += 1;
                    s
                }
                Some(b' ') => {
                    let s = format!("{a:>4} {b:>4}");
                    *a += 1;
                    *b += 1;
                    s
                }
                _ => String::new(),
            }
        } else {
            String::new()
        };
        lines = lines.child(
            row()
                .gap_2()
                .when(!gutter.is_empty(), |r| {
                    r.child(
                        div()
                            .flex_shrink_0()
                            .text_color(rgb(0x83878e))
                            .child(gutter),
                    )
                })
                .flex_shrink_0()
                .px_2()
                .min_h(px(19.))
                .bg(rgb(bg))
                .text_color(rgb(fg))
                .child(
                    div()
                        .flex_shrink_0()
                        .child(l.chars().take(1200).collect::<String>()),
                ),
        );
    }
    body.child(lines).when(
        patch.lines().count() > 1200 || patch.lines().any(|l| l.chars().count() > 1200),
        |d| {
            d.child(label(
                "Diff tronqué · limite de 1 200 lignes ou caractères par ligne",
            ))
        },
    )
}
#[cfg(test)]
mod tests {
    use super::{Command, Path, counts, review, status};
    #[test]
    fn nested_project_literal_paths() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let dir = r.join("app");
        std::fs::create_dir(&dir).unwrap();
        let run = |args: &[&str]| {
            assert!(
                Command::new("/usr/bin/git")
                    .current_dir(r)
                    .env("GIT_CONFIG_GLOBAL", "/dev/null")
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .args(args)
                    .output()
                    .unwrap()
                    .status
                    .success()
            )
        };
        run(&["init", "-q"]);
        let p = dir.join("[test] file");
        std::fs::write(&p, "first\n").unwrap();
        std::fs::write(r.join("outside"), "other").unwrap();
        run(&["add", "app"]);
        std::fs::write(&p, "second\n").unwrap();
        let a = review(&dir, None).unwrap();
        assert_eq!(a.rows.len(), 2);
        assert_eq!(a.rows[0].path, Path::new("[test] file"));
        assert!(a.patch.contains("+first"));
        let b = review(&dir, Some(a.rows[1].clone())).unwrap();
        assert!(b.patch.contains("+second"));
    }
    #[test]
    fn separate_index_and_working_tree() {
        let r = status(b"## main\0MM foo name\0?? a\nb\0 D missing\0");
        assert_eq!(r.rows.len(), 4);
        assert!(r.rows[0].index);
        assert!(!r.rows[1].index);
        assert_eq!(r.rows[2].path, Path::new("a\nb"));
        assert_eq!(counts("--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new\n"), (1, 1));
    }
}

// A stage request always carries the complete original bytes, never a rendered patch.
fn stageable(c: &Change, src: &str) -> bool {
    matches!(c.status, b'M' | b'A' | b'D')
        && c.path
            .to_str()
            .is_some_and(|p| !p.chars().any(char::is_control))
        && src.starts_with("diff --git ")
        && src.lines().filter(|l| l.starts_with("diff --git ")).count() == 1
        && src.lines().any(|l| l.starts_with("@@ "))
        && !src.lines().any(|l| {
            l.contains("160000") && l.starts_with("index ")
                || l.starts_with("old mode ")
                || l.starts_with("new mode ")
                || l.chars().count() > 1200
        })
        && src.lines().count() <= 1200
        && !src.contains(['\0', '\u{fffd}'])
}
fn hunk(src: &str, which: Option<usize>) -> Option<String> {
    let Some(i) = which else {
        return Some(src.into());
    };
    let starts = src
        .match_indices("\n@@ ")
        .map(|(i, _)| i + 1)
        .collect::<Vec<_>>();
    let start = *starts.get(i)?;
    Some(format!(
        "{}{}",
        &src[..starts[0]],
        &src[start..starts.get(i + 1).copied().unwrap_or(src.len())]
    ))
}
fn stage(
    root: &Path,
    change: &Change,
    src: &str,
    id: &[u8],
    which: Option<usize>,
) -> Result<(), String> {
    use std::io::Write;
    if !stageable(change, src)
        || (which.is_some() && change.status != b'M')
        || id.is_empty()
        || crate::turn::repository(root)? != id
    {
        return Err("Comparaison ou dépôt non valide".into());
    }
    let now = review(root, Some(change.clone()))?;
    if now.selected.as_ref() != Some(change) || now.patch != src || now.identity != id {
        return Err("Le diff a changé · actualise le dépôt".into());
    }
    let patch = hunk(src, which).ok_or("Bloc absent")?;
    let mut tmp = tempfile::tempfile().map_err(|e| e.to_string())?;
    tmp.write_all(patch.as_bytes()).map_err(|e| e.to_string())?;
    use std::io::Seek;
    tmp.rewind().map_err(|e| e.to_string())?;
    let mut cmd = command(root);
    cmd.args(["apply", "--cached", "--whitespace=nowarn"]);
    if change.index {
        cmd.arg("--reverse");
    }
    cmd.stdin(tmp).stdout(Stdio::null());
    if cmd.status().is_ok_and(|s| s.success()) {
        Ok(())
    } else {
        Err("Index inchangé · bloc non applicable".into())
    }
}
fn github(url: &str) -> Option<String> {
    let raw = url.trim();
    let path = raw
        .strip_prefix("https://github.com/")
        .or_else(|| raw.strip_prefix("git@github.com:"))
        .or_else(|| raw.strip_prefix("ssh://git@github.com/"))?;
    let path = path.strip_suffix(".git").unwrap_or(path);
    let valid = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    let (a, b) = path.split_once('/')?;
    (valid(a) && valid(b)).then(|| format!("https://github.com/{a}/{b}"))
}
fn repo_metadata(root: &Path) -> (String, Option<String>) {
    let mut log = command(root);
    log.args([
        "log",
        "--graph",
        "-n",
        "60",
        "--all",
        "--decorate=short",
        "--format=%h %d %s",
        "--no-color",
    ]);
    let graph = output(log)
        .map(|s| {
            String::from_utf8_lossy(&s)
                .lines()
                .take(120)
                .map(|l| {
                    l.chars()
                        .filter(|c| !c.is_control())
                        .take(200)
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let mut remote = command(root);
    remote.args(["remote", "get-url", "origin"]);
    let url = output(remote)
        .ok()
        .and_then(|b| github(std::str::from_utf8(&b).ok()?));
    (graph, url)
}
impl Desk {
    fn stage_change(&mut self, which: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let idx = self.index;
        let c = &self.chats[idx];
        let g = &c.git;
        let Some(change) = g.selected.clone() else {
            return;
        };
        let root = c.path.clone();
        if self.confirming
            || c.changes.is_some()
            || !stageable(&change, &g.patch)
            || self.chats.iter().any(|x| {
                x.review.busy
                    || x.path == root
                        && (x.run.start.is_some()
                            || x.queue.automatic()
                            || x.dock.book.protects(&change.path, cx))
            })
        {
            self.chats[idx].review.notice = Some(("Opération ou brouillon en cours".into(), true));
            cx.notify();
            return;
        }
        let patch = g.patch.clone();
        let id = g.identity.clone();
        let verb = if change.index {
            "Désindexer"
        } else {
            "Indexer"
        };
        let what = which.map_or("le fichier".into(), |i| format!("le bloc {}", i + 1));
        let prompt = w.prompt(
            PromptLevel::Warning,
            &format!("{verb} {what} ?"),
            Some(&format!(
                "{} · Seul l’index Git sera modifié. Aucun commit.",
                change.path.display()
            )),
            &[PromptButton::cancel("Annuler"), PromptButton::new(verb)],
            cx,
        );
        self.chats[idx].review.busy = true;
        cx.notify();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |desk, cx| {
            let result = if prompt.await == Ok(1) {
                Some(
                    bg.spawn(async move { stage(&root, &change, &patch, &id, which) })
                        .await,
                )
            } else {
                None
            };
            let _ = desk.update(cx, |s, cx| {
                let c = &mut s.chats[idx];
                c.review.busy = false;
                if let Some(res) = result {
                    c.review.notice = Some(match res {
                        Ok(()) => ("Index mis à jour · fichiers inchangés".into(), false),
                        Err(e) => (e, true),
                    });
                    c.refresh()
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn suggest_commit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.chats[self.index];
        let prompt = "Propose uniquement un message de commit Conventional Commits pour les modifications déjà indexées. Consulte git diff --cached en lecture seule. Ne modifie rien, ne lance ni commit ni push.";
        if c.editor.update(cx, |e, cx| e.append_review(prompt, w, cx)) {
            c.queue.pause();
            c.review.notice = Some((
                "Consigne ajoutée au brouillon · relis avant l’envoi".into(),
                false,
            ));
            w.focus(&c.editor.focus_handle(cx));
        }
        cx.notify()
    }
}

#[cfg(test)]
mod staging_tests {
    use super::{command, github, output, review, stage};
    #[test]
    fn safe_remote() {
        assert_eq!(
            github("git@github.com:a/b.git").as_deref(),
            Some("https://github.com/a/b")
        );
        for bad in [
            "https://abc@github.com/a/b",
            "https://github.com/../x",
            "https://github.com.evil/a/b",
            "file:///x",
        ] {
            assert!(github(bad).is_none())
        }
    }
    #[test]
    fn two_blocks_preserve_worktree() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        let f = p.join("file");
        let run = |args: &[&str]| {
            let mut cmd = command(p);
            cmd.args(args);
            output(cmd).unwrap()
        };
        run(&["init", "-q"]);
        let original = "a\n1\n2\n3\n4\n5\n6\n7\n8\nz\n";
        std::fs::write(&f, original).unwrap();
        run(&["add", "file"]);
        let new = original.replace('a', "A").replace('z', "Z");
        std::fs::write(&f, &new).unwrap();
        let g = review(p, None).unwrap();
        let c = g.rows.iter().find(|c| !c.index).unwrap();
        let r = review(p, Some(c.clone())).unwrap();
        assert_eq!(r.patch.matches("\n@@ ").count(), 2);
        stage(p, c, &r.patch, &r.identity, Some(1)).unwrap();
        assert_eq!(
            run(&["show", ":file"]),
            original.replace('z', "Z").as_bytes()
        );
        assert_eq!(std::fs::read_to_string(&f).unwrap(), new);
        assert!(stage(p, c, &r.patch, &r.identity, None).is_err());
    }
}
