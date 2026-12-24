//! Per-conversation outbox. Only a successful reply to our own prompt may advance it.
use super::*;
use agent::End;
use pictures::Attachment;
use std::{collections::VecDeque, time::Instant};
const MAX: usize = 12;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    id: usize,
    pub text: String,
    pub files: Vec<Attachment>,
}
/// A message given to the running turn, until the model has read it.
pub struct Steer {
    token: u64,
    accepted: bool,
    item: Item,
}
#[derive(Default)]
pub struct Queue {
    items: VecDeque<Item>,
    seq: usize,
    paused: bool,
    folded: bool,
    edit: Option<usize>,
    next: Option<Instant>,
}
impl Queue {
    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn automatic(&self) -> bool {
        self.next.is_some() && !self.paused
    }
    /// Nothing is waiting, paused or being edited.
    pub fn idle(&self) -> bool {
        self.items.is_empty() && !self.paused && !self.editing()
    }
    pub fn soon(&mut self) {
        if self.waiting() && !self.paused {
            self.next = Some(Instant::now())
        }
    }
    pub fn waiting(&self) -> bool {
        !self.items.is_empty()
    }
    pub fn snapshot(&self) -> Vec<String> {
        self.items.iter().map(|i| i.text.clone()).collect()
    }
    pub fn files(&self) -> Vec<Vec<Attachment>> {
        self.items.iter().map(|i| i.files.clone()).collect()
    }
    pub fn restore(texts: Vec<String>, files: Vec<Vec<Attachment>>) -> Self {
        let mut q = Self::default();
        let files = files.into_iter().chain(std::iter::repeat(vec![]));
        for (text, files) in texts.into_iter().zip(files) {
            if !text.trim().is_empty() {
                q.seq += 1;
                let id = q.seq;
                q.items.push_back(Item { id, text, files })
            }
        }
        q.pause();
        q
    }
    fn push(&mut self, text: String, files: Vec<Attachment>) -> Result<(), &'static str> {
        if self.items.len() >= MAX {
            return Err("File pleine · 12 messages maximum");
        }
        self.seq += 1;
        let id = self.seq;
        let item = Item { id, text, files };
        if let Some(ix) = self.edit.take() {
            self.items.insert(ix.min(self.items.len()), item);
            self.pause()
        } else {
            self.items.push_back(item);
        }
        self.folded = false;
        Ok(())
    }
    /// A message to send as soon as possible, before the others.
    pub fn first(&mut self, text: String) {
        self.give_back(vec![Item {
            text,
            ..Default::default()
        }]);
        self.paused = false;
        self.next = Some(Instant::now());
    }
    /// Messages the turn did not read come back first, in their order.
    fn give_back(&mut self, items: Vec<Item>) {
        for mut item in items.into_iter().rev() {
            self.seq += 1;
            item.id = self.seq;
            self.items.push_front(item);
        }
    }
    pub fn pause(&mut self) {
        self.paused = self.waiting();
        self.next = None;
    }
    pub fn finish(&mut self, result: End, now: Instant) {
        if result != End::Success {
            self.pause();
            return;
        }
        if self.waiting() && !self.paused {
            self.next = Some(now + Duration::from_millis(650))
        }
    }
    fn pop(&mut self, key: usize) -> Option<Item> {
        let ix = self.items.iter().position(|i| i.id == key)?;
        let item = self.items.remove(ix)?;
        if self.items.is_empty() {
            self.paused = false;
            self.next = None
        }
        Some(item)
    }
    /// The next message, once its turn has come. It leaves the queue when sent.
    fn due(&self, now: Instant) -> Option<Item> {
        (!self.paused && self.next.is_some_and(|t| t <= now))
            .then(|| self.items.front().cloned())
            .flatten()
    }
}
impl Chat {
    pub fn start_turn(&mut self, text: String, files: Vec<Attachment>) {
        self.meta.interrupted = false;
        self.close_peek();
        self.review.begin();
        self.meta.touched = pill::now();
        self.credit();
        self.run.begin(self.log.len());
        self.say(text, files);
        self.status = "En cours";
        self.picker = None;
        self.draft.error.clear();
    }
    /// Add a message of the user to the thread.
    pub fn say(&mut self, text: String, files: Vec<Attachment>) {
        if !files.is_empty() {
            self.pictures.insert(self.log.len(), files);
        }
        self.log.push(("Vous", text));
    }
    pub fn tick_queue(&mut self) -> bool {
        if self.review.busy || self.status != "Prêt" || self.meta.archived {
            return false;
        }
        let Some(item) = self.queue.due(Instant::now()) else {
            return false;
        };
        self.queue.next = None;
        let blocks = match composer::blocks(&item.text, &item.files) {
            Ok(b) => b,
            Err(e) => {
                self.queue.pause();
                self.draft.error = format!("File en pause · {e}");
                return true;
            }
        };
        if self.routed(&item.text) {
            self.queue.pop(item.id);
            self.direct(&item.text, item.files, blocks);
        } else if self.agent.tx.send(Input::Ask(blocks)).is_ok() {
            self.queue.pop(item.id);
            self.start_turn(item.text, item.files);
        } else {
            self.queue.pause();
            self.status = "Déconnecté";
            self.draft.error = "Envoi impossible · file en pause".into();
        }
        true
    }
    /// Give this message to the running turn. Returns it when that is impossible.
    fn steer(&mut self, item: Item) -> Result<(), (Item, String)> {
        let blocks = match composer::blocks(&item.text, &item.files) {
            Ok(b) => b,
            Err(e) => return Err((item, e)),
        };
        self.steers += 1;
        let token = self.steers;
        if self.agent.tx.send(Input::Steer(token, blocks)).is_err() {
            return Err((item, "Agent indisponible".into()));
        }
        self.steering.push(Steer {
            token,
            accepted: false,
            item,
        });
        Ok(())
    }
    /// Whether Enter redirects the agent instead of waiting for its answer.
    pub fn steerable(&self, text: &str) -> bool {
        let me = self.speaker().id;
        self.status == "En cours"
            && !self.queue.editing()
            && team::mentions(text).iter().all(|r| r.id == me)
    }
    pub fn redirect(&mut self, text: String, cx: &mut Context<Desk>) {
        let files = pictures::keep(&self.draft.files);
        match self.steer(Item { id: 0, text, files }) {
            Ok(()) => {
                self.draft.files.clear();
                self.draft.error.clear();
                self.picker = None;
                self.thread.bottom();
                self.editor.update(cx, |v, cx| v.clear(cx));
            }
            Err((_, why)) => self.draft.error = why,
        }
        cx.notify()
    }
    pub fn steered(&mut self, token: u64, ok: bool) {
        let Some(i) = self.steering.iter().position(|s| s.token == token) else {
            return;
        };
        if ok {
            self.steering[i].accepted = true
        } else {
            // The turn ended first: the message becomes the next one.
            let item = self.steering.remove(i).item;
            self.queue.give_back(vec![item]);
            if self.status == "Prêt" {
                self.queue.soon()
            }
        }
    }
    pub fn steer_read(&mut self) {
        if let Some(i) = self.steering.iter().position(|s| s.accepted) {
            let item = self.steering.remove(i).item;
            self.finish_thought();
            self.redirected.insert(self.log.len());
            self.say(item.text, item.files);
        }
    }
    /// At the end of a turn, nothing that was typed may be lost.
    pub fn settle_steers(&mut self) {
        let left = std::mem::take(&mut self.steering);
        self.queue
            .give_back(left.into_iter().map(|s| s.item).collect());
    }
    pub fn enqueue(&mut self, text: String, cx: &mut Context<Desk>) {
        // Refuse now what could not be sent later.
        let ready = composer::blocks(&text, &self.draft.files).map(drop);
        let files = pictures::keep(&self.draft.files);
        let added = ready.and_then(|()| self.queue.push(text, files).map_err(str::to_owned));
        match added {
            Err(e) => self.draft.error = e,
            Ok(()) => {
                self.draft.files.clear();
                self.editor.update(cx, |v, cx| v.clear(cx));
                self.draft.error.clear();
                self.picker = None;
            }
        }
        cx.notify()
    }
}
impl Desk {
    pub fn stop_turn(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.chats.get_mut(self.index) else {
            return;
        };
        if c.status != "En cours" {
            return;
        }
        c.queue.pause();
        c.run.permission = None;
        c.status = if c.agent.tx.send(Input::Cancel).is_ok() {
            "Arrêt…"
        } else {
            c.meta.interrupted = true;
            c.finish_thought();
            c.run.finish(End::Failed, c.log.len().saturating_sub(1));
            "Déconnecté"
        };
        cx.notify()
    }
    fn steer_queued(&mut self, key: usize, cx: &mut Context<Self>) {
        let c = &mut self.chats[self.index];
        let Some(ix) = c.queue.items.iter().position(|i| i.id == key) else {
            return;
        };
        if !c.steerable(&c.queue.items[ix].text) {
            c.draft.error = "Ce message s’adresse à un autre rôle : il attend son tour.".into();
        } else if let Some(item) = c.queue.pop(key)
            && let Err((item, why)) = c.steer(item)
        {
            c.queue.items.insert(ix.min(c.queue.items.len()), item);
            c.draft.error = why;
        }
        cx.notify()
    }
    /// Messages the agent has not read yet.
    pub fn redirections(&self, c: &Chat) -> Vec<AnyElement> {
        c.steering
            .iter()
            .map(|s| {
                let text = s.item.text.split_whitespace().take(24).collect::<Vec<_>>();
                let shots = s.item.files.iter().filter(|a| a.size.is_some());
                pill::line()
                    .bg(rgba(0x86defc14))
                    .child(ui::glyph("send", 12., ICE))
                    .children(shots.take(3).map(|a| pictures::small(a, 18.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .child(text.join(" ")),
                    )
                    .child(pill::soft("Lu à la prochaine étape").text_size(px(11.5)))
                    .into_any_element()
            })
            .collect()
    }
    fn toggle_queue(&mut self, cx: &mut Context<Self>) {
        if self
            .chats
            .get(self.index)
            .is_some_and(|c| c.review.annotated(cx))
        {
            return;
        }
        let Some(c) = self.chats.get_mut(self.index) else {
            return;
        };
        if c.queue.editing() {
            return;
        }
        if c.queue.paused {
            if !matches!(c.status, "En cours" | "Prêt") {
                return;
            }
            c.queue.paused = false;
            if c.status == "Prêt" {
                c.queue.next = Some(Instant::now());
                c.tick_queue();
            }
        } else {
            c.queue.pause()
        }
        cx.notify()
    }
    /// Waiting messages, one line each, with what can be done about them.
    pub fn queued(&self, c: &Chat, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let q = &c.queue;
        let mut rows = vec![];
        let tool = |key: &'static str, hint: &'static str, id: (&'static str, usize)| {
            ui::action(key, hint).id(id).size(px(22.))
        };
        if q.editing() {
            rows.push(
                pill::line()
                    .child(pill::soft("↵ remet le message en file").flex_1())
                    .child(
                        pill::soft("Garder en brouillon")
                            .id("cancel-edit")
                            .cursor_pointer()
                            .text_color(rgb(ICE))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.chats[s.index].queue.edit = None;
                                cx.notify()
                            })),
                    )
                    .into_any_element(),
            )
        }
        for (ix, item) in q.items.iter().enumerate() {
            let key = item.id;
            let shots = item.files.iter().filter(|a| a.size.is_some());
            let others = item.files.iter().filter(|a| a.size.is_none()).count();
            let text = item.text.split_whitespace().take(24).collect::<Vec<_>>();
            let mut row = pill::line()
                .pr(px(2.))
                .child(ui::glyph("queue", 12., DIM))
                .children(shots.take(3).map(|a| pictures::small(a, 18.)))
                .when(others > 0, |d| {
                    d.child(ui::glyph("clip", 12., DIM))
                        .child(pill::soft(others.to_string()))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.5))
                        .child(text.join(" ")),
                );
            if c.status == "En cours" {
                row = row.child(
                    tool(
                        "bolt",
                        "Envoyer maintenant à l’agent qui travaille",
                        ("steer-pending", key),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.steer_queued(key, cx))),
                )
            }
            if ix > 0 {
                row = row.child(tool("up", "Remonter d’une place", ("raise", key)).on_click(
                    cx.listener(move |s, _, _, cx| {
                        let items = &mut s.chats[s.index].queue.items;
                        if let Some(i) = items.iter().position(|i| i.id == key).filter(|i| *i > 0) {
                            items.swap(i, i - 1);
                            cx.notify()
                        }
                    }),
                ))
            }
            row = row
                .child(
                    tool("rename", "Retirer et modifier", ("edit-pending", key))
                        .on_click(cx.listener(move |s, _, w, cx| s.edit_queued(key, ix, w, cx))),
                )
                .child(
                    tool("close", "Retirer de la file", ("delete-pending", key)).on_click(
                        cx.listener(move |s, _, _, cx| {
                            let c = &mut s.chats[s.index];
                            c.queue.pop(key);
                            c.draft.error.clear();
                            cx.notify()
                        }),
                    ),
                );
            rows.push(row.into_any_element())
        }
        if q.waiting() && matches!(c.status, "En cours" | "Prêt") {
            rows.push(
                pill::line()
                    .bg(rgba(0))
                    .justify_center()
                    .id("queue-pause")
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(0xffffff0b)))
                    .child(ui::glyph(if q.paused { "play" } else { "pause" }, 12., DIM))
                    .child(pill::soft(if q.paused {
                        "Reprendre l’envoi"
                    } else {
                        "Suspendre la file"
                    }))
                    .on_click(cx.listener(|s, _, _, cx| s.toggle_queue(cx)))
                    .into_any_element(),
            )
        }
        rows
    }
    fn edit_queued(&mut self, key: usize, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.chats[self.index];
        if !c.editor.read(cx).content.is_empty() || !c.draft.files.is_empty() {
            c.draft.error = "Vide le brouillon avant de modifier ce message.".into();
            c.queue.pause()
        } else if let Some(item) = c.queue.pop(key) {
            c.queue.pause();
            c.queue.edit = Some(ix);
            c.draft.error.clear();
            c.editor
                .update(cx, |e, cx| e.replace_text_in_range(None, &item.text, w, cx));
            c.draft.files = item.files;
            w.focus(&c.editor.focus_handle(cx));
        }
        cx.notify()
    }
}
#[cfg(test)]
mod tests {
    use super::{Attachment, Duration, End, Instant, Item, Queue};
    fn later() -> Instant {
        Instant::now() + Duration::from_secs(10)
    }
    fn queue(texts: &[&str]) -> Queue {
        let mut q = Queue::default();
        for t in texts {
            q.push(t.to_string(), vec![]).unwrap();
        }
        q
    }
    fn restored(texts: &[&str]) -> Queue {
        Queue::restore(texts.iter().map(|t| t.to_string()).collect(), vec![])
    }
    #[test]
    fn success_releases_exactly_one_in_order() {
        let mut q = queue(&["premier", "second"]);
        assert!(q.due(later()).is_none());
        q.finish(End::Success, Instant::now());
        assert!(q.due(Instant::now()).is_none());
        let first = q.due(later()).unwrap();
        assert_eq!(first.text, "premier");
        q.next = None;
        q.pop(first.id);
        assert!(q.due(later()).is_none());
        assert_eq!(q.snapshot(), ["second"]);
    }
    #[test]
    fn no_automatic_retry() {
        for end in [
            End::Cancelled,
            End::Limit,
            End::Refused,
            End::Unknown,
            End::Failed,
        ] {
            let mut q = queue(&["attendre"]);
            q.finish(end, Instant::now());
            assert!(q.paused && q.due(later()).is_none());
            let mut back = Queue::restore(q.snapshot(), q.files());
            back.finish(End::Success, Instant::now());
            assert!(back.due(later()).is_none());
            assert_eq!(back.len(), 1)
        }
    }
    #[test]
    fn edit_keeps_place_and_requires_resume() {
        let mut q = restored(&["a", "b"]);
        q.pop(1);
        q.edit = Some(0);
        q.push("aa".into(), vec![]).unwrap();
        assert_eq!(q.snapshot(), ["aa", "b"]);
        assert!(q.paused && !q.editing());
    }
    #[test]
    fn files_stay_with_their_message() {
        let shot = Attachment {
            path: "/tmp/a.png".into(),
            size: Some((2, 1)),
        };
        let mut q = queue(&["sans"]);
        q.push("avec".into(), vec![shot.clone()]).unwrap();
        let mut back = Queue::restore(q.snapshot(), q.files());
        assert_eq!(back.files(), [vec![], vec![shot]]);
        // Spaces written by an older version have no list of files.
        assert_eq!(restored(&["x", "y"]).files().len(), 2);
        assert_eq!(back.pop(2).unwrap().files.len(), 1);
    }
    #[test]
    fn unread_redirections_come_back_first_and_in_order() {
        let mut q = queue(&["ensuite"]);
        let item = |text: &str| Item {
            text: text.into(),
            ..Default::default()
        };
        q.give_back(vec![item("un"), item("deux")]);
        assert_eq!(q.snapshot(), ["un", "deux", "ensuite"]);
        let first = q.items.front().unwrap().id;
        assert_eq!(q.items.iter().filter(|i| i.id == first).count(), 1);
    }
}
