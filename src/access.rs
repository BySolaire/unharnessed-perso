//! What an agent may write. The CLI has no such setting: macOS itself refuses,
//! for the agent and everything it starts. A guard rail against mistakes, not a
//! prison: the network stays open and the files stay readable.
use super::*;
use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Read,
    Project,
    /// How the CLI runs on its own.
    #[default]
    Full,
}
const AMBER: u32 = 0xf2a55c;
impl Access {
    /// Windows has no equivalent of the sandbox of macOS: only offer what holds.
    pub const ALL: &[Self] = if sys::WINDOWS {
        &[Self::Full]
    } else {
        &[Self::Read, Self::Project, Self::Full]
    };
    pub fn label(self) -> &'static str {
        match self {
            Self::Read => "Lecture seule",
            Self::Project => "Projet",
            Self::Full => "Accès complet",
        }
    }
    fn explain(self) -> &'static str {
        match self {
            Self::Read => "Lit et répond, sans modifier tes fichiers",
            Self::Project => "Modifie seulement le dossier de ce fil",
            Self::Full => "Modifie tout ce que tu peux modifier",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Self::Read => "book",
            Self::Project => "shield",
            Self::Full => "shield-off",
        }
    }
    fn ink(self) -> u32 {
        if self == Self::Full { AMBER } else { DIM }
    }
    /// Without this, an agent takes a refusal for a bug and looks for a way out.
    pub fn brief(self) -> &'static str {
        match self {
            Self::Read => {
                "\n\nThe user gave you read-only access: macOS refuses every write outside temporary folders. Do not work around it. If a change is needed, describe it and tell the user to change the access next to the reasoning effort."
            }
            Self::Project => {
                "\n\nThe user limited your writes to the working directory: macOS refuses them elsewhere, except in temporary folders and package caches. Do not work around it. If a write elsewhere is needed, tell the user to change the access next to the reasoning effort."
            }
            Self::Full => "",
        }
    }
    /// The last matching rule wins. Folders are parameters, never pasted in the
    /// profile, so that no name can change its meaning.
    fn profile(self, folders: &[(String, PathBuf)]) -> String {
        let mut rules = String::from(
            "(version 1)(allow default)(deny file-write*)(allow file-write* (subpath \"/dev\") (subpath \"/private/tmp\") (subpath \"/private/var/tmp\") (subpath \"/private/var/folders\"))",
        );
        for (name, _) in folders {
            // A project may itself be in a temporary folder.
            let verb = if name == "PROJECT" && self == Self::Read {
                "deny"
            } else {
                "allow"
            };
            rules.push_str(&format!(
                "({verb} file-write* (subpath (param \"{name}\")))"
            ));
        }
        rules
    }
    fn folders(self, dir: &Path, home: &Path) -> Vec<(String, PathBuf)> {
        let real = |p: PathBuf| p.canonicalize().unwrap_or(p);
        let mut out = vec![("PROJECT".to_owned(), real(dir.to_owned()))];
        if self == Self::Project {
            let caches = [
                "Library/Caches",
                ".cache",
                ".npm",
                ".cargo/registry",
                ".cargo/git",
                ".cargo/.package-cache",
                ".cargo/.package-cache-mutate",
                ".cargo/.global-cache",
            ];
            let caches = caches.into_iter().map(|c| home.join(c));
            for (i, p) in repository(dir).into_iter().chain(caches).enumerate() {
                out.push((format!("MORE{i}"), real(p)))
            }
        }
        // Last: the CLI must save its session even when the project is a parent.
        out.push(("CLI".into(), real(home.join(".unharnessed"))));
        out
    }
    /// The command that starts the CLI under this access.
    pub fn command(self, binary: &Path, dir: &Path) -> Result<Command, &'static str> {
        if self == Self::Full {
            return Ok(sys::command(binary));
        }
        if !Self::ALL.contains(&self) {
            return Err("Accès limité indisponible sous Windows · choisis Accès complet");
        }
        // Never start without the limit that is shown on screen.
        let home = sys::home().ok_or("Accès limité impossible · dossier personnel introuvable")?;
        let folders = self.folders(dir, &home);
        let mut c = Command::new("/usr/bin/sandbox-exec");
        c.arg("-p").arg(self.profile(&folders));
        for (name, path) in &folders {
            let mut value = std::ffi::OsString::from(format!("{name}="));
            value.push(path);
            c.arg("-D").arg(value);
        }
        c.arg(binary);
        Ok(c)
    }
}
/// Git data of a subfolder or of a worktree is outside the folder itself.
fn repository(dir: &Path) -> Option<PathBuf> {
    let git = dir
        .ancestors()
        .map(|d| d.join(".git"))
        .find(|g| g.exists())?;
    if git.is_dir() {
        return Some(git);
    }
    let text = std::fs::read_to_string(&git).ok()?;
    let own = git.parent()?.join(text.strip_prefix("gitdir:")?.trim());
    let common = own.parent().filter(|p| p.ends_with("worktrees"));
    Some(common.and_then(Path::parent).unwrap_or(&own).to_owned())
}

