//! The sidebar as an inbox: what needs the user, what rests, what works. A row
//! says what is waiting, not only that something is.
use super::*;
use std::{cell::RefCell, collections::HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Needs,
    Idle,
    Working,
    Later,
}
impl Group {
    const ALL: [Self; 4] = [Self::Needs, Self::Idle, Self::Working, Self::Later];
    fn title(self) -> &'static str {
        match self {
            Self::Needs => "À toi",
            Self::Idle => "Au repos",
            Self::Working => "En cours",
            Self::Later => "Plus tard",
        }
    }
}
impl Chat {
    /// Why this thread waits for the user, in its own words.
    pub fn waits_for(&self) -> Option<String> {
        if let Some(p) = &self.run.permission {
            let line = p.details.lines().map(str::trim).find(|l| l.len() > 1);
            return Some(line.unwrap_or(&p.title).to_owned());
        }
        if let Some((_, q)) = self.question() {
            return Some(q.title);
        }
        if self.pill.limit.as_ref().is_some_and(|l| !l.resume) {
            return Some("Limite d’usage atteinte".into());
        }
        if self.status == "Déconnecté" {
            return Some("Agent déconnecté".into());
        }
        match self.log.last() {
            Some(("Erreur", why)) if self.unread => Some(why.clone()),
            _ => None,
        }
    }
    pub fn group(&self) -> Group {
        if self.meta.until > 0 {
            Group::Later
        } else if self.waits_for().is_some() {
            Group::Needs
        } else if self.run.start.is_some() {
            Group::Working
        } else if self.unread {
            Group::Needs
        } else {
            Group::Idle
        }
    }
}
/// `maint.`, `4 min`, `3 h`, `2 j`.
fn ago(then: u64, now: u64) -> String {
    match now.saturating_sub(then) / 60 {
        _ if then == 0 => String::new(),
        0 => "maint.".into(),
        m @ 1..60 => format!("{m} min"),
        m @ 60..1440 => format!("{} h", m / 60),
        m => format!("{} j", m / 1440),
    }
}
/// Two letters and a stable colour, so that a project is known at a glance.
pub fn badge(name: &str) -> Div {
    let mut words = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty());
    let first = words.next().unwrap_or("?");
    let mut letters: String = first.chars().take(1).collect();
    letters.extend(
        words
            .next()
            .map_or_else(|| first.chars().nth(1), |w| w.chars().next()),
    );
    let hash = name.bytes().fold(2_166_136_261u32, |h, b| {
        (h ^ b as u32).wrapping_mul(16_777_619)
    });
    let hue = (hash % 360) as f32 / 360.;
    row()
        .size(px(15.))
        .flex_shrink_0()
        .justify_center()
        .rounded(px(4.))
        .bg(hsla(hue, 0.45, 0.24, 1.))
        .text_color(hsla(hue, 0.8, 0.78, 1.))
        .text_size(px(7.5))
        .font_weight(FontWeight::BOLD)
        .child(letters.to_uppercase())
}
const HEAD: f32 = 30.;
const LINE: f32 = 48.;
const SPACE: f32 = 10.;
/// Rows slide to their new place when a thread changes group.
#[derive(Default)]
pub struct Places(RefCell<HashMap<usize, motion::Spring>>);
impl Places {
    fn offset(&self, id: usize, y: f32, w: &Window) -> f32 {
        let mut map = self.0.borrow_mut();
        map.entry(id).or_default().to(y, w) - y
    }
}
impl Desk {
    pub fn inbox(&self, width: f32, w: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = pill::now();
        let mut out = vec![];
        let mut y = 0.;
        for group in Group::ALL {
            let mut ids: Vec<_> = (0..self.chats.len())
                .filter(|&i| !self.chats[i].meta.archived && self.chats[i].group() == group)
                .collect();
            if ids.is_empty() {
                continue;
            }
            ids.sort_by_key(|&i| {
                let c = &self.chats[i];
                (
                    group == Group::Needs && c.waits_for().is_none(),
                    c.meta.until,
                    !c.meta.pinned,
                    std::cmp::Reverse((c.meta.touched, i)),
                )
            });
            out.push(
                row()
                    .h(px(HEAD))
                    .px(px(10.))
                    .gap(px(6.))
                    .flex_shrink_0()
                    .text_size(px(12.5))
                    .child(label(group.title()).text_size(px(12.5)))
                    .child(
                        label(ids.len().to_string())
                            .text_size(px(12.))
                            .text_color(rgb(0x6f6f76)),
                    )
                    .into_any_element(),
            );
            y += HEAD;
            for i in ids {
                let shift = self.places.offset(i, y, w);
                out.push(self.inbox_row(i, group, width, now, shift, cx));
                y += LINE;
            }
            out.push(div().h(px(SPACE)).flex_shrink_0().into_any_element());
            y += SPACE;
        }
        out
    }
    fn inbox_row(
        &self,
        i: usize,
        group: Group,
        width: f32,
        now: u64,
        shift: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = &self.chats[i];
        let selected = i == self.index && self.settings.is_none();
        let project = navigation::project(&c.path);
        let why = c.waits_for();
        let time = match (group, c.run.start) {
            (Group::Working, Some((_, t))) => timeline::brief(t.elapsed())
                .split(' ')
                .next()
                .unwrap_or_default()
                .to_owned(),
            (Group::Later, _) => pill::clock(c.meta.until),
            _ => ago(c.meta.touched, now),
        };
        let bright = group != Group::Idle || selected;
        let name = SharedString::from(format!("inbox-{i}"));
        let room = width
            - 16.
            - 34.
            - match time.chars().count() {
                0 => 0.,
                n if n > 8 => 92.,
                _ => 46.,
            };
        let mark = match group {
            Group::Working => {
                let shape = orb::Morph::still(c.live_phase().0);
                orb::view(shape, c.tint(), 16.).into_any_element()
            }
            _ => div()
                .size(px(6.))
                .rounded_full()
                .when(why.is_some(), |d| d.bg(rgb(0xf2a55c)))
                .when(why.is_none() && group == Group::Needs, |d| d.bg(rgb(TEXT)))
                .into_any_element(),
        };
        let hint = format!("{project} · {}", c.title());
        row()
            .id(("inbox", i))
            .group(name.clone())
            .relative()
            .top(px(shift))
            .h(px(LINE - 2.))
            .mb(px(2.))
            .flex_shrink_0()
            .items_start()
            .pt(px(6.))
            .pr(px(8.))
            .rounded(px(9.))
            .cursor_pointer()
            .child(motion::group_surface(
                name.clone(),
                9.,
                0x262628,
                selected.then_some(0x323234),
            ))
            .child(
                row()
                    .w(px(26.))
                    .h(px(17.))
                    .flex_shrink_0()
                    .justify_center()
                    .child(mark),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        row()
                            .h(px(17.))
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_size(px(13.))
                                    .font_weight(if bright {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(rgb(if bright { TEXT } else { look::SOFT }))
                                    .child(chrome::caption(c.title(), room, 13., cx)),
                            )
                            .child(
                                label(time)
                                    .text_size(px(11.5))
                                    .whitespace_nowrap()
                                    .group_hover(name.clone(), |d| d.opacity(0.)),
                            ),
                    )
                    .child(
                        row()
                            .h(px(17.))
                            .gap(px(6.))
                            .child(badge(&project))
                            .child(
                                label(chrome::caption(why.unwrap_or(project), room + 18., 12., cx))
                                    .text_size(px(12.))
                                    .whitespace_nowrap()
                                    .min_w_0()
                                    .flex_1(),
                            )
                            .when(c.meta.pinned, |d| d.child(ui::glyph("pin", 11., DIM)))
                            .when(c.queue.waiting(), |d| {
                                d.child(
                                    label(format!("+{}", c.queue.len()))
                                        .text_size(px(11.))
                                        .text_color(rgb(ICE)),
                                )
                            }),
                    ),
            )
            .child(
                ui::action("more", "Options de la conversation")
                    .id(("inbox-more", i))
                    .absolute()
                    .top(px(3.))
                    .right(px(4.))
                    .size(px(22.))
                    .opacity(0.)
                    .group_hover(name, |d| d.opacity(1.))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        cx.stop_propagation();
                        s.context(i, false, w.mouse_position(), w, cx)
                    })),
            )
            .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(hint.clone())).into())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    s.context(i, false, e.position, w, cx)
                }),
            )
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                if !sys::context_click(&e.modifiers()) && !s.composing(cx) {
                    s.archived = false;
                    s.activate(i, w, cx)
                }
            }))
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::ago;
    #[test]
    fn times_stay_short_and_unknown_ones_are_not_invented() {
        assert_eq!(ago(0, 5000), "");
        assert_eq!(ago(1000, 1030), "maint.");
        assert_eq!(ago(1000, 1000 + 245), "4 min");
        assert_eq!(ago(1000, 1000 + 7300), "2 h");
        assert_eq!(ago(1000, 1000 + 200_000), "2 j");
        assert_eq!(ago(2000, 1000), "maint.");
    }
}
