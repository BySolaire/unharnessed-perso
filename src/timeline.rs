//! Presentation state is indexed by transcript row, not by frame or model token.
use super::*;
use agent::End;
use std::{collections::HashMap, time::Instant};
/// A wall-clock label belongs only to a turn completed in this window. Replay
/// has no reliable per-message timestamps; never substitute the time of loading.
fn local_clock() -> Option<String> {
    let now: libc::time_t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs()
        .try_into()
        .ok()?;
    let mut tm = std::mem::MaybeUninit::uninit();
    // SAFETY: localtime_r writes to the caller's own tm and returns null on failure.
    let t = unsafe { libc::localtime_r(&now, tm.as_mut_ptr()).as_ref()? };
    Some(format!("{:02}:{:02}", t.tm_hour, t.tm_min))
}
const OK: u32 = 0x8dd9bc;
const WARN: u32 = 0xf5ae93;
#[derive(Default)]
pub struct Run {
    clock: u64,
    pub orb: std::cell::RefCell<orb::Morph>,
    pub completed_at: HashMap<usize, String>,
    plans: HashMap<usize, Vec<agent::Step>>,
    pub permission: Option<crate::permission::Question>,
    pub start: Option<(usize, Instant)>,
    pub usage: agent::Usage,
    pub actions: usize,
    pub failed: usize,
    pub ended: HashMap<usize, (End, Duration, usize, usize)>,
    pub folded: HashMap<usize, bool>,
    pub revealed: std::collections::HashSet<usize>,
    pub copied: Option<(usize, bool, Instant)>,
    pub keys: HashMap<String, String>,
}
impl Run {
    /// Keyed to the prompt, never added to or interleaved with streamed text.
    pub fn update_plan(&mut self, steps: Vec<agent::Step>) {
        let Some((prompt, _)) = self.start else {
            return;
        };
        if steps.is_empty() {
            self.plans.remove(&prompt);
        } else {
            self.plans.insert(prompt, steps);
        }
    }
    pub fn tick_clock(&mut self) -> bool {
        let Some((_, start)) = self.start else {
            return false;
        };
        let seconds = start.elapsed().as_secs();
        std::mem::replace(&mut self.clock, seconds) != seconds
    }

