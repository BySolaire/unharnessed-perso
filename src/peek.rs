//! Read-only inspection of ACP-provided diffs or the last local turn snapshot.
//! No paths from ACP are opened. No new request, no hidden consent, no disk writes.
use super::*;

const SIDE: usize = 160 * 1024;
const ROWS: usize = 1000;
#[derive(Clone, Debug)]
pub struct Offer {
    pub path: String,
    pub old: String,
    pub new: String,
}
impl Offer {
    pub fn parse(call: &serde_json::Value) -> Option<Self> {
        let d = call["content"]
            .as_array()?
            .iter()
            .take(64)
            .find(|b| b["type"] == "diff")?;
        let path = d["path"].as_str()?;
        let old = if d["oldText"].is_null() {
            ""
        } else {
            d["oldText"].as_str()?
        };
        let new = d["newText"].as_str()?;
        if path.is_empty()
            || path.len() > 1024
            || path.chars().any(char::is_control)
            || old.len() > SIDE
            || new.len() > SIDE
            || old == new
        {
            return None;
        }
        Some(Self {
            path: path.to_owned(),
            old: old.to_owned(),
            new: new.to_owned(),
        })
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Ask(u64),
    Turn(usize),
    Tool(usize),
}
struct Source<'a> {
    kind: Kind,
    title: String,
    old: &'a str,
    new: &'a str,
}
struct Line {
    a: Option<usize>,
    b: Option<usize>,
    content: SharedString,
}
#[derive(Default)]
pub struct Peek {
    kind: Option<Kind>,
    title: String,
    rows: Vec<Line>,
    view: usize,
    limited: bool,
    scroll: ScrollHandle,
    reading: ScrollHandle,
    context: Vec<(bool, String)>,
    animation: motion::Slide<155>,
    pub focused: bool,
}
fn prepare(s: Source) -> Peek {
    let mut p = Peek {
        kind: Some(s.kind),
        title: s.title,
        ..Default::default()
    };
    let mut extract = |t: &str| {
        let mut end = t.len().min(SIDE);
        while !t.is_char_boundary(end) {
            end -= 1
        }
        let mut lines = vec![];
        for l in t[..end].split_inclusive('\n').take(ROWS + 1) {
            if lines.len() == ROWS {
                break;
            }
            lines.push(l.to_string())
        }
        if lines.iter().map(|l| l.len()).sum::<usize>() != t.len() {
            p.limited = true
        }
        lines
    };
    let a = extract(s.old);
    let b = extract(s.new);
    let mut add = |ia: Option<usize>, ib: Option<usize>| {
        let line = ia
            .and_then(|i| a.get(i))
            .or_else(|| ib.and_then(|i| b.get(i)))
            .map(String::as_str)
            .unwrap_or("");
        let mut text = line
            .trim_end_matches(['\n', '\r'])
            .chars()
            .take(480)
            .collect::<String>()
            .replace('\t', "    ");
        if line.chars().nth(480).is_some() {
            text.push('…');
            p.limited = true
        }
        if !line.ends_with('\n') {
            text.push_str("  ∅ LF")
        } else if line.ends_with("\r\n") {
            text.push_str("  ↵")
        }
        p.rows.push(Line {
            a: ia,
            b: ib,
            content: text.into(),
        });
    };
    if matches!(s.kind, Kind::Tool(_)) {
        for i in 0..b.len() {
            add(Some(i), Some(i))
        }
    } else {
        for op in similar::capture_diff_slices_deadline(
            similar::Algorithm::Myers,
            &a,
            &b,
            Some(std::time::Instant::now() + Duration::from_millis(12)),
        ) {
            let (tag, x, y) = op.as_tag_tuple();
            if tag == similar::DiffTag::Equal {
                for (i, j) in x.zip(y) {
                    add(Some(i), Some(j))
                }
            } else {
                for i in x {
                    add(Some(i), None)
                }
                for j in y {
                    add(None, Some(j))
                }
            }
        }
    }
    p
}
impl Chat {
    fn inspect_source(&self) -> Option<Source<'_>> {
        if self.dormant || self.browsing {
            return None;
        }
        if let Some(q) = &self.run.permission
            && let Some(diff) = &q.offer
        {
            return Some(Source {
                kind: Kind::Ask(q.token),
                title: diff.path.clone(),
                old: &diff.old,
                new: &diff.new,
            });
        }
        if self.run.start.is_none()
            && let Some((id, file)) = self.review.preview_file()
        {
            return Some(Source {
                kind: Kind::Turn(id),
                title: file.path.display().to_string(),
                old: file.before.as_deref().unwrap_or(""),
                new: file.after.as_deref().unwrap_or(""),
            });
        }
        let start = self.run.start.map(|(i, _)| i).unwrap_or_else(|| {
            self.log
                .iter()
                .rposition(|(r, _)| *r == "Vous")
                .unwrap_or(0)
        });
        let (ix, cell) = self
            .log
            .iter()
            .enumerate()
            .skip(start)
            .rev()
            .filter(|(_, (r, _))| *r == "Cellule")
            .filter_map(|(i, (_, key))| Some((i, self.cells.get(key)?)))
            .find(|(_, c)| !c.code.is_empty())?;
        Some(Source {
            kind: Kind::Tool(ix),
            title: cell.title.clone(),
            old: "",
            new: &cell.code,
        })
    }
    pub fn inspectable(&self) -> bool {
        self.inspect_source().is_some()
    }
    pub fn inspecting(&self) -> bool {
        self.peek.kind.is_some() && !self.dormant && !self.browsing
    }
    pub fn close_peek(&mut self) {
        self.peek = Peek::default()
    }
    pub fn open_peek(&mut self) {
        let Some(src) = self.inspect_source() else {
            return;
        };
        let mut p = prepare(src);
        let anchor = self.thread.anchor().min(self.log.len());
        let start = anchor.saturating_sub(6);
        p.context = self
            .log
            .iter()
            .skip(start)
            .filter(|(r, _)| matches!(*r, "Vous" | "Unharnessed"))
            .take(10)
            .map(|(r, t)| (*r == "Vous", t.chars().take(1700).collect()))
            .collect();
        p.focused = true;
        self.peek = p;
    }
    pub fn peek_animation(&mut self, w: &Window) -> f32 {
        if self.inspecting() {
            self.peek.animation.sample(true, w)
        } else {
            self.peek.animation.sample(false, w);
            0.
        }
    }
}
impl Desk {
    pub fn toggle_peek(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() || self.composing(cx) {
            return;
        }
        let Some(c) = self
            .chats
            .get_mut(self.index)
            .filter(|c| !c.dormant && !c.browsing)
        else {
            return;
        };
        if c.inspecting() {
            c.close_peek();
            w.focus(&c.editor.focus_handle(cx))
        } else if c.inspectable() {
            c.dismiss(cx);
            c.open_peek();
            w.focus(&self.focus)
        } else {
            return;
        }
        cx.notify()
    }
    pub fn peek_arrow(&mut self, step: isize, w: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_none()
            && self.focus.is_focused(w)
            && let Some(c) = self
                .chats
                .get_mut(self.index)
                .filter(|c| c.inspecting() && c.peek.focused)
        {
            c.peek
                .select((c.peek.view as isize + step).rem_euclid(3) as usize);
            cx.notify()
        } else {
            cx.propagate()
        }
    }
}
impl Peek {
    fn select(&mut self, i: usize) {
        if !matches!(self.kind, Some(Kind::Tool(_))) {
            self.view = i;
            self.scroll = ScrollHandle::new();
        }
    }
    pub fn view(&self, m: look::Page, t: f32, cx: &mut Context<Desk>) -> Div {
        let split = m.width >= 888.;
        let w = if split {
            (m.width * 0.49).clamp(468., 570.).round()
        } else {
            m.width
        };
        let tool = matches!(self.kind, Some(Kind::Tool(_)));
        let mut head = row()
            .flex_shrink_0()
            .h(px(42.))
            .px_3()
            .gap_2()
            .child(ui::glyph("code6", 16., DIM))
            .child(
                label(chrome::caption(
                    self.title.clone(),
                    w - if tool { 98. } else { 284. },
                    13.,
                    cx,
                ))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(TEXT))
                .truncate()
                .min_w_0(),
            )
            .child(div().flex_1());
        if !tool {
            for (i, name) in ["Diff", "Avant", "Après"].into_iter().enumerate() {
                let chosen = self.view == i;
                head = head.child(
                    row()
                        .id(("preview-mode", i))
                        .px_2()
                        .rounded_md()
                        .h(px(25.))
                        .cursor_pointer()
                        .when(chosen, |d| d.bg(rgb(0x404042)))
                        .when(!chosen, |d| d.hover(|h| h.bg(rgba(0xffffff0e))))
                        .child(label(name).text_color(rgb(if chosen { TEXT } else { look::SOFT })))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let p = &mut s.chats[s.index].peek;
                            p.select(i);
                            p.focused = true;
                            w.focus(&s.focus);
                            cx.notify()
                        })),
                )
            }
        }
        head = head.child(
            ui::tinted_action("close", "Retour au fil  Échap", look::SOFT)
                .id("close-preview")
                .on_click(cx.listener(|s, _, w, cx| s.toggle_peek(w, cx))),
        );
        let count = self.rows.len();
        let visible = self.rows.iter().filter(|l| {
            self.view == 0 || self.view == 1 && l.a.is_some() || self.view == 2 && l.b.is_some()
        });
        let mut body = col()
            .min_h_0()
            .flex_1()
            .id("source-preview")
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .py_2()
            .font_family(ui::mono(cx))
            .text_size(px(12.5));
        let mut n = 0;
        for l in visible {
            n += 1;
            let (bg, tint, sign) = if self.view != 0 || l.a.is_some() && l.b.is_some() {
                (0x1a1a1b, DIM, " ")
            } else if l.a.is_none() {
                (0x1e332b, 0x93d7b4, "+")
            } else {
                (0x392429, 0xffabab, "−")
            };
            let number = if self.view == 1 { l.a } else { l.b.or(l.a) }.unwrap_or(0) + 1;
            body = body.child(
                row()
                    .bg(rgb(bg))
                    .w(px((l.content.chars().count() as f32 * 8. + 88.).max(w - 2.)))
                    .h(px(23.))
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .child(
                        div()
                            .w(px(49.))
                            .text_right()
                            .text_color(rgb(DIM))
                            .child(number.to_string()),
                    )
                    .child(
                        div()
                            .w(px(29.))
                            .text_center()
                            .text_color(rgb(tint))
                            .child(sign),
                    )
                    .child(l.content.clone()),
            );
        }
        let info = match self.kind {
            Some(Kind::Ask(_)) => "Proposition de l’outil · non appliquée par Perso",
            Some(Kind::Turn(_)) => "Dernier tour · comparaison locale",
            _ => "Entrée de l’outil · lecture seule",
        };
        let pane = col()
            .min_w_0()
            .w(px(w))
            .h_full()
            .bg(rgb(PANEL))
            .border_l_1()
            .border_color(rgb(EDGE))
            .child(head)
            .child(
                label(if self.limited {
                    format!("{info} · extrait limité")
                } else {
                    info.into()
                })
                .px_4()
                .pb_2(),
            )
            .when(n == 0, |d| {
                d.child(
                    label(if count == 0 {
                        "Aucun texte"
                    } else {
                        "Version vide"
                    })
                    .p_4(),
                )
            })
            .child(body)
            .child(
                row()
                    .h(px(35.))
                    .px_3()
                    .gap_2()
                    .justify_between()
                    .child(label("Lecture seule"))
                    .child(label(shortcuts::hint("⌘ J   Retour au fil"))),
            );
        row()
            .absolute()
            .inset_0()
            .size_full()
            .occlude()
            .bg(rgb(NIGHT))
            .when(split, |d| {
                d.child(
                    col()
                        .h_full()
                        .min_w_0()
                        .flex_1()
                        .id("preview-thread")
                        .overflow_y_scroll()
                        .track_scroll(&self.reading)
                        .p_5()
                        .gap_4()
                        .children(self.context.iter().map(|(user, text)| {
                            div()
                                .flex_shrink_0()
                                .text_size(px(14.))
                                .line_height(px(21.))
                                .when(*user, |d| d.bg(rgb(look::RAISED_2)).rounded_lg().p_3())
                                .child(text.clone())
                        }))
                        .when(self.context.is_empty(), |d| d.child(label("Conversation"))),
                )
            })
            .child(pane.relative().left(px(14. * (1. - t))).opacity(t))
    }
}
#[cfg(test)]
mod tests {
    use super::{Kind, Offer, SIDE, Source, prepare};
    use serde_json::json;
    #[test]
    fn acp_content_only() {
        let v =
            json!({"content":[{"type":"diff","path":"test.rs","oldText":"old","newText":"new"}]});
        let d = Offer::parse(&v).unwrap();
        assert_eq!(d.old, "old");
        assert_eq!(d.new, "new");
        assert!(Offer::parse(&v["content"][0]).is_none());
    }
    #[test]
    fn invalid_proposals_are_not_substituted() {
        for path in ["", "a\nb"] {
            assert!(
                Offer::parse(&json!({"content":[{"type":"diff","path":path,"newText":"sample"}]}))
                    .is_none()
            )
        }
        let text = "a".repeat(SIDE + 1);
        assert!(
            Offer::parse(&json!({"content":[{"type":"diff","path":"a","newText":text}]})).is_none()
        );
    }
    #[test]
    fn diff_preview_does_not_invent_lines() {
        let p = prepare(Source {
            kind: Kind::Ask(2),
            title: "c".into(),
            old: "x\na\n",
            new: "x\nb\n",
        });
        assert_eq!(
            p.rows.iter().map(|l| (l.a, l.b)).collect::<Vec<_>>(),
            vec![(Some(0), Some(0)), (Some(1), None), (None, Some(1))]
        );
        assert!(!p.limited);
    }
}
