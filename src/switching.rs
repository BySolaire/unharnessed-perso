//! Navigation by stable conversation index; history is not a request to resume ACP.
use super::*;
const LIMIT: usize = 80;
#[derive(Default)]
pub struct Route {
    past: Vec<usize>,
    future: Vec<usize>,
    moving: bool,
}
fn push(v: &mut Vec<usize>, id: usize) {
    if v.last() != Some(&id) {
        if v.len() == LIMIT {
            v.remove(0);
        }
        v.push(id)
    }
}
impl Route {
    pub fn visit(&mut self, old: usize, new: usize) {
        if !self.moving && old != new {
            push(&mut self.past, old);
            self.future.clear()
        }
    }
    fn pop(&mut self, now: usize, back: bool, valid: impl Fn(usize) -> bool) -> Option<usize> {
        let (a, b) = if back {
            (&mut self.past, &mut self.future)
        } else {
            (&mut self.future, &mut self.past)
        };
        while let Some(id) = a.pop() {
            if id != now && valid(id) {
                push(b, now);
                return Some(id);
            }
        }
        None
    }
    pub fn available(&self, back: bool) -> bool {
        !(if back { &self.past } else { &self.future }).is_empty()
    }
}
pub fn reorder(ids: &mut [usize], from: usize, to: usize) {
    let (Some(a), Some(b)) = (
        ids.iter().position(|&i| i == from),
        ids.iter().position(|&i| i == to),
    ) else {
        return;
    };
    if a < b {
        ids[a..=b].rotate_left(1)
    } else if b < a {
        ids[b..=a].rotate_right(1)
    }
}
impl Desk {
    pub fn composing(&self, cx: &App) -> bool {
        self.welcome.read(cx).composing()
            || self.models.as_ref().is_some_and(|p| p.composing(cx))
            || self.chats.get(self.index).is_some_and(|c| {
                c.editor.read(cx).composing()
                    || c.dock
                        .book
                        .docs
                        .iter()
                        .any(|d| d.input.read(cx).composing())
            })
    }
    pub fn travel(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(cx) || self.overlay.is_some() {
            return;
        }
        let Some(id) = self.route.pop(self.index, back, |i| {
            i == usize::MAX || self.chats.get(i).is_some_and(|c| !c.meta.archived)
        }) else {
            return;
        };
        self.route.moving = true;
        if id == usize::MAX {
            self.home(w, cx)
        } else {
            self.reveal_tab(id, w, cx)
        }
        self.route.moving = false;
    }
    pub fn slot(&mut self, slot: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.take_model(slot, cx) {
            return;
        }
        if self.overlay.is_none()
            && !self.composing(cx)
            && let Some(&id) = self.tabs.get(slot)
        {
            self.reveal_tab(id, w, cx)
        }
    }
    pub fn roll(&mut self, forward: bool, w: &mut Window, cx: &mut Context<Self>) {
        let n = self.tabs.len();
        if n > 0 {
            let slot = self
                .tabs
                .iter()
                .position(|i| *i == self.index)
                .map(|p| {
                    if forward {
                        (p + 1) % n
                    } else {
                        (p + n - 1) % n
                    }
                })
                .unwrap_or(if forward { 0 } else { n - 1 });
            self.slot(slot, w, cx)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{LIMIT, Route, reorder};
    #[test]
    fn moving_a_tab_preserves_other_ids() {
        let mut open = [8, 1, 7, 9];
        reorder(&mut open, 1, 9);
        assert_eq!(open, [8, 7, 9, 1]);
        reorder(&mut open, 9, 8);
        reorder(&mut open, 9, 2);
        assert_eq!(open, [9, 8, 7, 1]);
    }
    #[test]
    fn history_skips_archives_and_branches() {
        let mut h = Route::default();
        h.visit(usize::MAX, 0);
        h.visit(0, 4);
        h.visit(4, 7);
        assert_eq!(h.pop(7, true, |i| i != 4), Some(0));
        assert_eq!(h.pop(0, true, |_| true), Some(usize::MAX));
        assert_eq!(h.pop(usize::MAX, false, |_| true), Some(0));
        h.visit(0, 1);
        assert!(!h.available(false));
    }
    #[test]
    fn bounded_history() {
        let mut h = Route::default();
        for i in 0..200 {
            h.visit(i, i + 1)
        }
        assert_eq!(h.past.len(), LIMIT);
    }
}
