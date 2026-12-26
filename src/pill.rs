//! Every notice shares one place, right above the draft. The pill changes its
//! mind instead of stacking: working, permission, question, limit, error.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Listening,
    Transcribing,
    Permission,
    Question,
    Limit,
    Error,
    Offline,
    Working,
    Queue,
    /// The account of this thread will not last.
    Low,
}
impl Kind {
    /// A decision is shown at once; the rest unfolds on request.
    fn asks(self) -> bool {
        matches!(self, Self::Permission | Self::Question)
    }
}
#[derive(Default)]
pub struct State {
    /// A notice whose usual form was changed by a click.
    turned: Option<Kind>,
    pub limit: Option<Limit>,
    /// The quota warning that was closed.
    pub quiet: Option<String>,
    /// Row of the last question that was answered or put aside.
    pub answered: Option<usize>,
}
impl State {
    pub fn toggle(&mut self, kind: Kind) {
        self.turned = (self.turned != Some(kind)).then_some(kind)
    }
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Limit {
    pub resets: Option<u64>,
    pub resume: bool,
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
/// `2026-12-24T11:09:00Z` as a Unix timestamp.
pub fn iso(text: &str) -> Option<u64> {
    let n = |a: usize, b: usize| text.get(a..b)?.parse::<i64>().ok();
    let b = text.as_bytes();
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') || !matches!(b.get(10), Some(b'T' | b' '))
    {
        return None;
    }
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (hour, min, sec) = (n(11, 13)?, n(14, 16)?, n(17, 19).unwrap_or(0));
    // Days from civil date, Howard Hinnant.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let year = y - era * 400;
    let day = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + year * 365 + year / 4 - year / 100 + day - 719_468;
    (days * 86_400 + hour * 3600 + min * 60 + sec)
        .try_into()
        .ok()
}
/// Read a provider error. Only a time written in the message is ever shown.
pub fn limit(reason: &str, now: u64) -> Option<Limit> {
    let text = reason.to_lowercase();
    let hit = [
        "usage limit",
        "rate limit",
        "limit reached",
        "quota",
        "resource has been exhausted",
    ];
    if !hit.iter().any(|k| text.contains(k)) {
        return None;
    }
    let mut resets = None;
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | '"' | ';'))
        .filter(|w| !w.is_empty())
        .collect();
    let mut wait = 0;
    for (i, word) in words.iter().enumerate() {
        let word = word.trim_end_matches('.');
        if let Some(at) = iso(&word.to_uppercase()) {
            resets = Some(at);
        } else if word.len() == 10
            && let Ok(at) = word.parse::<u64>()
        {
            resets = Some(at);
        }
        // `in 3h 20m`, `after 45 seconds`, `retry in 2 hours`.
        let split = word
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(word.len());
        if split == 0
            || !words[..i]
                .iter()
                .rev()
                .take(4)
                .any(|w| matches!(*w, "in" | "after"))
        {
            continue;
        }
        let Ok(n) = word[..split].parse::<u64>() else {
            continue;
        };
        let unit = if split < word.len() {
            &word[split..]
        } else {
            words.get(i + 1).copied().unwrap_or("")
        };
        wait += n * match unit.trim_end_matches('.') {
            "s" | "sec" | "secs" | "second" | "seconds" => 1,
            "m" | "min" | "mins" | "minute" | "minutes" => 60,
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
            "d" | "day" | "days" => 86_400,
            _ => 0,
        };
    }
    let resets = resets.or((wait > 0).then_some(now + wait));
    Some(Limit {
        resets: resets.filter(|t| *t > now && *t < now + 15 * 86_400),
        resume: false,
    })
}
/// `11:09`, with the day when it is not today.
pub fn clock(at: u64) -> String {
    let (Some(t), Some(today)) = (sys::local(at), sys::local(now())) else {
        return String::new();
    };
    let hour = format!("{:02}:{:02}", t.tm_hour, t.tm_min);
    if t.tm_yday == today.tm_yday {
        hour
    } else {
        format!("{:02}/{:02} à {hour}", t.tm_mday, t.tm_mon + 1)
    }
}

