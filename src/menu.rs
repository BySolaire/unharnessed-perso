//! What can be done with a thread, from its row or from its tab. The same list
//! makes the native menu of macOS and, elsewhere, the one drawn by the app.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Show,
    Close,
    Reopen,
    Rename,
    Pin,
    Unread,
    /// Out of the list until then. Zero brings it back now.
    Later(u64),
    Model(String),
    Role(String),
    /// In a new worktree, or in the same folder.
    Fork(bool),
    Copy(What),
    Terminal,
    Detach,
    Reveal,
    Archive,
    Delete,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Folder,
    Answer,
    Talk,
    Session,
    File,
}
#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub icon: &'static str,
    /// Without one, the line only opens its submenu.
    pub act: Option<Act>,
    /// Its entry in the table of shortcuts.
    key: &'static str,
    pub on: bool,
    pub checked: bool,
    /// Starts a group: a line above.
    pub rule: bool,
    pub sub: Vec<Item>,
}
impl Item {
    fn new(icon: &'static str, label: impl Into<String>, act: Act) -> Self {
        Self {
            act: Some(act),
            ..Self::group(icon, label, vec![])
        }
    }
    fn group(icon: &'static str, label: impl Into<String>, sub: Vec<Item>) -> Self {
        Self {
            label: label.into(),
            icon,
            act: None,
            key: "",
            on: true,
            checked: false,
            rule: false,
            sub,
        }
    }
    /// Only where the shortcut would reach this same thread.
    fn key(mut self, id: &'static str, here: bool) -> Self {
        self.key = if here { id } else { "" };
        self
    }
    fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    fn rule(mut self) -> Self {
        self.rule = true;
        self
    }
    pub fn shortcut(&self) -> Option<String> {
        shortcuts::of(self.key)
    }
}
/// Every line in reading order, with its depth.
pub fn flat(items: &[Item]) -> Vec<(i32, &Item)> {
    let mut out = vec![];
    for item in items {
        out.push((0, item));
        out.extend(item.sub.iter().map(|sub| (1, sub)));
    }
    out
}
/// What the native menu answered, by position from 1.
pub fn chosen(items: &[Item], tag: i32) -> Option<Act> {
    let place = usize::try_from(tag).ok()?.checked_sub(1)?;
    flat(items).get(place)?.1.act.clone()
}
/// The same clock time, even when the hour changes in between.
fn at(now: u64, days: u64, hour: u64) -> Option<u64> {
    let seconds = |t: &libc::tm| (t.tm_hour * 3600 + t.tm_min * 60 + t.tm_sec) as i64;
    let midnight = now as i64 - seconds(&sys::local(now)?);
    let guess = midnight + (days * 86_400 + hour * 3600) as i64;
    let drift = seconds(&sys::local(guess.try_into().ok()?)?) - hour as i64 * 3600;
    (guess - drift).try_into().ok()
}
/// Usual moments to come back to something, always ahead of `now`.
fn moments(now: u64) -> Vec<(&'static str, u64)> {
    let mut out = vec![("Dans 1 heure", now + 3600)];
    let Some(today) = sys::local(now) else {
        return out;
    };
    // The next Monday, a whole week away on a Monday.
    let monday = match (8 - today.tm_wday) % 7 {
        0 => 7,
        days => days as u64,
    };
    let mut add = |name, days, hour| {
        if let Some(t) = at(now, days, hour) {
            out.push((name, t))
        }
    };
    if today.tm_hour < 18 {
        add("Ce soir", 0, 19)
    }
    add("Demain matin", 1, 9);
    if monday > 1 {
        add("Lundi matin", monday, 9)
    }
    out
}
fn hour(at: u64) -> String {
    sys::local(at).map_or_else(String::new, |t| format!("{:02}:{:02}", t.tm_hour, t.tm_min))
}
/// One heading per speaker, whatever the number of messages in a row.
fn markdown(title: &str, talk: &[(String, String)]) -> String {
    let mut out = format!("# {title}\n");
    let mut last = "";
    for (who, text) in talk {
        if who != last {
            out += &format!("\n## {who}\n");
            last = who;
        }
        out += &format!("\n{}\n", text.trim());
    }
    out
}
fn alert(title: &str, why: &str, w: &mut Window, cx: &mut Context<Desk>) {
    let ok = [PromptButton::ok("OK")];
    let answer = w.prompt(PromptLevel::Warning, title, Some(why), &ok, cx);
    cx.spawn(async move |_, _| {
        let _ = answer.await;
    })
    .detach()
}
impl Chat {
    fn spoken(&self) -> bool {
        self.meta.has_messages || self.log.iter().any(|(role, _)| *role == "Vous")
    }
    /// Who said what, from what is on screen.
    fn talk(&self) -> Vec<(String, String)> {
        let mut agent = "Unharnessed".to_owned();
        let mut out = vec![];
        for (role, text) in &self.log {
            match *role {
                "Relais" => agent = team::voice(text).name,
                "Vous" if !text.trim().is_empty() => out.push(("Vous".to_owned(), text.clone())),
                "Unharnessed" if !text.trim().is_empty() => out.push((agent.clone(), text.clone())),
                _ => {}
            }
        }
        out
    }
    /// The role chosen in the menu answers next, once the agent is free.
    pub fn succeed(&mut self) -> bool {
        if self.run.start.is_some() || !matches!(self.status, "Prêt" | "Déconnecté") {
            return false;
        }
        let Some(role) = self.heir.take() else {
            return false;
        };
        self.choose_voice(role);
        true
    }
}
impl Desk {
    pub fn thread_menu(&self, i: usize, tab: bool) -> Vec<Item> {
        let c = &self.chats[i];
        let here = i == self.index;
        let shelved = c.meta.archived;
        let busy = c.run.start.is_some();
        let spoken = c.spoken();
        let open = self.tabs.contains(&i) || self.elsewhere(i).is_some();
        let folder = c.path.is_dir();
        let mut out = vec![];
        if tab {
            out.push(Item::new("close", "Fermer l’onglet", Act::Close).key("close", here));
            if self.closed_tabs.last().is_some() {
                let last = Item::new("history", "Rouvrir l’onglet fermé", Act::Reopen);
                out.push(last.key("reopen", true))
            }
        }
        out.push(Item::new("rename", "Renommer le fil…", Act::Rename).rule());
        let pin = if c.meta.pinned {
            "Retirer des favoris"
        } else {
            "Ajouter aux favoris"
        };
        out.push(Item::new("pin", pin, Act::Pin).key("favorite", here && !shelved));
        if !shelved {
            out.push(if c.unread {
                Item::new("read", "Marquer comme lu", Act::Unread)
            } else {
                Item::new("unread", "Marquer comme non lu", Act::Unread)
            });
            out.push(self.later(c).on(!busy).rule());
            let mut turn = vec![];
            let models = models(c);
            if !models.is_empty() {
                let list = Item::group("swap", "Passer à un autre modèle", models);
                turn.push(list.on(folder))
            }
            let roles = roles(c);
            if !roles.is_empty() {
                turn.push(Item::group("roles", "Passer la main à un rôle", roles).on(folder))
            }
            let git = c.path.ancestors().any(|d| d.join(".git").exists());
            let forks = vec![
                Item::new("folder", "Dans le même dossier", Act::Fork(false)),
                Item::new("branch6", "Dans un nouveau worktree", Act::Fork(true)).on(git),
            ];
            let fork = Item::group("branch6", "Dupliquer le fil", forks);
            // A session is only complete between two turns.
            turn.push(fork.on(folder && spoken && !busy));
            turn[0].rule = true;
            out.append(&mut turn);
        }
        let copies = vec![
            Item::new("folder", "Chemin du dossier", Act::Copy(What::Folder)),
            Item::new("thread", "Dernière réponse", Act::Copy(What::Answer)).on(spoken),
            Item::new("code6", "Conversation en Markdown", Act::Copy(What::Talk)).on(spoken),
            Item::new("hash", "Identifiant de session", Act::Copy(What::Session))
                .on(!c.saved_id.is_empty())
                .rule(),
            Item::new(
                "files6",
                "Chemin du fichier de session",
                Act::Copy(What::File),
            )
            .on(c.meta.file.is_some()),
        ];
        out.push(Item::group("copy", "Copier", copies).rule());
        if !shelved {
            out.push(Item::new("term", "Ouvrir dans le terminal", Act::Terminal).on(folder));
            if !open {
                out.push(Item::new("dock", "Ouvrir dans un onglet", Act::Show))
            }
            let alone = self.solo && self.tabs == [i];
            let detach = Item::new("detach", "Détacher dans une nouvelle fenêtre", Act::Detach);
            out.push(detach.on(!alone))
        }
        let reveal = if sys::WINDOWS {
            "Ouvrir dans l’Explorateur"
        } else {
            "Ouvrir dans le Finder"
        };
        out.push(Item::new("reveal", reveal, Act::Reveal).on(folder));
        let archive = if shelved { "Restaurer" } else { "Archiver" };
        out.push(Item::new("archive", archive, Act::Archive).on(!busy).rule());
        out.push(Item::new("trash", "Supprimer…", Act::Delete).rule());
        out
    }
    fn later(&self, c: &Chat) -> Item {
        let mut list = vec![];
        if c.meta.until > 0 {
            list.push(Item::new("", "Remettre dans la liste", Act::Later(0)))
        }
        for (n, (name, at)) in moments(pill::now()).into_iter().enumerate() {
            let item = Item::new("", format!("{name} · {}", hour(at)), Act::Later(at));
            list.push(if n == 0 { item.rule() } else { item })
        }
        Item::group("later", "Remettre à plus tard", list)
    }
    /// A thread keeps its place for the whole session: it is still the same one
    /// once the menu has answered.
    pub fn act(&mut self, i: usize, act: Act, w: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.chats.get_mut(i).filter(|c| !c.meta.deleted) else {
            return;
        };
        match act {
            Act::Show => self.reveal_tab(i, w, cx),
            Act::Close => self.hide_tab(i, w, cx),
            Act::Reopen => self.reopen_tab(w, cx),
            Act::Rename => self.rename(i, w, cx),
            Act::Pin => c.meta.pinned = !c.meta.pinned,
            Act::Unread => {
                c.unread = !c.unread;
                c.held = c.unread
            }
            Act::Later(at) => {
                c.meta.until = at;
                if at > 0 {
                    c.unread = false;
                    self.evict(i, w, cx)
                }
            }
            Act::Model(id) => {
                self.activate(i, w, cx);
                self.chats[i].wish("model", &id)
            }
            Act::Role(id) => {
                self.activate(i, w, cx);
                self.chats[i].heir = team::find(&id)
            }
            Act::Fork(tree) => self.fork(i, tree, w, cx),
            Act::Copy(what) => self.copy(i, what, cx),
            Act::Terminal => self.terminal_of(i, w, cx),
            Act::Detach => self.detach(i, w, cx),
            Act::Reveal => cx.open_with_system(&c.path.clone()),
            Act::Archive => self.archive(i, w, cx),
            Act::Delete => self.confirm_delete(i, w, cx),
        }
        cx.notify()
    }
    fn terminal_of(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(window) = self.elsewhere(i) {
            // Its own window has the panel and the keyboard focus.
            let desk = cx.entity();
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, w, cx| {
                    w.activate_window();
                    desk.update(cx, |s, cx| {
                        s.enter(window);
                        s.terminal_of(i, w, cx)
                    })
                });
            });
            return;
        }
        self.activate(i, w, cx);
        let c = &self.chats[i];
        if self.index == i && !(c.show_dock && c.dock.term_open) {
            self.toggle_term(w, cx)
        }
    }
    fn copy(&self, i: usize, what: What, cx: &mut Context<Self>) {
        let c = &self.chats[i];
        let ready = match what {
            What::Folder => c.path.display().to_string(),
            What::Session => c.saved_id.clone(),
            What::File => match &c.meta.file {
                Some(file) => file.display().to_string(),
                None => return,
            },
            What::Answer | What::Talk => {
                let title = c.title();
                let form = move |talk: Vec<(String, String)>| match what {
                    What::Talk => Some(markdown(&title, &talk)),
                    _ => {
                        let last = talk.into_iter().rev().find(|(who, _)| who != "Vous");
                        last.map(|(_, text)| text)
                    }
                };
                let talk = c.talk();
                if talk.is_empty()
                    && let Some(path) = c.meta.file.clone()
                {
                    // A sleeping thread is only in the session of the CLI.
                    let saved = search::Saved {
                        path,
                        id: c.saved_id.clone(),
                        project: c.path.clone(),
                    };
                    let job = cx
                        .background_executor()
                        .spawn(async move { form(search::talk(&saved)) });
                    cx.spawn(async move |_, cx| {
                        if let Some(text) = job.await {
                            let _ = cx.update(|cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(text))
                            });
                        }
                    })
                    .detach();
                    return;
                }
                match form(talk) {
                    Some(text) => text,
                    None => return,
                }
            }
        };
        cx.write_to_clipboard(ClipboardItem::new_string(ready))
    }
    /// The same conversation, on its own from here. The project is shared, or
    /// copied from its last commit in a worktree.
    fn fork(&mut self, i: usize, tree: bool, w: &mut Window, cx: &mut Context<Self>) {
        let c = &self.chats[i];
        let (path, title, access) = (c.path.clone(), c.title(), c.meta.access);
        let source = c.meta.file.clone().filter(|_| !c.shared());
        let name = title.clone();
        let job = cx.background_executor().spawn(async move {
            let dir = if tree {
                branches::beside(&path, &name)?
            } else {
                path
            };
            let saved = source.map(|file| agent::fork(&file, &dir, access));
            Ok::<_, String>((dir, saved.transpose()?))
        });
        cx.spawn_in(w, async move |desk, cx| {
            let made = job.await;
            let _ = desk.update_in(cx, |s, w, cx| {
                s.enter(w.window_handle());
                match made {
                    Ok((dir, saved)) => s.open_fork(i, dir, saved, title, w, cx),
                    Err(why) => alert("Fil non dupliqué", &why, w, cx),
                }
            });
        })
        .detach()
    }
    fn open_fork(
        &mut self,
        from: usize,
        dir: PathBuf,
        saved: Option<agent::Saved>,
        title: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = &self.chats[from];
        let (access, brands) = (source.meta.access, source.meta.brands.clone());
        let place = self.chats.len();
        if let Some(saved) = saved {
            // The access of the source, without making it the one of new threads.
            let usual = std::mem::replace(&mut self.access, access);
            self.launch(dir, Some(saved), w, cx);
            self.access = usual;
        } else {
            let mut copy = Self::tab(dir, String::new(), cx);
            copy.meta.access = access;
            if !self.chats[from].hand_copy(&mut copy) {
                alert("Fil non dupliqué", "Conversation illisible.", w, cx);
                return;
            }
            self.chats.push(copy);
            self.activate(place, w, cx)
        }
        let copy = &mut self.chats[place];
        copy.meta.name = title.chars().take(86).collect::<String>() + " (copie)";
        copy.meta.brands = brands;
        copy.meta.has_messages = true;
        copy.meta.touched = pill::now();
        cx.notify()
    }
    fn confirm_delete(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let c = &self.chats[i];
        if self.confirming || c.review.busy {
            return;
        }
        let mut text = format!(
            "La conversation est effacée de ce {}, dans l’app et dans le CLI. Les fichiers du projet restent en place.",
            if sys::WINDOWS { "PC" } else { "Mac" }
        );
        if c.run.start.is_some() {
            text += "\n\nL’agent au travail sera arrêté."
        }
        if c.dock.book.dirty(cx) {
            text += "\n\nLes modifications non enregistrées de ses fichiers seront perdues."
        }
        self.confirming = true;
        let answer = w.prompt(
            PromptLevel::Warning,
            &format!("Supprimer « {} » ?", c.title()),
            Some(&text),
            &[
                PromptButton::cancel("Annuler"),
                PromptButton::new("Supprimer"),
            ],
            cx,
        );
        cx.spawn_in(w, async move |desk, cx| {
            let yes = answer.await == Ok(1);
            let _ = desk.update_in(cx, |s, w, cx| {
                s.confirming = false;
                if yes {
                    s.enter(w.window_handle());
                    s.delete(i, w, cx)
                }
            });
        })
        .detach()
    }
    fn delete(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let c = &self.chats[i];
        let (sessions, thread) = (c.sessions(), c.meta.thread.clone());
        let mut gone = Self::tab(c.path.clone(), String::new(), cx);
        (gone.meta.deleted, gone.meta.archived) = (true, true);
        if self.voice.is_some() {
            self.end_voice(cx)
        }
        self.evict(i, w, cx);
        // Its agents and its terminal stop here.
        self.chats[i] = gone;
        team::forget(&thread);
        cx.notify();
        if sessions.is_empty() {
            return;
        }
        let job = cx
            .background_executor()
            .spawn(async move { agent::erase(&sessions) });
        cx.spawn_in(w, async move |desk, cx| {
            if let Err(why) = job.await {
                let _ = desk.update_in(cx, |_, w, cx| {
                    let text = format!(
                        "Le fil n’est plus dans l’app, mais le CLI garde sa session. {why}"
                    );
                    alert("Session non effacée", &text, w, cx)
                });
            }
        })
        .detach()
    }
    /// Bring back the threads whose time has come. A thread that works again is
    /// back as well.
    pub fn wake(&mut self) -> bool {
        let now = pill::now();
        let mut due = None;
        let mut dirty = false;
        for c in &mut self.chats {
            let busy = c.run.start.is_some();
            c.held &= !busy;
            if c.meta.until == 0 || c.meta.until > now && !busy {
                continue;
            }
            if c.meta.until <= now {
                c.unread = true;
                due = Some(c.title())
            }
            c.meta.until = 0;
            dirty = true
        }
        if let Some(title) = due {
            navigation::attention();
            if self.notify {
                navigation::post(format!("À reprendre : {title}"))
            }
        }
        dirty
    }
}
/// The newest model of each family that has an account.
fn models(c: &Chat) -> Vec<Item> {
    let all = models::all();
    let now = c.value("model");
    let families = models::families(&all).into_iter();
    families
        .filter_map(|mark| {
            let mut list = all.iter().filter(|m| m.mark.0 == mark.0);
            let m = list.find(|m| preferences::accounts::usable(&m.id) != Some(false))?;
            let mut item = Item::new(mark.0, m.name.clone(), Act::Model(m.id.clone()));
            item.checked = m.id == now;
            Some(item)
        })
        .collect()
}
fn roles(c: &Chat) -> Vec<Item> {
    let now = c.speaker();
    let list = team::everyone().into_iter();
    list.filter(|r| !r.is_plain() || c.shared())
        .map(|r| {
            let mut item = Item::new("", r.name.clone(), Act::Role(r.id.clone()));
            item.checked = r.id == now.id;
            item
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::{Act, Item, chosen, flat, hour, markdown, moments};
    #[test]
    fn a_native_answer_finds_its_line() {
        let menu = vec![
            Item::new("", "a", Act::Rename),
            Item::group(
                "",
                "b",
                vec![
                    Item::new("", "c", Act::Fork(false)),
                    Item::new("", "d", Act::Fork(true)),
                ],
            ),
            Item::new("", "e", Act::Delete),
        ];
        let depths: Vec<_> = flat(&menu).iter().map(|(d, _)| *d).collect();
        assert_eq!(depths, [0, 0, 1, 1, 0]);
        assert_eq!(chosen(&menu, 1), Some(Act::Rename));
        assert_eq!(chosen(&menu, 2), None);
        assert_eq!(chosen(&menu, 4), Some(Act::Fork(true)));
        assert_eq!(chosen(&menu, 5), Some(Act::Delete));
        assert_eq!((chosen(&menu, -1), chosen(&menu, 0)), (None, None));
        assert_eq!(chosen(&menu, 6), None);
    }
    #[test]
    fn moments_are_ahead_in_order_and_on_the_hour() {
        // Every hour of two weeks around a change of clock in Europe.
        for n in 0..24 * 14 {
            let now = 1_774_000_000 + n * 3600;
            let list = moments(now);
            assert!(list.iter().all(|(_, t)| *t > now), "{now}");
            for (name, t) in &list[1..] {
                let wanted = if *name == "Ce soir" { "19:00" } else { "09:00" };
                assert_eq!(hour(*t), wanted, "{name} {now}");
            }
            let days = |name| list.iter().find(|(l, _)| *l == name).map(|(_, t)| *t);
            assert!(days("Lundi matin").is_none_or(|t| t > days("Demain matin").unwrap()));
        }
    }
    #[test]
    fn a_conversation_keeps_its_speakers() {
        let say = |who: &str, text: &str| (who.to_owned(), text.to_owned());
        let talk = [
            say("Vous", "un "),
            say("Codeur", "deux"),
            say("Codeur", "trois"),
        ];
        assert_eq!(
            markdown("Titre", &talk),
            "# Titre\n\n## Vous\n\nun\n\n## Codeur\n\ndeux\n\ntrois\n"
        );
    }
}