#[derive(Default)]
pub struct Menu {
    open: bool,
    closed: Option<Instant>,
}
impl Chat {
    /// A running turn keeps its access: the agent restarts once it is over.
    pub fn set_access(&mut self, access: Access) {
        if self.meta.access == access {
            return;
        }
        self.meta.access = access;
        self.team.members.iter_mut().for_each(team::Member::unpark);
        self.access_due = !self.dormant;
    }
    pub fn tick_access(&mut self) -> bool {
        if !self.access_due || !matches!(self.status, "Prêt" | "Déconnecté") {
            return false;
        }
        self.access_due = false;
        self.relaunch();
        true
    }
}
impl Desk {
    pub fn choose_access(&mut self, access: Access, w: &mut Window, cx: &mut Context<Self>) {
        self.access_menu.open = false;
        if let Some(c) = self.chats.get_mut(self.index) {
            c.set_access(access);
            self.access = access;
            w.focus(&c.editor.focus_handle(cx));
        }
        cx.notify()
    }
    pub fn close_access(&mut self, cx: &mut Context<Self>) -> bool {
        let open = std::mem::take(&mut self.access_menu.open);
        if open {
            cx.notify()
        }
        open
    }
    pub fn toggle_access(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // The click that closed the menu from outside also reaches its button.
        let closed = self.access_menu.closed.take();
        let closed = closed.is_some_and(|t| t.elapsed() < Duration::from_millis(350));
        self.close_models(w, cx);
        self.access_menu.open = !self.access_menu.open && !closed;
        cx.notify()
    }
    pub fn access_button(&self, c: &Chat, compact: bool, cx: &mut Context<Self>) -> Div {
        let now = c.meta.access;
        let open = self.access_menu.open;
        let hint = if c.access_due {
            format!("{} · dès la fin du tour", now.label())
        } else {
            format!("{} · {}", now.label(), now.explain())
        };
        row()
            .relative()
            .flex_shrink_0()
            .mr(px(-4.))
            .child(
                row()
                    .id("composer-access")
                    .h(px(25.))
                    .px(px(6.))
                    .gap(px(6.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .when(open, |d| d.bg(rgba(0xffffff17)))
                    .when(c.access_due, |d| d.opacity(0.6))
                    .hover(|d| d.bg(rgba(0xffffff0f)))
                    .child(ui::glyph(now.icon(), 14., now.ink()))
                    .when(!compact, |d| {
                        d.child(label(now.label()).text_size(px(12.5)).whitespace_nowrap())
                    })
                    .when(!open, |d| {
                        d.tooltip(move |_, cx| cx.new(|_| navigation::PathTip(hint.clone())).into())
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_access(w, cx))),
            )
            .when(open, |d| {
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
                                .child(self.access_choices(c, cx)),
                        )),
                )
            })
    }
    fn access_choices(&self, c: &Chat, cx: &mut Context<Self>) -> AnyElement {
        let now = c.meta.access;
        let rows = Access::ALL.iter().copied().enumerate().map(|(i, a)| {
            row()
                .id(("access", i))
                .h(px(48.))
                .px(px(10.))
                .gap(px(11.))
                .rounded(px(9.))
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0xffffff0e)))
                .child(ui::glyph(
                    a.icon(),
                    17.,
                    if a == Access::Full { AMBER } else { TEXT },
                ))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(a.label()),
                        )
                        .child(label(a.explain()).text_size(px(12.))),
                )
                .when(a == now, |d| d.child(ui::glyph("check", 14., look::SOFT)))
                .on_click(cx.listener(move |s, _, w, cx| s.choose_access(a, w, cx)))
        });
        let note = if sys::WINDOWS {
            "Les accès limités reposent sur macOS · indisponibles ici"
        } else if matches!(c.status, "Prêt" | "Déconnecté") {
            "L’agent redémarre · ses tâches de fond s’arrêtent"
        } else {
            "Appliqué à la fin du tour · arrête les tâches de fond"
        };
        let panel = ui::popover()
            .w(px(318.))
            .p(px(6.))
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                if s.close_access(cx) {
                    s.access_menu.closed = Some(Instant::now())
                }
            }))
            .children(rows)
            .child(
                label(note)
                    .mt(px(4.))
                    .px(px(10.))
                    .py(px(6.))
                    .text_size(px(11.5)),
            );
        motion::appear(panel, "access-panel", 150, 4.)
    }
}
#[cfg(test)]
mod tests {
    use super::Access;
    use std::{fs, path::Path};
    #[cfg(windows)]
    #[test]
    fn a_limit_that_cannot_hold_never_starts() {
        for access in [Access::Read, Access::Project] {
            assert!(
                access
                    .command(Path::new("cli.exe"), Path::new("."))
                    .is_err()
            );
        }
    }
    #[cfg(target_os = "macos")]
    fn writes(access: Access, dir: &Path, target: &Path) -> bool {
        let mut c = access.command(Path::new("/usr/bin/touch"), dir).unwrap();
        let ok = c.arg(target).output().unwrap().status.success();
        assert_eq!(ok, target.exists());
        let _ = fs::remove_file(target);
        ok
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_enforces_each_access() {
        // macOS refuses a sandbox inside another one, such as a limited agent.
        let nested = Access::Project.command(Path::new("/usr/bin/true"), Path::new("/tmp"));
        if !nested.unwrap().status().unwrap().success() {
            eprintln!("Accès non vérifiés : ces tests tournent déjà dans un bac à sable");
            return;
        }
        // Outside the temporary folders, which stay writable.
        let base = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR").to_owned() + "/target").unwrap();
        let project = base.path().join("projet \") (allow file-write*)");
        fs::create_dir(&project).unwrap();
        let (inside, outside) = (project.join("a"), base.path().join("b"));
        assert!(!writes(Access::Read, &project, &inside));
        assert!(!writes(Access::Read, &project, &outside));
        assert!(writes(Access::Project, &project, &inside));
        assert!(!writes(Access::Project, &project, &outside));
        assert!(writes(Access::Full, &project, &outside));
        // Read-only also holds for a project kept in a temporary folder.
        let temp = tempfile::tempdir().unwrap();
        assert!(!writes(Access::Read, temp.path(), &temp.path().join("a")));
    }
    #[test]
    fn a_worktree_can_reach_its_repository() {
        let base = tempfile::tempdir().unwrap();
        let (main, tree) = (base.path().join("main/.git"), base.path().join("tree"));
        fs::create_dir_all(main.join("worktrees/tree")).unwrap();
        fs::create_dir_all(tree.join("src")).unwrap();
        let link = format!("gitdir: {}\n", main.join("worktrees/tree").display());
        fs::write(tree.join(".git"), link).unwrap();
        assert_eq!(super::repository(&tree.join("src")), Some(main));
    }
}