/// Added to the prompt of every agent, so that a choice can be shown as buttons.
/// The block stays readable for any other client of the same session.
pub const GUIDE: &str = "When you cannot continue without a choice from the user, end your message with one fenced code block whose language is `question`: the question on its first line, then two to six short options, one `- option` per line, the recommended one first. This app shows them as buttons. Never use it for anything else.";

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub title: String,
    pub options: Vec<String>,
}
impl Question {
    pub fn body(text: &str) -> Option<Self> {
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        let title = lines.next()?.to_owned();
        let options: Vec<_> = lines
            .filter_map(|l| {
                let l = l
                    .strip_prefix("- ")
                    .or_else(|| l.strip_prefix("* "))
                    .or_else(|| {
                        l.split_once(['.', ')'])
                            .filter(|(n, _)| n.len() == 1)
                            .map(|p| p.1)
                    })?;
                Some(l.trim().replace("**", ""))
            })
            .filter(|o| !o.is_empty())
            .take(6)
            .collect();
        (options.len() >= 2 && title.len() < 400).then_some(Self { title, options })
    }
    /// The block must end the message: otherwise the agent did not stop to ask.
    pub fn parse(message: &str) -> Option<Self> {
        let start = message.rfind("```question")?;
        let rest = &message[start + "```question".len()..];
        let (body, after) = rest.split_once("\n```")?;
        after.trim().is_empty().then(|| Self::body(body)).flatten()
    }
}

impl Chat {
    pub fn question(&self) -> Option<(usize, Question)> {
        if self.status != "Prêt" {
            return None;
        }
        let row = self.log.len().checked_sub(1)?;
        let (role, text) = &self.log[row];
        (*role == "Unharnessed" && self.pill.answered != Some(row))
            .then(|| Some((row, Question::parse(text)?)))?
    }
    pub fn notice(&self) -> Option<Kind> {
        Some(if self.run.permission.is_some() {
            Kind::Permission
        } else if !self.draft.error.is_empty() {
            Kind::Error
        } else if self.pill.limit.is_some() {
            Kind::Limit
        } else if self.question().is_some() {
            Kind::Question
        } else if self.status == "Déconnecté" {
            Kind::Offline
        } else if self.status != "Prêt" && !self.dormant && self.status != "Réglage…" {
            Kind::Working
        } else if self.queue.waiting() || self.queue.editing() {
            Kind::Queue
        } else if !self.dormant && self.low().is_some() {
            Kind::Low
        } else {
            return None;
        })
    }
    /// Resume a turn cut by a usage limit, at the time given by the provider.
    pub fn tick_limit(&mut self) -> bool {
        let due = self
            .pill
            .limit
            .as_ref()
            .is_some_and(|l| l.resume && l.resets.is_some_and(|t| now() > t + 5));
        if !due || self.status != "Prêt" {
            return false;
        }
        self.pill.limit = None;
        self.retry();
        true
    }
    pub fn retry(&mut self) {
        self.pill.limit = None;
        let text = "Reprends là où tu t’es arrêté.";
        self.queue.first(text.into());
    }
    /// Start the agent again on the same session, keeping the thread on screen.
    pub fn relaunch(&mut self) {
        if self.shared() {
            self.connect();
            return;
        }
        // A session without any message has no file yet.
        let file = self.meta.file.clone().filter(|f| f.is_file());
        let resume = file.map(|file| agent::Saved {
            id: self.saved_id.clone(),
            file,
            title: String::new(),
            date: String::new(),
        });
        let launch = cli::Launch {
            resume,
            instructions: GUIDE.into(),
            access: self.meta.access,
            ..Default::default()
        };
        self.agent = Agent::join(self.path.clone(), launch);
        self.status = "Connexion…";
    }
    fn command_line(&self) -> Option<String> {
        let cell = self
            .log
            .iter()
            .rev()
            .take(80)
            .filter(|(r, _)| *r == "Cellule")
            .filter_map(|(_, k)| self.cells.get(k))
            .find(|c| c.running())?;
        let line = cell.code.lines().map(str::trim).find(|l| {
            !l.is_empty()
                && !l.starts_with("import ")
                && !l.starts_with("from ")
                && !l.starts_with('#')
        });
        line.map(|l| l.chars().take(160).collect())
    }
}