    pub fn begin(&mut self, ix: usize) {
        self.start = Some((ix, Instant::now()));
        self.clock = 0;
        self.orb = Default::default();
        self.actions = 0;
        self.failed = 0;
        self.keys.clear()
    }
    pub fn finish(&mut self, end: End, at: usize) {
        if let Some((_, t)) = self.start.take() {
            if let Some(time) = local_clock() {
                self.completed_at.insert(at, time);
            }
            self.ended
                .insert(at, (end, t.elapsed(), self.actions, self.failed));
        }
    }
}
pub fn duration(t: Duration) -> String {
    let n = t.as_secs();
    if n >= 60 {
        format!("{} min {:02} s", n / 60, n % 60)
    } else if t.as_millis() == 0 {
        "< 1 ms".into()
    } else if n < 1 {
        format!("{} ms", t.as_millis())
    } else {
        format!("{n} s")
    }
}
/// `4s`, `2m 45s`, `1h 03m`: short enough for a pill.
pub fn brief(t: Duration) -> String {
    match t.as_secs() {
        n @ 0..60 => format!("{n}s"),
        n @ 60..3600 => format!("{}m {:02}s", n / 60, n % 60),
        n => format!("{}h {:02}m", n / 3600, n % 3600 / 60),
    }
}
pub fn seconds(t: Duration) -> String {
    if t.as_secs() == 0 {
        "< 1 s".into()
    } else {
        duration(t)
    }
}
pub(super) fn actions(n: usize) -> String {
    format!("{n} action{}", if n == 1 { "" } else { "s" })
}
pub(super) fn money(x: f64) -> String {
    if x > 0. && x < 0.0001 {
        "< 0,0001 $".into()
    } else {
        format!("{x:.4} $").replace('.', ",")
    }
}
pub(super) fn number(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('\u{202f}')
        }
        out.push(ch)
    }
    out
}
fn step_text(plan: &[agent::Step], live: bool) -> String {
    if live
        && let Some(n) = plan
            .iter()
            .position(|v| v.status == agent::StepStatus::InProgress)
    {
        return format!("Étape {} sur {}", n + 1, plan.len());
    }
    progress(plan)
}
fn progress(plan: &[agent::Step]) -> String {
    let completed = plan
        .iter()
        .filter(|s| s.status == agent::StepStatus::Completed)
        .count();
    format!(
        "{completed}/{} étape{}",
        plan.len(),
        if plan.len() > 1 { "s" } else { "" }
    )
}
fn checklist(plan: &[agent::Step], live: bool) -> Div {
    use agent::StepStatus::*;
    col()
        .mt_2()
        .mb_2()
        .w_full()
        .max_w(px(448.))
        .rounded(px(11.))
        .border_1()
        .border_color(rgba(0xffffff0d))
        .bg(rgba(0x1b1b1c9a))
        .p_3()
        .gap(px(4.))
        .child(
            row()
                .gap_2()
                .mb_1()
                .child(
                    label("Plan")
                        .text_color(rgb(0xc9c9ce))
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(div().flex_1())
                .child(label(progress(plan))),
        )
        .children(plan.iter().map(|step| {
            let done = step.status == Completed;
            let current = step.status == InProgress && live;
            let mark = if done {
                ui::glyph("check", 13., DIM).into_any_element()
            } else if current {
                ui::orb().into_any_element()
            } else {
                div()
                    .size(px(9.))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(0x606470))
                    .into_any_element()
            };
            row()
                .gap_2()
                .min_h(px(24.))
                .child(
                    row()
                        .w(px(18.))
                        .justify_center()
                        .flex_shrink_0()
                        .child(mark),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .text_size(px(13.5))
                        .text_color(rgb(if done { DIM } else { TEXT }))
                        .when(done, |d| d.line_through())
                        .child(step.content.clone()),
                )
        }))
}
fn is_step(role: &str) -> bool {
    matches!(role, "Cellule" | "Réflexion" | "Activité")
}
impl Chat {
    fn activity(&self, i: usize, end: usize, cx: &mut Context<Desk>) -> Div {
        let count = end - i;
        let entries = &self.log[i..i + count];
        let mut failures = 0;
        let mut live = false;
        let mut calls = 0;
        let mut inspected = false;
        let mut thought = false;
        let mut time = Duration::ZERO;
        let mut notice = false;
        for (ix, (role, key)) in entries.iter().enumerate() {
            match *role {
                "Cellule" => {
                    let Some(cell) = self.cells.get(key) else {
                        continue;
                    };
                    inspected |= cell.expanded;
                    calls += 1;
                    failures += usize::from(cell.status == "failed");
                    live |= cell.running();
                }
                "Réflexion" => {
                    inspected |= self.expanded_rows.contains(&(i + ix));
                    thought = true;
                    time += self.timings.get(&(i + ix)).copied().unwrap_or_default();
                    live |= self.thinking.is_some_and(|(r, _)| r == i + ix)
                }
                _ => notice = true,
            }
        }
        let prompt = i.checked_sub(1);
        let plan = prompt.and_then(|id| self.run.plans.get(&id));
        let running = self
            .run
            .start
            .filter(|(id, _)| end == self.log.len() && *id < i);
        let planning = running.is_some();
        let tools_open = self
            .run
            .folded
            .get(&i)
            .copied()
            .unwrap_or(inspected || failures > 0 || notice);
        let steps_open = self.run.revealed.contains(&i);
        let mut block = col().flex_shrink_0().gap(px(7.)).pb_1();
        let finished = self.run.ended.get(&end).filter(|(result, _, _, _)| {
            *result == End::Success
                && self
                    .log
                    .get(end)
                    .is_some_and(|(role, _)| *role == "Unharnessed")
        });
        let heading = row().w_full().gap(px(12.)).h(px(30.));
        if let Some((_, dt, _, _)) = finished {
            block = block.child(
                heading.child(ui::glyph("check", 16., OK)).child(
                    label(format!("Terminé en {}", seconds(*dt)))
                        .text_size(px(13.))
                        .text_color(rgb(look::SOFT)),
                ),
            );
        }
        let mut summary = row().gap_2().min_w_0().flex_wrap();
        if let Some(plan) = plan {
            let title = step_text(plan, planning);
            let mut marks = row().gap(px(3.));
            if plan.len() <= 6 {
                for step in plan {
                    marks = marks.child(div().rounded_full().w(px(13.)).h(px(3.)).bg(
                        match step.status {
                            agent::StepStatus::Completed => rgb(ICE),
                            agent::StepStatus::InProgress if planning => rgb(look::ICE),
                            _ => rgba(0xffffff29),
                        },
                    ))
                }
            }
            summary = summary.child(
                row()
                    .id(("plan-group", i))
                    .gap_2()
                    .h(px(28.))
                    .cursor_pointer()
                    .rounded_md()
                    .hover(|d| d.bg(rgba(0xffffff0b)))
                    .child(marks)
                    .child(label(title).text_color(rgb(look::SOFT)).text_size(px(13.)))
                    .child(motion::chevron(steps_open, false, 13.))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let v = &mut s.chats[s.index].run.revealed;
                        if !v.remove(&i) {
                            v.insert(i);
                        }
                        cx.notify()
                    })),
            );
        }
        if count > 0 {
            let mut text = if calls > 0 {
                actions(calls)
            } else if notice {
                "Activité".to_owned()
            } else if thought && !time.is_zero() && !planning {
                format!("Réflexion · {}", seconds(time))
            } else {
                "Réflexion".to_owned()
            };
            if failures > 0 {
                text.push_str(&format!(" · {failures} en échec"))
            }
            if live && !planning && self.run.start.is_some() {
                text.push_str(" · en cours")
            }
            summary = summary
                .when(plan.is_some(), |d| {
                    d.child(div().h(px(13.)).w(px(1.)).bg(rgb(EDGE)).mx_1())
                })
                .child(
                    row()
                        .id(("step-group", i))
                        .h(px(28.))
                        .rounded_md()
                        .gap_2()
                        .cursor_pointer()
                        .hover(|d| d.bg(rgba(0xffffff0b)))
                        .child(
                            label(text)
                                .text_size(px(13.))
                                .text_color(rgb(if failures > 0 { WARN } else { look::SOFT })),
                        )
                        .child(motion::chevron(tools_open, false, 13.))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.chats[s.index].run.folded.insert(i, !tools_open);
                            cx.notify()
                        })),
                );
        }
        if count > 0 || plan.is_some() {
            block = block.child(summary);
        }
        if let Some(plan) = plan
            && steps_open
        {
            block = block.child(checklist(plan, planning));
        }
        if !tools_open {
            return block;
        }
        for (offset, (role, key)) in entries.iter().enumerate() {
            let j = i + offset;
            let mut dot = DIM;
            let item = match *role {
                "Cellule" => {
                    let Some(cell) = self.cells.get(key) else {
                        continue;
                    };
                    dot = if cell.running() {
                        ICE
                    } else if cell.status == "failed" {
                        WARN
                    } else if cell.status == "completed" {
                        OK
                    } else {
                        DIM
                    };
                    cell.view(key, j, self, cx)
                }
                "Réflexion" => {
                    if self.thinking.is_some_and(|(r, _)| r == j) {
                        dot = ICE
                    }
                    message(self, j, role, key, false, cx)
                }
                _ => row()
                    .min_h(px(27.))
                    .child(label(key.clone()).text_color(rgb(0xc3c3c9))),
            };
            let track = div()
                .w(px(13.))
                .flex_shrink_0()
                .relative()
                .when(count > 1, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(6.))
                            .w(px(1.))
                            .bg(rgb(0x36363b))
                            .top(px(if offset == 0 { 14. } else { 0. }))
                            .when(offset + 1 < count, |d| d.bottom_0())
                            .when(offset + 1 == count, |d| d.h(px(14.))),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .top(px(10.))
                        .left(px(3.))
                        .size(px(7.))
                        .rounded_full()
                        .bg(rgb(dot))
                        .border_1()
                        .border_color(rgb(NIGHT)),
                );
            block = block.child(
                div()
                    .flex()
                    .gap_2()
                    .child(track)
                    .child(col().flex_1().min_w_0().child(item)),
            );
        }
        block
    }
    pub fn tint(&self) -> u32 {
        models::tint(models::brand(&self.config))
    }
    /// Done, total and name of the step in progress.
    pub fn current_step(&self) -> Option<(usize, usize, String)> {
        use agent::StepStatus::*;
        let (prompt, _) = self.run.start?;
        let plan = self.run.plans.get(&prompt)?;
        let done = plan.iter().filter(|s| s.status == Completed).count();
        let step = plan
            .iter()
            .find(|s| s.status == InProgress)
            .or_else(|| plan.iter().find(|s| s.status == Pending))?;
        Some((done, plan.len(), step.content.clone()))
    }
    pub fn live_phase(&self) -> (orb::Orb, String) {
        use orb::Orb::*;
        if self.run.permission.is_some() {
            return (Hold, "En attente de ton accord".into());
        }
        if self.status == "Arrêt…" {
            return (Fold, "Arrêt en cours".into());
        }
        if self.run.usage.compacting {
            return (Fold, "Condensation du contexte".into());
        }
        if self.thinking.is_some() {
            return (Think, "Réflexion".into());
        }
        if let Some((start, _)) = self.run.start {
            if let Some(cell) = self.log[start..]
                .iter()
                .rev()
                .filter(|(r, _)| *r == "Cellule")
                .filter_map(|(_, id)| self.cells.get(id))
                .find(|c| c.running())
            {
                return if cell.python() {
                    (Run, "Exécution Python".into())
                } else {
                    (orb::Orb::tool(&cell.title), cell.title.clone())
                };
            }
        }
        if matches!(self.log.last(), Some(("Unharnessed", _))) {
            (Write, "Rédaction".into())
        } else if self.run.actions > 0 {
            (Search, "Analyse des résultats".into())
        } else {
            (Wake, "Préparation".into())
        }
    }
}
// Keep the append-only log as the source of truth. A list item is a message
// or a bounded group of adjacent activity. Changes to the streaming tail do
// not move the logical scroll anchor of someone reading earlier messages.
#[derive(Default)]
struct Rows {
    indexed: usize,
    starts: Vec<usize>,
}
const GROUP: usize = 64;
impl Rows {
    fn extend(&mut self, log: &[(&str, String)]) {
        for i in self.indexed..log.len() {
            if i == 0
                || !is_step(log[i].0)
                || !is_step(log[i - 1].0)
                || i - self.starts.last().copied().unwrap_or(0) >= GROUP
            {
                self.starts.push(i)
            }
        }
        self.indexed = log.len();
    }
    fn range(&self, row: usize) -> std::ops::Range<usize> {
        self.starts[row]..self.starts.get(row + 1).copied().unwrap_or(self.indexed)
    }
}
pub struct Thread {
    rows: std::cell::RefCell<Rows>,
    state: ListState,
}
impl Default for Thread {
    fn default() -> Self {
        Self {
            rows: Default::default(),
            state: ListState::new(0, ListAlignment::Bottom, px(900.)),
        }
    }
}
impl Thread {
    pub fn anchor(&self) -> usize {
        let rows = self.rows.borrow();
        rows.starts
            .get(self.state.logical_scroll_top().item_ix)
            .copied()
            .unwrap_or(rows.indexed)
    }
    /// Row heights depend on the reading size.
    pub fn remeasure(&self) {
        self.state.reset(self.state.item_count());
    }
    pub fn away(&self) -> bool {
        self.state.logical_scroll_top().item_ix < self.state.item_count()
    }
    pub fn bottom(&self) {
        // An explicit jump must discard disjoint measured islands: GPUI counts
        // unmeasured rows between them as zero pixels during fast scrolling.
        if self.away() {
            self.state.reset(self.state.item_count());
        }
    }
    fn sync(&self, log: &[(&str, String)]) {
        let mut rows = self.rows.borrow_mut();
        let old = rows.starts.len();
        rows.extend(log);
        let added = rows.starts.len() - old;
        if added > 32 && old > 0 && !self.away() {
            self.state.reset(rows.starts.len());
        } else if added > 0 {
            self.state.splice(old..old, added)
        }
    }
}
impl Chat {
    pub fn seek_passage(&mut self, passage: &search::Passage) {
        let Some(i) = passage.locate(&self.log) else {
            return;
        };
        self.thread.sync(&self.log);
        let rows = self.thread.rows.borrow();
        let Ok(item_ix) = rows.starts.binary_search(&i) else {
            return;
        };
        self.thread.state.reset(rows.starts.len());
        self.thread.state.scroll_to(ListOffset {
            item_ix,
            // Leave a narrow gutter so the first glyph is not flush with the title bar.
            offset_in_item: px(if item_ix == 0 { 0. } else { -12. }),
        });
        self.located = Some((i, Instant::now()));
    }
    fn transcript_row(
        &self,
        row_ix: usize,
        short: bool,
        width: Pixels,
        cx: &mut Context<Desk>,
    ) -> AnyElement {
        let range = self.thread.rows.borrow().range(row_ix);
        let i = range.start;
        let (role, msg) = &self.log[i];
        let live = self.status == "En cours";
        let gap = px(match (*role, short) {
            ("Vous", false) => 35.,
            ("Vous", true) => 13.,
            ("Relais", _) => 8.,
            _ if is_step(role) => 9.,
            (_, true) => 12.,
            _ => 18.,
        });
        // Infer measures with MinContent before the final list pass. Use
        // the actual reading width in both passes so wrapped text does not
        // push the first bubble above the visible area of a short thread.
        let mut item = col()
            .w(width)
            .gap(gap)
            .pb(gap)
            .when(i == 0, |d| d.pt(px(if short { 18. } else { 32. })))
            .when(self.located.is_some_and(|(index, _)| index == i), |d| {
                d.relative().child(
                    div()
                        .absolute()
                        .left(px(-8.))
                        .right(px(-8.))
                        .top(px(if i == 0 {
                            if short { 5. } else { 11. }
                        } else {
                            -4.
                        }))
                        .bottom(gap - px(4.))
                        .rounded_lg()
                        .bg(rgba(0x86defc14)),
                )
            });
        if is_step(role) {
            item = item.child(self.activity(i, range.end, cx));
        } else {
            let block = message(self, i, role, msg, short, cx);
            item = item.child(if live && i + 1 == self.log.len() {
                motion::appear(block, ("turn", i), 190, 5.)
            } else {
                block.into_any_element()
            });
        }
        if (self.run.plans.contains_key(&i)
            || (i + 1 == self.log.len() && !is_step(role) && self.run.start.is_some()))
            && !self.log.get(i + 1).is_some_and(|(role, _)| is_step(role))
        {
            item = item.child(self.activity(i + 1, i + 1, cx));
        }
        if let Some((end, dt, n, failed)) = self.run.ended.get(&(range.end - 1))
            && !(*end == End::Success && *role == "Unharnessed" && *failed == 0)
        {
            let mut info = vec![end.caption().to_string(), seconds(*dt)];
            if *n > 0 {
                info.push(actions(*n))
            }
            if *failed > 0 {
                info.push(format!("{failed} en échec"))
            }
            let color = if *end == End::Success { OK } else { WARN };
            item = item.child(
                row()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        svg()
                            .path(if *end == End::Success {
                                "check"
                            } else {
                                "alert"
                            })
                            .text_color(rgb(color))
                            .size(px(14.)),
                    )
                    .child(label(info.join("  ·  ")))
                    .child(div().flex_1().h(px(1.)).bg(rgb(0x1c232b)))
                    .into_any_element(),
            );
        }

