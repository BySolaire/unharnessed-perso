//! What the project card shows: folder, branch, uncommitted lines and context.
//! Everything is read from Git and from the CLI; nothing is estimated here.
use super::*;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub branch: String,
    pub worktree: bool,
    pub repository: bool,
    pub plus: usize,
    pub minus: usize,
    pub files: usize,
}
fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = sys::command(sys::git())
        .arg("-C")
        .arg(root)
        // Reading must never lock or refresh the user's index.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn count(numstat: &str) -> (usize, usize, usize) {
    numstat.lines().fold((0, 0, 0), |(p, m, f), l| {
        let mut n = l.split('\t').map(|v| v.parse::<usize>().unwrap_or(0));
        (p + n.next().unwrap_or(0), m + n.next().unwrap_or(0), f + 1)
    })
}
pub fn read(root: &Path) -> Facts {
    let Some(dirs) = git(root, &["rev-parse", "--git-dir", "--git-common-dir"]) else {
        return Facts::default();
    };
    let mut dirs = dirs.lines();
    let worktree = dirs.next() != dirs.next();
    let branch = git(root, &["symbolic-ref", "--short", "-q", "HEAD"])
        .or_else(|| git(root, &["rev-parse", "--short", "HEAD"]))
        .unwrap_or_default();
    let (plus, minus, mut files) = git(root, &["diff", "--numstat", "HEAD"])
        .map(|s| count(&s))
        .unwrap_or_default();
    files +=
        git(root, &["ls-files", "--others", "--exclude-standard"]).map_or(0, |s| s.lines().count());
    Facts {
        branch,
        worktree,
        repository: true,
        plus,
        minus,
        files,
    }
}
impl Chat {
    pub fn read_facts(&mut self) {
        self.pr_stir();
        let root = self.path.clone();
        let (tx, rx) = channel();
        self.facts_job = Some(rx);
        std::thread::spawn(move || tx.send(read(&root)));
    }
    pub fn poll_facts(&mut self) -> bool {
        let Some(facts) = self.facts_job.as_ref().and_then(|r| r.try_recv().ok()) else {
            return false;
        };
        self.facts_job = None;
        let changed = self.facts != facts;
        self.facts = facts;
        changed
    }
    /// Ask the CLI to condense its context, like typing the command.
    pub fn compact(&mut self) {
        if self.status == "Prêt" {
            self.queue.first("/compact".into());
        }
    }
}
pub const WIDTH: f32 = 218.;
fn entry(id: &'static str, icon: &'static str, live: bool) -> Stateful<Div> {
    row()
        .id(id)
        .h(px(29.))
        .mx(px(-6.))
        .px(px(6.))
        .gap(px(9.))
        .rounded(px(7.))
        .text_size(px(12.5))
        .when(live, |d| {
            d.cursor_pointer().hover(|d| d.bg(rgba(0xffffff0c)))
        })
        .child(ui::glyph(icon, 15., look::SOFT))
}
fn rule() -> Div {
    div().h(px(1.)).mx(px(-12.)).my(px(7.)).bg(rgba(0xffffff12))
}
impl Desk {
    /// Beside the thread when there is room for it, over it when asked.
    pub fn details_card(&self, c: &Chat, cx: &mut Context<Self>) -> AnyElement {
        let f = &c.facts;
        let path = c.path.clone();
        let mut card = ui::popover()
            .w(px(WIDTH))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(13.))
            .bg(rgb(0x202022))
            .child(
                row()
                    .h(px(30.))
                    .gap(px(9.))
                    .child(ui::glyph("folder", 15., look::SOFT))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(navigation::project(&c.path)),
                    )
                    .child(
                        ui::square("open-finder", "external")
                            .size(px(24.))
                            .rounded(px(7.))
                            .tooltip(|_, cx| {
                                cx.new(|_| {
                                    ui::Tip(if sys::WINDOWS {
                                        "Ouvrir dans l’Explorateur"
                                    } else {
                                        "Ouvrir dans le Finder"
                                    })
                                })
                                .into()
                            })
                            .on_click(cx.listener(move |_, _, _, cx| cx.open_with_system(&path))),
                    ),
            )
            .child(rule());
        if f.repository {
            card = card
                .child(
                    entry("card-branch", "branch6", true)
                        .child(div().flex_1().min_w_0().truncate().child(f.branch.clone()))
                        .when(f.worktree, |d| d.child(pill::soft("worktree")))
                        .on_click(cx.listener(|s, _, w, cx| s.show_branches(w, cx))),
                )
                .child(
                    entry("card-changes", "diff", true)
                        .child(div().flex_1().child("Changements"))
                        .when(f.files == 0, |d| d.child(pill::soft("Aucun")))
                        .when(f.files > 0, |d| {
                            d.child(pill::soft(format!("+{}", f.plus)).text_color(rgb(0x5fce95)))
                                .child(
                                    pill::soft(format!("−{}", f.minus))
                                        .text_color(rgb(if f.minus > 0 { 0xf08a8a } else { DIM })),
                                )
                        })
                        .on_click(cx.listener(|s, _, w, cx| s.show_review(w, cx))),
                );
        } else {
            card = card.child(if sys::has_git() {
                entry("card-plain", "folder", false).child(pill::soft("Hors dépôt Git"))
            } else {
                entry("card-git", "branch6", true)
                    .child(div().flex_1().child("Installer Git"))
                    .child(pill::soft("pour la revue"))
                    .on_click(|_, _, cx| sys::get_git(cx))
            })
        }
        if let Some(n) = c
            .review
            .report
            .as_ref()
            .map(|r| r.pending())
            .filter(|n| *n > 0)
        {
            card = card.child(
                entry("card-review", "check", true)
                    .child(div().flex_1().child("Dernier tour"))
                    .child(pill::soft(format!("{n} à revoir")).text_color(rgb(ICE)))
                    .on_click(cx.listener(|s, _, w, cx| s.show_review(w, cx))),
            )
        }
        card = card.child(
            entry("card-terminal", "term", true)
                .child(div().flex_1().child("Terminal"))
                .child(ui::keycap("⌃ `"))
                .on_click(cx.listener(|s, _, w, cx| s.toggle_term(w, cx))),
        );
        if let Some((used, window)) = c.draft.usage.filter(|(_, n)| *n > 0) {
            let ratio = (used as f32 / window as f32).min(1.);
            let u = &c.run.usage;
            let mut hint = format!(
                "{} / {} jetons",
                timeline::number(used),
                timeline::number(window)
            );
            if u.reusable > 0 {
                let share = u.cached * 100 / u.reusable;
                hint.push_str(&format!(" · {share} % relus depuis le cache"))
            }
            if u.saved > 0. {
                hint.push_str(&format!(" · {} économisés", timeline::money(u.saved)))
            }
            let ink = if ratio > 0.85 { 0xf2a55c } else { TEXT };
            card = card.child(rule()).child(
                entry("card-context", "gauge", false)
                    .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(hint.clone())).into())
                    .child("Contexte")
                    .child(
                        div()
                            .flex_1()
                            .h(px(3.))
                            .rounded_full()
                            .bg(rgba(0xffffff1c))
                            .child(motion::level(ratio, ink)),
                    )
                    .child(pill::soft(format!("{} %", (ratio * 100.).round())))
                    .child(
                        ui::square("compact", "compact")
                            .size(px(22.))
                            .rounded(px(6.))
                            .when(c.status != "Prêt", |d| d.opacity(0.4))
                            .tooltip(|_, cx| cx.new(|_| ui::Tip("Condenser le contexte")).into())
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.chats[s.index].compact();
                                cx.notify()
                            })),
                    ),
            )
        }
        if let Some(quota) = quota::card(c.value("model")) {
            card = card.child(rule()).child(quota)
        }
        if let Some(cost) = c.run.usage.cost.filter(|v| *v > 0.) {
            card = card.child(
                entry("card-cost", "clock", false)
                    .child(div().flex_1().child(if c.run.usage.billed {
                        "Coût facturé"
                    } else {
                        "Coût estimé"
                    }))
                    .child(pill::soft(timeline::money(cost))),
            )
        }
        motion::appear(card, "details-in", 190, 6.)
    }
}
#[cfg(test)]
mod tests {
    use super::{count, read};
    #[test]
    fn uncommitted_lines_include_the_index_and_new_files() {
        assert_eq!(count("3\t1\ta.rs\n-\t-\tb.png\n10\t0\tc.rs"), (13, 1, 3));
        let d = tempfile::tempdir().unwrap();
        assert!(!read(d.path()).repository);
        let git = |args: &[&str]| {
            let id = ["-c", "user.name=t", "-c", "user.email=t@t.fr"];
            let ok = crate::sys::command(crate::sys::git())
                .arg("-C")
                .arg(d.path())
                .args(id)
                .args(args)
                .output()
                .unwrap();
            assert!(ok.status.success());
        };
        git(&["init", "-q", "-b", "principale"]);
        std::fs::write(d.path().join("a.txt"), "un\ndeux\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-qm", "x"]);
        std::fs::write(d.path().join("a.txt"), "un\ntrois\nquatre\n").unwrap();
        std::fs::write(d.path().join("b.txt"), "neuf\n").unwrap();
        let f = read(d.path());
        assert_eq!(
            (f.branch.as_str(), f.plus, f.minus, f.files, f.worktree),
            ("principale", 2, 1, 2, false)
        );
    }
}