/// Springs of the pill. They live with the window, not with a conversation, so
/// that switching threads also flows.
#[derive(Default)]
pub struct Motion {
    width: motion::Spring,
    height: motion::Spring,
    shown: motion::Slide<200>,
    last: (f32, f32),
}
pub struct Frame {
    pub width: f32,
    pub height: f32,
    pub alpha: f32,
}
impl Motion {
    pub fn sample(&mut self, target: Option<(f32, f32)>, w: &Window) -> Frame {
        let alpha = self.shown.sample(target.is_some(), w);
        if alpha < 0.02
            && let Some((width, height)) = target
        {
            // Appears from a small seed, not from the previous notice.
            self.width.snap(width * 0.72);
            self.height.snap(height * 0.72);
        }
        let (width, height) = target.unwrap_or((self.last.0 * 0.8, self.last.1.min(FOOT)));
        if target.is_some() {
            self.last = (width, height);
        }
        Frame {
            width: self.width.to(width, w),
            height: self.height.to(height, w),
            alpha,
        }
    }
}
pub const FOOT: f32 = 34.;
const ROW: f32 = 29.;
const AMBER: u32 = 0xf2a55c;
pub fn measure(text: &str, size: f32, weight: FontWeight, w: &Window) -> f32 {
    let mut face = font(".SystemUIFont");
    face.weight = weight;
    let run = TextRun {
        len: text.len(),
        font: face,
        color: rgb(TEXT).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = w
        .text_system()
        .shape_line(text.to_owned().into(), px(size), &[run], None);
    f32::from(line.width).ceil()
}
fn strong(text: impl Into<SharedString>) -> Div {
    strong_el(text.into())
}
fn strong_el(text: impl IntoElement) -> Div {
    div()
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(text)
}
pub fn soft(text: impl Into<SharedString>) -> Div {
    label(text).text_size(px(12.5)).whitespace_nowrap()
}
/// A line inside the unfolded pill.
pub fn line() -> Div {
    row()
        .h(px(ROW - 4.))
        .mb(px(4.))
        .px_2()
        .gap_2()
        .rounded(px(7.))
        .bg(rgba(0xffffff0b))
        .overflow_hidden()
}
/// What the pill shows, and the size it needs.
pub struct View {
    key: SharedString,
    width: f32,
    height: f32,
    body: Option<Div>,
    foot: Div,
    fold: Option<(Kind, bool)>,
}
impl View {
    pub fn size(&self) -> (f32, f32) {
        (self.width, self.height)
    }
}
/// Change the model of the thread, and resume the turn that a limit has cut.
fn relay_button(
    r: quota::Relay,
    resume: bool,
    w: &Window,
    cx: &mut Context<Desk>,
) -> (Stateful<Div>, f32) {
    let text = format!("Passer à {}", r.name);
    let wide = measure(&text, 12.5, FontWeight::MEDIUM, w) + 22.;
    let button = row()
        .id("relay")
        .h(px(26.))
        .w(px(wide))
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .bg(rgba(0xffffff14))
        .hover(|d| d.bg(rgba(0xffffff24)))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .child(text)
        .on_click(cx.listener(move |s, _, _, cx| {
            let c = &mut s.chats[s.index];
            c.wish("model", &r.model);
            if resume {
                c.retry()
            }
            cx.notify()
        }));
    (button, wide)
}
struct Foot {
    icon: AnyElement,
    title: String,
    note: String,
    /// Buttons and their width.
    tools: Option<(Div, f32)>,
}
impl Desk {
    pub fn pill_view(
        &self,
        c: &Chat,
        room: f32,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<View> {
        let voice = self.voice.as_ref().map(|v| {
            if v.finishing() {
                Kind::Transcribing
            } else {
                Kind::Listening
            }
        });
        let kind = voice.or_else(|| c.notice())?;
        if kind == Kind::Low && !self.quota_alerts {
            return None;
        }
        let open = kind.asks() != (c.pill.turned == Some(kind));
        let icon = |key: &'static str, ink: u32| ui::glyph(key, 15., ink).into_any_element();
        let mut lines: Vec<AnyElement> = vec![];
        let mut body: Option<(Div, f32, f32)> = None;
        let foot = match kind {
            Kind::Listening => {
                let levels = self
                    .voice
                    .as_ref()
                    .map(|v| v.levels.clone())
                    .unwrap_or_default();
                return Some(View {
                    key: "listening".into(),
                    width: 148.,
                    height: FOOT,
                    body: None,
                    foot: row()
                        .size_full()
                        .justify_center()
                        .child(dictation::meter(levels)),
                    fold: None,
                });
            }
            Kind::Transcribing => Foot {
                icon: orb::view(orb::Morph::still(orb::Orb::Fold), ICE, 18.).into_any_element(),
                title: "Transcription…".into(),
                note: String::new(),
                tools: None,
            },
            Kind::Permission => {
                if let Some((view, height)) = c.approval(self.index, cx) {
                    body = Some((view, 400., height));
                }
                Foot {
                    icon: icon("shield", AMBER),
                    title: "Autorisation".into(),
                    note: if open {
                        String::new()
                    } else {
                        c.run
                            .permission
                            .as_ref()
                            .map_or(String::new(), |p| p.title.clone())
                    },
                    tools: None,
                }
            }
            Kind::Question => {
                let (_, q) = c.question()?;
                let width = 440f32.min(room);
                let rows =
                    (measure(&q.title, 13.5, FontWeight::SEMIBOLD, w) / (width - 40.)).ceil();
                let height = 14. + rows * 19. + 8. + q.options.len() as f32 * 33. + 8.;
                body = Some((self.choices_view(&q, cx), width, height));
                Foot {
                    icon: icon("question", AMBER),
                    title: "Question".into(),
                    note: if open { String::new() } else { q.title },
                    tools: None,
                }
            }
            Kind::Limit => {
                let l = c.pill.limit.clone().unwrap_or_default();
                let (main, note) = match (l.resets, l.resume) {
                    (Some(t), false) => ("Reprendre au retour", format!("Retour {}", clock(t))),
                    (Some(t), true) => ("Annuler", format!("Reprise {}", clock(t))),
                    (None, _) => ("Réessayer", String::new()),
                };
                let armed = l.resume;
                let first = measure(main, 12.5, FontWeight::MEDIUM, w) + 22.;
                // Another account can go on at once, with the same thread.
                let other = c.relay().map(|r| relay_button(r, true, w, cx));
                let (other, more) = other.map_or((None, 0.), |(b, n)| (Some(b), n + 4.));
                let tools = row()
                    .gap_1()
                    .children(other)
                    .child(
                        row()
                            .id("limit-main")
                            .h(px(26.))
                            .w(px(first))
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .when(!armed, |d| d.bg(rgb(0xf6f6f7)).text_color(rgb(0x161617)))
                            .when(armed, |d| d.bg(rgba(0xffffff14)))
                            .hover(|d| d.opacity(0.88))
                            .child(main)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                let c = &mut s.chats[s.index];
                                match &mut c.pill.limit {
                                    Some(l) if l.resets.is_some() => l.resume = !l.resume,
                                    _ => c.retry(),
                                }
                                cx.notify()
                            })),
                    )
                    .child(
                        ui::square("limit-close", "close")
                            .size(px(24.))
                            .rounded_full()
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.chats[s.index].pill.limit = None;
                                cx.notify()
                            })),
                    );
                Foot {
                    icon: icon("gauge", AMBER),
                    title: "Limite atteinte".into(),
                    note,
                    tools: Some((tools, first + more + 28.)),
                }
            }
            Kind::Low => {
                let low = c.low()?;
                let other = c.relay().map(|r| relay_button(r, false, w, cx));
                let (other, more) = other.map_or((None, 0.), |(b, n)| (Some(b), n + 4.));
                let key = low.key;
                Foot {
                    icon: icon("gauge", AMBER),
                    title: low.account,
                    note: low.text,
                    tools: Some((
                        row().gap_1().children(other).child(
                            ui::square("low-close", "close")
                                .size(px(24.))
                                .rounded_full()
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.chats[s.index].pill.quiet = Some(key.clone());
                                    cx.notify()
                                })),
                        ),
                        more + 24.,
                    )),
                }
            }
            Kind::Error => Foot {
                icon: icon("alert", 0xff7a7a),
                title: "Erreur".into(),
                note: c.draft.error.clone(),
                tools: Some((
                    row().child(
                        ui::square("error-close", "close")
                            .size(px(24.))
                            .rounded_full()
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.chats[s.index].draft.error.clear();
                                cx.notify()
                            })),
                    ),
                    24.,
                )),
            },
            Kind::Offline => {
                let wide = measure("Relancer", 12.5, FontWeight::MEDIUM, w) + 22.;
                Foot {
                    icon: icon("offline", AMBER),
                    title: "Agent déconnecté".into(),
                    note: String::new(),
                    tools: Some((
                        row().child(
                            row()
                                .id("relaunch")
                                .h(px(26.))
                                .w(px(wide))
                                .justify_center()
                                .rounded_full()
                                .cursor_pointer()
                                .bg(rgba(0xffffff14))
                                .hover(|d| d.bg(rgba(0xffffff24)))
                                .text_size(px(12.5))
                                .child("Relancer")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.chats[s.index].relaunch();
                                    cx.notify()
                                })),
                        ),
                        wide,
                    )),
                }
            }
            Kind::Working | Kind::Queue => {
                if let Some((done, total, step)) = c.current_step() {
                    lines.push(
                        line()
                            .child(ui::glyph("goal", 13., DIM))
                            .child(soft(format!("Étape {done}/{total}")))
                            .child(soft(step).text_color(rgb(look::SOFT)).min_w_0().truncate())
                            .into_any_element(),
                    )
                }
                if let Some(command) = c.command_line() {
                    lines.push(
                        line()
                            .child(ui::glyph("terminal", 13., DIM))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(ui::mono(cx))
                                    .text_size(px(11.5))
                                    .text_color(rgb(look::SOFT))
                                    .child(command),
                            )
                            .into_any_element(),
                    )
                }
                lines.extend(self.redirections(c));
                for name in c.waiting_voices() {
                    lines.push(
                        line()
                            .child(ui::glyph("right", 13., DIM))
                            .child(soft(format!("Ensuite : {name}")))
                            .into_any_element(),
                    )
                }
                lines.extend(self.queued(c, cx));
                self.working_foot(c, kind)
            }
        };
        if !lines.is_empty() {
            let height = 10. + lines.len() as f32 * ROW + 4.;
            let list = col().p(px(8.)).pb(px(2.)).children(lines);
            body = Some((list, 420., height));
        }
        let fold = body.is_some().then_some((kind, open));
        let (tools, tools_w) = foot.tools.unwrap_or((row(), 0.));
        let title_w = measure(&foot.title, 12.5, FontWeight::SEMIBOLD, w);
        let note_w = if foot.note.is_empty() {
            0.
        } else {
            measure(&foot.note, 12.5, FontWeight::NORMAL, w) + 7.
        };
        let fixed = 13. + 18. + 7. + tools_w + if fold.is_some() { 20. } else { 0. } + 13.;
        // Buttons fill the end of the pill.
        let fixed = if tools_w > 0. { fixed + 2. } else { fixed };
        let least = (fixed + title_w + note_w).min(room);
        let note_w = (least - fixed - title_w).max(0.);
        let live = matches!(kind, Kind::Working | Kind::Transcribing);
        let bar = row()
            .h(px(FOOT))
            .w_full()
            .justify_center()
            .gap(px(7.))
            .child(row().size(px(18.)).justify_center().child(foot.icon))
            .child(if live {
                strong_el(motion::sheen(foot.title, true))
            } else {
                strong(foot.title)
            })
            .when(note_w > 12., |d| {
                d.child(soft(foot.note).max_w(px(note_w - 7.)).truncate())
            })
            .when(tools_w > 0., |d| d.child(tools))
            .when_some(fold, |d, (_, open)| {
                d.child(motion::chevron(open, true, 12.))
            });
        let opened = body.filter(|_| open);
        let (width, height) = opened.as_ref().map_or((least, FOOT), |(_, width, height)| {
            (width.max(least).min(room), FOOT + 1. + height)
        });
        Some(View {
            key: format!("{kind:?}-{}", opened.is_some()).into(),
            width,
            height,
            body: opened.map(|b| b.0),
            foot: bar,
            fold,
        })
    }
    pub fn pill(&self, view: Option<View>, f: Frame, cx: &mut Context<Self>) -> Option<Div> {
        if f.alpha <= 0.01 {
            return None;
        }
        let shell = div()
            .relative()
            .flex()
            .flex_col()
            .justify_end()
            .items_center()
            .w(px(f.width.max(20.)))
            .h(px(f.height.max(12.)))
            .overflow_hidden()
            .rounded(px((f.height / 2.).min(17.)))
            .border_1()
            .border_color(rgba(0xffffff1f))
            .bg(rgb(0x212123))
            .shadow_lg()
            .occlude()
            .opacity(f.alpha);
        let Some(v) = view else {
            return Some(shell);
        };
        let foot = v
            .foot
            .id("pill-foot")
            .flex_shrink_0()
            .when_some(v.fold, |d, (kind, _)| {
                d.cursor_pointer()
                    .hover(|d| d.bg(rgba(0xffffff07)))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let c = &mut s.chats[s.index];
                        c.pill.toggle(kind);
                        // Digits and a reply keep working after a click here.
                        w.focus(&c.editor.focus_handle(cx));
                        cx.notify()
                    }))
            });
        // The content keeps its final size: only the shell stretches around it.
        let content = col()
            .w(px(v.width - 2.))
            .h(px(v.height - 2.))
            .flex_shrink_0()
            .justify_end()
            .when_some(v.body, |d, body| {
                d.child(body.w_full().flex_1().min_h_0()).child(
                    div()
                        .h(px(1.))
                        .w_full()
                        .flex_shrink_0()
                        .bg(rgba(0xffffff12)),
                )
            })
            .child(foot);
        Some(shell.child(motion::appear(content, v.key, 210, 0.)))
    }
    fn working_foot(&self, c: &Chat, kind: Kind) -> Foot {
        if kind == Kind::Queue {
            let n = c.queue.len();
            return Foot {
                icon: ui::glyph("queue", 15., AMBER).into_any_element(),
                title: if c.queue.editing() {
                    "Message en modification".into()
                } else {
                    "File en pause".into()
                },
                note: if n > 0 { n.to_string() } else { String::new() },
                tools: None,
            };
        }
        let connecting = matches!(c.status, "Connexion…" | "Reprise…");
        let (shape, title) = if connecting {
            (
                orb::Orb::Wake,
                c.connection().trim_end_matches('…').to_owned(),
            )
        } else {
            c.live_phase()
        };
        let mut note = c
            .run
            .start
            .map_or(String::new(), |(_, t)| timeline::brief(t.elapsed()));
        let more = c.queue.len() + c.steering.len();
        if more > 0 {
            note.push_str(&format!("  ·  {more} en attente"))
        }
        let morph = c.run.orb.borrow_mut().towards(shape);
        Foot {
            icon: orb::view(morph, c.tint(), 20.).into_any_element(),
            title: title.chars().take(48).collect(),
            note,
            tools: None,
        }
    }
    fn choices_view(&self, q: &Question, cx: &mut Context<Self>) -> Div {
        let shift = if digits::shifted() { "⇧ " } else { "" };
        col()
            .px(px(14.))
            .pt(px(14.))
            .child(
                div()
                    .mb(px(8.))
                    .text_size(px(13.5))
                    .line_height(px(19.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(q.title.clone()),
            )
            .children(q.options.iter().enumerate().map(|(i, text)| {
                let group = SharedString::from(format!("choice-{i}"));
                row()
                    .id(("choice", i))
                    .group(group.clone())
                    .h(px(33.))
                    .px(px(6.))
                    .mx(px(-6.))
                    .gap(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(0xffffff0d)))
                    .child(
                        row()
                            .size(px(15.))
                            .flex_shrink_0()
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(0x85858c))
                            .child(
                                div()
                                    .size(px(7.))
                                    .rounded_full()
                                    .bg(rgb(TEXT))
                                    .opacity(0.)
                                    .group_hover(group, |d| d.opacity(1.)),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(rgb(look::SOFT))
                            .child(text.clone()),
                    )
                    .child(ui::keycap(format!("{shift}{}", i + 1)))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.answer(i, w, cx);
                    }))
            }))
    }
    /// Answer an open question with one of its options.
    pub fn answer(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(c) = self.chats.get_mut(self.index) else {
            return false;
        };
        let Some((row, text)) = c
            .question()
            .and_then(|(row, q)| Some((row, q.options.get(i)?.clone())))
        else {
            return false;
        };
        c.pill.answered = Some(row);
        c.queue.first(text);
        c.thread.bottom();
        w.focus(&c.editor.focus_handle(cx));
        cx.notify();
        true
    }
    /// Digits answer while the draft is empty; otherwise they are text.
    pub fn answer_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if k.modifiers.modified()
            || self.overlay.is_some()
            || self.settings.is_some()
            || self.models.is_some()
        {
            return false;
        }
        let Some(n) = k.key.parse::<usize>().ok().filter(|n| (1..=6).contains(n)) else {
            return false;
        };
        let ready = self.chats.get(self.index).is_some_and(|c| {
            c.editor.focus_handle(cx).is_focused(w) && c.editor.read(cx).content.is_empty()
        });
        if !ready || !self.answer(n - 1, w, cx) {
            return false;
        }
        cx.stop_propagation();
        w.prevent_default();
        true
    }
}
#[cfg(test)]
mod tests {
    use super::{Limit, Question, iso, limit};
    #[test]
    fn only_a_final_block_with_options_is_a_question() {
        let text = "Deux pistes.\n\n```question\nQuelle bibliothèque ?\n- Recharts\n- **Chart.js**\n3. SVG\n```\n";
        let q = Question::parse(text).unwrap();
        assert_eq!(q.title, "Quelle bibliothèque ?");
        assert_eq!(q.options, ["Recharts", "Chart.js", "SVG"]);
        assert!(Question::parse(&format!("{text}Je continue.")).is_none());
        assert!(Question::parse("```question\nSeule ?\n- Oui\n```").is_none());
        assert!(Question::parse("```question\nEn cours ?\n- a\n- b").is_none());
    }
    #[test]
    fn a_reset_time_is_read_but_never_guessed() {
        let now = 1_798_100_000;
        let at = |s: &str| limit(s, now).unwrap().resets;
        assert_eq!(limit("Connection reset by peer", now), None);
        assert_eq!(
            limit("429 Resource has been exhausted (e.g. check quota).", now),
            Some(Limit::default())
        );
        assert_eq!(
            at("Usage limit reached, resets in 3h 20m"),
            Some(now + 12_000)
        );
        assert_eq!(at("rate limit: retry after 45 seconds"), Some(now + 45));
        assert_eq!(
            at("usage limit reached|1798103600 1798103600"),
            Some(1_798_103_600)
        );
        assert_eq!(iso("1970-01-02T00:00:10Z"), Some(86_410));
        assert_eq!(iso("2026-12-24T11:09:00Z"), Some(1_798_110_540));
        assert_eq!(
            at("quota exceeded until 2026-12-24T11:09:00Z."),
            Some(1_798_110_540)
        );
        assert_eq!(at("quota exceeded until 2020-01-01T00:00:00Z"), None);
    }
}