        // Room for the pill, which floats over the end of the thread.
        if range.end == self.log.len() {
            item = item.pb(px(54.))
        }
        item.into_any_element()
    }
    pub fn transcript(
        &self,
        index: usize,
        short: bool,
        width: Pixels,
        gutter: Pixels,
        cx: &mut Context<Desk>,
    ) -> impl IntoElement + use<> {
        self.thread.sync(&self.log);
        let desk = cx.weak_entity();
        list(self.thread.state.clone(), move |ix, _, cx| {
            desk.update(cx, |s, cx| {
                div()
                    .pl(gutter)
                    .child(s.chats[index].transcript_row(ix, short, width, cx))
                    .into_any_element()
            })
            .unwrap_or_else(|_| div().into_any_element())
        })
        .with_sizing_behavior(ListSizingBehavior::Infer)
        .w_full()
        .min_h_0()
        .max_h_full()
    }
}
#[cfg(test)]
mod tests {
    use super::{Duration, money, number, seconds};
    #[test]
    fn plan_updates_replace_only_the_running_turn() {
        use crate::agent::{Step, StepStatus::*};
        let mut run = super::Run::default();
        let todo = || Step {
            content: "Vérifier".to_owned(),
            status: Pending,
        };
        run.update_plan(vec![todo()]);
        assert!(run.plans.is_empty());
        run.begin(7);
        run.update_plan(vec![todo(), todo()]);
        run.update_plan(vec![
            Step {
                content: "Examiner".to_owned(),
                status: Completed,
            },
            todo(),
            todo(),
        ]);
        assert_eq!(super::progress(&run.plans[&7]), "1/3 étapes");
        run.finish(super::End::Success, 10);
        run.update_plan(vec![]);
        run.begin(11);
        run.update_plan(vec![todo()]);
        run.update_plan(vec![]);
        assert!(run.plans.contains_key(&7));
        assert!(!run.plans.contains_key(&11));
    }
    #[test]
    fn usage_format() {
        assert_eq!(number(1200000), "1 200 000");
        assert_eq!(money(0.0012), "0,0012 $");
        assert_eq!(seconds(Duration::from_secs(122)), "2 min 02 s");
    }
    #[test]
    fn rows_cover_each_entry_once() {
        let mut rows = super::Rows::default();
        let mut log = vec![("Vous", String::new())];
        log.extend(vec![("Cellule", String::new()); super::GROUP * 3 + 1]);
        log.push(("Unharnessed", String::new()));
        for i in 0..=log.len() {
            rows.extend(&log[..i]);
        }
        assert_eq!(rows.starts.len(), 6);
        let all: Vec<_> = (0..rows.starts.len()).flat_map(|i| rows.range(i)).collect();
        assert_eq!(all, (0..log.len()).collect::<Vec<_>>());
    }
    #[test]
    fn append_preserves_reading_position() {
        let t = super::Thread::default();
        let log = vec![("Vous", String::new()); 1200];
        t.sync(&log[..751]);
        assert!(!t.away());
        t.state.scroll_to(super::ListOffset {
            item_ix: 112,
            offset_in_item: super::px(26.),
        });
        t.sync(&log);
        assert!(t.away());
        assert_eq!(t.state.logical_scroll_top().item_ix, 112);
        assert_eq!(t.state.logical_scroll_top().offset_in_item, super::px(26.));
        t.bottom();
        assert!(!t.away());
    }
}
