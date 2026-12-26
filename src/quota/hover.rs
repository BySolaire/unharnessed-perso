//! The card beside a dial: every limit, its pace, the resets kept in reserve and
//! the tokens used here. It opens under the pointer and stays while it is on it.
use super::*;

const WIDTH: f32 = 306.;
const ICE_BAR: u32 = 0x5f9fb5;
#[derive(Default)]
pub struct Hover {
    open: Option<&'static str>,
    dial: Option<&'static str>,
    card: bool,
    /// Only the last movement of the pointer decides.
    epoch: u64,
    /// The lower part was folded.
    brief: bool,
    /// Folding moves the card away from the pointer: leave time to follow it.
    slow: bool,
    /// The reset waiting for a second click.
    ask: Option<usize>,
    /// The bar of the chart under the pointer, in days before today.
    day: Option<usize>,
    /// Warnings already seen on the card: their dot goes away.
    pub(super) seen: Vec<String>,
    /// Already sent to the notification centre, also before a restart.
    pub sent: Vec<String>,
    pub(super) checked: u64,
}
impl Hover {
    fn goal(&self) -> Option<&'static str> {
        self.dial.or(self.open.filter(|_| self.card))
    }
    fn show(&mut self, id: Option<&'static str>) {
        self.open = id;
        self.card &= id.is_some();
        self.slow = false;
        self.ask = None;
        self.day = None;
    }
}
/// How a limit compares with steady use over its period.
#[derive(Debug, PartialEq)]
pub(super) struct Pace {
    /// What would be left with steady use.
    even: f32,
    /// When it runs out at this pace, if that is clearly before it comes back.
    pub(super) out: Option<u64>,
}
impl Part {
    /// `None` at the very start of a period: a few minutes say nothing.
    pub(super) fn pace(&self, now: u64) -> Option<Pace> {
        let (length, resets) = (self.length?, self.resets?);
        let ahead = resets.checked_sub(now).filter(|a| *a > 0 && *a <= length)?;
        let gone = length - ahead;
        if gone * 100 < length * 3 {
            return None;
        }
        let used = f64::from(100. - self.left);
        let last = f64::from(self.left) * gone as f64 / used.max(0.001);
        let even = (ahead as f64 / length as f64 * 100.) as f32;
        let fast = last < ahead as f64 && even - self.left >= 3.;
        Some(Pace {
            even,
            out: fast.then_some(now + last as u64),
        })
    }
    /// `limite 5 h`, `limite de la semaine`, `limite Fable`.
    pub(super) fn subject(&self) -> String {
        match (&self.model, self.period.as_str()) {
            (Some(m), _) => format!("limite {m}"),
            (_, "Semaine") => "limite de la semaine".into(),
            (_, "Mois") => "limite du mois".into(),
            (_, period) => format!("limite {period}"),
        }
    }
}
/// An hour for today; further away, it would be false precision.
pub(super) fn around(at: u64, now: u64) -> String {
    let text = pill::clock(at);
    match text.split_once(" à ") {
        Some((day, _)) if at > now + 43_200 => format!("le {day}"),
        Some((_, hour)) => format!("vers {hour}"),
        None => format!("vers {text}"),
    }
}
/// The whole card in one sentence, and whether something is wrong.
pub(super) fn verdict(s: &State, now: u64) -> Option<(String, bool)> {
    let parts: Vec<_> = s.parts.iter().filter(|p| !p.over(now)).collect();
    if let Some(p) = parts.iter().find(|p| p.left <= 0.) {
        let back = p
            .resets
            .map(|t| format!(" · retour dans {}", wait(t - now)));
        return Some((
            capital(&format!(
                "{} épuisée{}",
                p.subject(),
                back.unwrap_or_default()
            )),
            true,
        ));
    }
    let paces = parts.iter().filter_map(|p| Some((p, p.pace(now)?)));
    let paces: Vec<_> = paces.collect();
    let out = paces.iter().filter_map(|(p, pace)| Some((pace.out?, p)));
    if let Some((t, p)) = out.min_by_key(|(t, _)| *t) {
        let text = format!("à ce rythme, {} épuisée {}", p.subject(), around(t, now));
        return Some((capital(&text), true));
    }
    let spare = |(p, pace): &(&&Part, Pace)| p.left - pace.even;
    let least = paces.iter().map(spare).reduce(f32::min);
    let text = match least {
        Some(n) if n >= 10. => "Tu es large jusqu’au retour",
        Some(_) => "Ça tient jusqu’au retour",
        None if parts.is_empty() => return None,
        None => "La période vient de commencer",
    };
    Some((text.into(), false))
}
pub(super) fn capital(text: &str) -> String {
    let mut c = text.chars();
    c.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(c).collect()
    })
}
/// `6 j 21 h`, `3 h 05`, `12 min`.
pub(super) fn wait(seconds: u64) -> String {
    let (d, h, m) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    match (d, h) {
        (0, 0) => format!("{} min", m.max(1)),
        (0, _) => format!("{h} h {m:02}"),
        (_, 0) => format!("{d} j"),
        _ => format!("{d} j {h} h"),
    }
}
fn small(text: impl Into<SharedString>) -> Div {
    label(text)
        .text_size(px(11.5))
        .line_height(px(16.))
        .whitespace_nowrap()
}
fn strong(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.5))
        .line_height(px(19.))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(text.into())
}
fn rule() -> Div {
    div().h(px(1.)).my(px(9.)).bg(rgba(0xffffff12))
}
fn space() -> Div {
    div().flex_1()
}
/// The mark on the bar is where steady use would be.
fn gauge(p: &Part, pace: Option<&Pace>) -> Div {
    let mark = pace.map(|p| p.even.clamp(1.5, 98.5) / 100.);
    div()
        .relative()
        .h(px(5.))
        .my(px(4.))
        .rounded_full()
        .bg(rgba(0xffffff1c))
        .child(motion::level(p.left / 100., p.tone()))
        .children(mark.map(|at| {
            row()
                .absolute()
                .top_0()
                .left(relative(at))
                .ml(px(-3.))
                .w(px(6.))
                .h_full()
                .justify_center()
                .bg(rgb(0x202022))
                .child(div().w(px(2.)).h_full().bg(rgb(p.tone())))
        }))
}
/// The dial in small, with the ring of this limit alone in colour.
fn ring(i: usize, p: &Part) -> Div {
    let one = |at: usize, radius: f32| {
        let left = if at == i { 1. } else { 0. };
        div()
            .id(("ring", at))
            .absolute()
            .inset_0()
            .child(ui::circle(radius, 1.75, left, p.tone()).size_full())
    };
    div()
        .relative()
        .size(px(15.))
        .flex_shrink_0()
        .child(one(0, 6.25))
        .child(one(1, 3.25))
}
fn limit(i: usize, s: &State, now: u64) -> Stateful<Div> {
    let p = &s.parts[i];
    let name = p.model.clone().unwrap_or_else(|| p.period.clone());
    let rings = s.rings();
    let place = rings.iter().position(|r| std::ptr::eq(*r, p));
    // One ring needs no explanation.
    let mark = (rings.len() > 1).then(|| match place {
        Some(at) => ring(at, p),
        None => div().size(px(15.)).flex_shrink_0(),
    });
    let line = col().id(("quota-part", i)).mt(px(8.));
    let head = row().gap(px(7.)).children(mark).child(strong(name));
    if p.over(now) {
        return line
            .child(head)
            .child(small("Renouvelé depuis le dernier relevé"));
    }
    let pace = p.pace(now);
    let back = p.resets.map(|t| format!("Retour dans {}", wait(t - now)));
    let mut hint = match place {
        Some(0) if rings.len() > 1 => "Anneau extérieur\n".to_owned(),
        Some(_) if rings.len() > 1 => "Anneau intérieur\n".into(),
        _ => String::new(),
    };
    let mut fast = None;
    hint.push_str(&match &pace {
        None => "Trop tôt pour juger du rythme".into(),
        Some(pace) => {
            let spare = (p.left - pace.even).round() as i32;
            let even = pace.even.round();
            if pace.out.is_some() {
                fast = Some(format!("{} % au-dessus du rythme", -spare))
            }
            match spare {
                0 => format!("Usage régulier : {even} % comme prévu"),
                n if n > 0 => format!("Usage régulier : il resterait {even} %. Réserve : {n} %"),
                n => format!(
                    "Usage régulier : il resterait {even} %. Dépassement : {} %",
                    -n
                ),
            }
        }
    });
    let end = match pace.as_ref().and_then(|p| p.out) {
        _ if p.left <= 0. => Some("Épuisée".to_owned()),
        out => out.map(|t| format!("Épuisée {}", around(t, now))),
    };
    let warn = |text: String| small(text).text_color(rgb(0xf5b82e));
    line.child(
        head.child(small(format!("Reste {}", p.share())).text_color(rgb(TEXT)))
            .child(space())
            .children(back.map(small)),
    )
    .child(gauge(p, pace.as_ref()))
    // Only where something is wrong: the sentence at the top is enough otherwise.
    .children(end.map(|end| {
        row()
            .child(warn(end))
            .child(space())
            .children(fast.map(small))
    }))
    .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(hint.clone())).into())
}
fn choice(id: &'static str, text: &'static str, main: bool) -> Stateful<Div> {
    row()
        .id(id)
        .h(px(26.))
        .px(px(10.))
        .rounded(px(7.))
        .border_1()
        .border_color(rgba(0xffffff1c))
        .text_size(px(12.))
        .cursor_pointer()
        .when(main, |d| d.bg(rgb(TEXT)).text_color(rgb(0x1a1a1b)))
        .hover(|d| {
            d.bg(if main {
                rgb(0xffffff)
            } else {
                rgba(0xffffff12)
            })
        })
        .child(text)
}
impl Desk {
    pub(super) fn quota_over(
        &mut self,
        id: &'static str,
        on: bool,
        card: bool,
        cx: &mut Context<Self>,
    ) {
        let h = &mut self.quota;
        if card {
            h.card = on
        } else if on {
            h.dial = Some(id)
        } else if h.dial == Some(id) {
            h.dial = None
        }
        h.epoch += 1;
        let (goal, epoch) = (h.goal(), h.epoch);
        if goal == h.open {
            return;
        }
        let ms = match goal {
            Some(_) if h.open.is_some() => 80,
            Some(_) => 130,
            None if h.slow => 1300,
            None => 220,
        };
        if goal.is_some() {
            tally::want()
        }
        cx.spawn(async move |desk, cx| {
            let timer = cx.background_executor().timer(Duration::from_millis(ms));
            timer.await;
            let _ = desk.update(cx, |s, cx| {
                if s.quota.epoch == epoch {
                    if let Some(id) = goal {
                        forget_redeem();
                        s.quota.seen.extend(watch::keys(id))
                    }
                    s.quota.show(goal);
                    cx.notify()
                }
            });
        })
        .detach();
    }
    pub fn close_quota(&mut self) {
        self.quota.epoch += 1;
        self.quota.dial = None;
        self.quota.show(None);
    }
    /// Beside the dial, above everything else.
    pub(super) fn quota_card(
        &self,
        id: &'static str,
        s: &State,
        now: u64,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if self.quota.open != Some(id) {
            return None;
        }
        let brief = self.quota.brief;
        let names = preferences::accounts::USUAL;
        let name = names.iter().find(|a| a.0 == id).map_or(id, |a| a.1);
        let mut card = ui::popover()
            .id("quota-card")
            .w(px(WIDTH))
            .px(px(14.))
            .py(px(12.))
            .child(
                row()
                    .child(strong(name).text_size(px(15.)))
                    .child(space())
                    .children(s.plan.clone().map(|p| small(p).text_size(px(13.)))),
            )
            .children(verdict(s, now).map(|(text, bad)| {
                small(text)
                    .text_size(px(12.5))
                    .line_height(px(17.))
                    .mt(px(2.))
                    .whitespace_normal()
                    .text_color(rgb(if bad { 0xf5b82e } else { look::SOFT }))
            }))
            .children((0..s.parts.len()).map(|i| limit(i, s, now)));
        if let Some(t) = s.trouble {
            let mut note = t.text().to_owned();
            if !s.parts.is_empty() {
                note = format!("Relevé : {} · {note}", pill::clock(s.read))
            }
            card = card.child(small(note).mt(px(8.)).whitespace_normal())
        }
        card = card.child(
            row()
                .id("quota-more")
                .mt(px(8.))
                .gap(px(6.))
                .cursor_pointer()
                .child(motion::chevron(!brief, false, 11.))
                .child(small("Détails").text_color(rgb(look::SOFT)))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.quota.brief = !s.quota.brief;
                    s.quota.slow = true;
                    s.quota.ask = None;
                    cx.notify()
                })),
        );
        if !brief {
            card = card
                .children(self.resets(s, now, cx))
                .child(rule())
                .child(self.usage(id, now, cx))
        }
        let card =
            card.on_hover(cx.listener(move |s, on: &bool, _, cx| s.quota_over(id, *on, true, cx)));
        // The pointer can leave by the edge of the window, right beside the dials.
        let desk = cx.weak_entity();
        let leave = canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                w.on_mouse_event(move |_: &MouseExitEvent, _, _, cx| {
                    let _ = desk.update(cx, |s, cx| {
                        s.close_quota();
                        cx.notify()
                    });
                })
            },
        );
        Some(
            div()
                .absolute()
                .left(px(43.))
                .bottom_0()
                .size(px(0.))
                .child(leave.size(px(0.)))
                .child(
                    deferred(
                        anchored()
                            .anchor(Corner::BottomLeft)
                            .snap_to_window_with_margin(px(10.))
                            .child(motion::appear(card, "quota-in", 150, 5.)),
                    )
                    .with_priority(1),
                ),
        )
    }
    /// Tokens of the threads of this app, without the cache: it is most of the
    /// total, and says little.
    fn usage(&self, id: &'static str, now: u64, cx: &mut Context<Self>) -> Div {
        let body = col();
        let Some(tally) = tally::of(id) else {
            return body.child(small("Lecture des sessions…"));
        };
        if tally.periods[2].tokens == 0 {
            return body.child(small("Aucun jeton dans Unharnessed sur 30 jours"));
        }
        let periods = tally::PERIODS.into_iter().zip(tally.periods).enumerate();
        let sums = row()
            .mt(px(5.))
            .children(periods.map(|(i, ((name, _), sum))| {
                let threads = match sum.threads {
                    1 => "1 fil".to_owned(),
                    n => format!("{n} fils"),
                };
                let all = tally::short(sum.tokens);
                let hint = format!("{threads} · {all} avec le cache");
                col()
                    .id(("quota-sum", i))
                    .flex_1()
                    .child(strong(tally::short(sum.fresh())))
                    .child(small(name))
                    .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(hint.clone())).into())
            }));
        let most = tally.days.iter().copied().max().unwrap_or_default().max(1);
        let peak = tally.days.iter().position(|n| *n == most);
        let back = self.quota.day.or(peak.map(|i| tally::DAYS - 1 - i));
        let back = back.unwrap_or_default();
        let shown = tally.days[tally::DAYS - 1 - back];
        let bars = tally.days.into_iter().enumerate().map(|(i, n)| {
            let back = tally::DAYS - 1 - i;
            let on = self.quota.day == Some(back);
            let high = (n as f32 / most as f32 * 38.).max(if n > 0 { 3. } else { 1.5 });
            row()
                .id(("quota-day", i))
                .flex_1()
                .h_full()
                .px(px(1.))
                .items_end()
                .child(div().w_full().h(px(high)).rounded(px(1.5)).bg(match n {
                    0 => rgba(0xffffff1c),
                    _ if on => rgb(TEXT),
                    _ => rgb(ICE_BAR),
                }))
                .on_hover(cx.listener(move |s, on: &bool, _, cx| {
                    if *on {
                        s.quota.day = Some(back)
                    } else if s.quota.day == Some(back) {
                        s.quota.day = None
                    }
                    cx.notify()
                }))
        });
        let day = tally::day(now, back);
        let note = match (self.quota.day.is_some(), shown) {
            (true, 0) => format!("{day} · aucun jeton"),
            (true, n) => format!("{day} · {}", tally::short(n)),
            (false, n) => format!("Pic : {} · {day}", tally::short(n)),
        };
        let top = tally.top.into_iter().enumerate().map(|(i, t)| {
            let chat = self.chats.iter().position(|c| c.holds(&t.session));
            let title = chat
                .map(|c| self.chats[c].title())
                .unwrap_or(t.title.clone());
            let title = if title.is_empty() {
                "Sans titre".into()
            } else {
                title
            };
            row()
                .id(("quota-top", i))
                .h(px(24.))
                .mx(px(-6.))
                .px(px(6.))
                .gap(px(10.))
                .rounded(px(6.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(look::SOFT))
                        .whitespace_nowrap()
                        .child(threads::faded(title, WIDTH - 92., 12., cx)),
                )
                .child(space())
                .child(small(tally::short(t.tokens)).text_color(rgb(TEXT)))
                .map(|d| {
                    if chat.is_none() && !t.here {
                        let hint = "Le dossier de ce fil n’existe plus";
                        return d
                            .opacity(0.6)
                            .tooltip(move |_, cx| cx.new(|_| ui::Tip(hint)).into());
                    }
                    d.cursor_pointer()
                        .hover(|d| d.bg(rgba(0xffffff0e)))
                        .on_click(cx.listener(move |s, _, w, cx| s.open_top(&t, w, cx)))
                })
        });
        let top: Vec<_> = top.collect();
        body.child(
            row()
                .child(small("Jetons dans Unharnessed"))
                .child(space())
                .child(small("hors cache")),
        )
        .child(sums)
        .child(row().mt(px(8.)).h(px(38.)).children(bars))
        .child(
            row()
                .mt(px(3.))
                .child(small("30 jours"))
                .child(space())
                .child(small(note)),
        )
        .when(!top.is_empty(), |d| {
            d.child(
                small("Les plus gourmands sur 7 jours")
                    .mt(px(9.))
                    .mb(px(1.)),
            )
            .children(top)
        })
    }
    fn open_top(&mut self, t: &tally::Top, w: &mut Window, cx: &mut Context<Self>) {
        if self.settings.as_ref().is_some_and(|p| p.editing()) {
            return;
        }
        self.close_quota();
        if let Some(i) = self.chats.iter().position(|c| c.holds(&t.session)) {
            self.activate(i, w, cx)
        } else if t.folder.is_dir() && t.file.is_file() {
            let saved = agent::Saved {
                id: t.session.clone(),
                file: t.file.clone(),
                title: t.title.clone(),
                date: String::new(),
            };
            self.settings = None;
            self.launch(t.folder.clone(), Some(saved), w, cx)
        }
        cx.notify()
    }
    /// Resets that the provider offered, to be used once each.
    fn resets(&self, s: &State, now: u64, cx: &mut Context<Self>) -> Option<Div> {
        if s.resets.is_empty() && s.redeem.is_none() {
            return None;
        }
        let count = s.resets.len();
        let mut body = col().child(rule()).child(
            row()
                .child(strong("Réinitialisations").text_size(px(12.5)))
                .child(space())
                .child(small(match count {
                    0 => "Aucune en réserve".to_owned(),
                    1 => "1 en réserve".into(),
                    n => format!("{n} en réserve"),
                })),
        );
        if let Some(r) = s.redeem {
            body = body.child(
                row()
                    .mt(px(4.))
                    .gap_2()
                    .when(r == Redeem::Sending, |d| d.child(ui::orb()))
                    .child(small(r.text()).whitespace_normal().text_color(rgb(
                        if matches!(r, Redeem::Done | Redeem::Sending) {
                            TEXT
                        } else {
                            0xf5b82e
                        },
                    ))),
            );
            if r == Redeem::Sending {
                return Some(body);
            }
        }
        if count > 0 {
            body = body.child(
                small("Remet tes limites à zéro. À garder pour quand il reste 10 % ou moins.")
                    .whitespace_normal(),
            )
        }
        let left = s.rings().iter().map(|p| p.left).fold(100., f32::min);
        let rows = s.resets.iter().take(3).enumerate().map(|(i, r)| {
            let soon = r.expires.is_some_and(|t| t < now + 86_400);
            let end = match r.expires {
                Some(t) => format!("Expire dans {}", wait(t.saturating_sub(now))),
                None => "Sans date limite".into(),
            };
            let line = col().id(("quota-reset", i)).mt(px(7.));
            if self.quota.ask != Some(i) {
                return line.child(
                    row()
                        .child(
                            col()
                                .child(strong(format!("Réinitialisation {}", i + 1)))
                                .child(
                                    small(end).when(soon, |d| d.text_color(rgb(0xf5b82e))),
                                ),
                        )
                        .child(space())
                        .child(choice("quota-use", "Utiliser", false).on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.quota.ask = Some(i);
                                cx.notify()
                            },
                        ))),
                );
            }
            let credit = r.id.clone();
            line.child(
                small(format!(
                    "Il te reste {} %. Cette réinitialisation sera consommée, sans retour possible.",
                    left.floor()
                ))
                .whitespace_normal()
                .text_color(rgb(TEXT)),
            )
            .child(
                row()
                    .mt(px(6.))
                    .gap_2()
                    .justify_end()
                    .child(choice("quota-keep", "Garder", false).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.quota.ask = None;
                            cx.notify()
                        },
                    )))
                    .child(
                        choice("quota-confirm", "Utiliser maintenant", true)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.quota.ask = None;
                                redeem(credit.clone());
                                cx.notify()
                            })),
                    ),
            )
        });
        Some(body.children(rows))
    }
}
#[cfg(test)]
mod tests {
    use super::{Hover, Pace, Part, State, verdict, wait};
    fn part(used: f64, ahead: u64) -> Part {
        Part::new("5 h".into(), used, Some(100_000 + ahead)).over_a(18_000)
    }
    #[test]
    fn pace_against_steady_use() {
        // 40 % of the period is gone.
        let calm = part(12., 10_800).pace(100_000).unwrap();
        assert_eq!(
            calm,
            Pace {
                even: 60.,
                out: None
            }
        );
        let fast = part(80., 10_800).pace(100_000).unwrap();
        assert_eq!(fast.out, Some(101_800));
        assert_eq!(part(0., 10_800).pace(100_000).unwrap().out, None);
        assert_eq!(part(9., 17_900).pace(100_000), None);
        assert_eq!(part(9., 20_000).pace(100_000), None);
        assert_eq!(
            Part::new("5 h".into(), 9., Some(110_800)).pace(100_000),
            None
        );
    }
    #[test]
    fn one_sentence_for_the_whole_card() {
        let say = |parts: Vec<Part>| {
            let s = State {
                parts,
                ..Default::default()
            };
            verdict(&s, 100_000)
        };
        let week = |used| Part {
            period: "Semaine".into(),
            ..part(used, 10_800)
        };
        assert_eq!(say(vec![]), None);
        let calm = say(vec![part(12., 10_800), week(38.)]).unwrap();
        assert_eq!(calm, ("Ça tient jusqu’au retour".into(), false));
        let calm = say(vec![part(12., 10_800), week(20.)]).unwrap();
        assert_eq!(calm, ("Tu es large jusqu’au retour".into(), false));
        // A hair above steady use is not worth a warning.
        assert!(!say(vec![part(42., 10_800)]).unwrap().1);
        let (text, bad) = say(vec![part(70., 10_800), week(80.)]).unwrap();
        assert!(bad && text.starts_with("À ce rythme, limite de la semaine épuisée vers "));
        let (text, _) = say(vec![part(100., 10_800), week(80.)]).unwrap();
        assert_eq!(text, "Limite 5 h épuisée · retour dans 3 h 00");
        let fresh = say(vec![part(1., 17_900)]).unwrap();
        assert_eq!(fresh, ("La période vient de commencer".into(), false));
    }
    #[test]
    fn delays_in_words() {
        for (s, text) in [
            (20, "1 min"),
            (3_599, "59 min"),
            (11_100, "3 h 05"),
            (5 * 86_400 + 100, "5 j"),
            (6 * 86_400 + 21 * 3600, "6 j 21 h"),
        ] {
            assert_eq!(wait(s), text)
        }
    }
    #[test]
    fn the_card_stays_under_the_pointer_and_follows_the_dials() {
        let mut h = Hover {
            dial: Some("xai"),
            ..Default::default()
        };
        assert_eq!(h.goal(), Some("xai"));
        h.show(Some("xai"));
        (h.dial, h.card) = (None, true);
        assert_eq!(h.goal(), Some("xai"));
        h.dial = Some("anthropic");
        assert_eq!(h.goal(), Some("anthropic"));
        (h.dial, h.card) = (None, false);
        assert_eq!(h.goal(), None);
        h.card = true;
        h.show(None);
        assert!(!h.card);
    }
}
