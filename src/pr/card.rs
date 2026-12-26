//! The card: a title, the graph of the commits, where things stand, and the next
//! click. Rows move by themselves when a commit arrives, lines are drawn, and a
//! title that changes is spelled out letter by letter.
use super::graph::{Commit, Lane, MORE, edges};
use super::*;

const ROW: f32 = 27.;
const GRAPH: f32 = 50.;
const BLUE: u32 = 0x6aa5ff;
const TEAL: u32 = 0x43cf9b;
const GREY: u32 = 0x7b7b82;
const AMBER: u32 = 0xf0a94c;
const GREEN: u32 = 0x35c98c;
const RED: u32 = 0xf07a7a;
const VIOLET: u32 = 0xa88bff;
const BACK: u32 = 0x202022;

fn ink(t: Tone) -> u32 {
    match t {
        Tone::Quiet => DIM,
        Tone::Good => GREEN,
        Tone::Warn => AMBER,
        Tone::Bad => RED,
        Tone::Done => VIOLET,
    }
}
fn x(lane: Lane) -> f32 {
    match lane {
        Lane::Base => 9.,
        Lane::Own => 21.,
        Lane::Other => 33.,
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Node {
    Dot,
    /// Not a commit yet, or a merge.
    Ring,
    Sign(&'static str),
}
struct Line {
    /// Follows the row when others come before it.
    key: String,
    lane: Lane,
    node: Node,
    ink: u32,
    /// The base goes into the branch here.
    merge: bool,
    spin: bool,
    title: String,
    strong: bool,
    tint: Option<u32>,
    branch: Option<(String, u32)>,
    /// Conflicts of this commit, or `0` once they are settled.
    held: Option<usize>,
    right: (String, String, u32),
}
struct Move {
    y: motion::Spring,
    born: Instant,
    order: usize,
    title: String,
    changed: Option<Instant>,
}
#[derive(Default)]
pub struct Motion {
    rows: HashMap<String, Move>,
    lines: HashMap<(String, String), Instant>,
    height: motion::Spring,
    opened: Option<Instant>,
}
fn since(t: Instant, ms: f32) -> f32 {
    if motion::reduce() {
        1.
    } else {
        (t.elapsed().as_secs_f32() * 1000. / ms).min(1.)
    }
}
/// `à l’instant`, `25 min`, `2 h`, `3 j`.
fn ago(at: u64) -> String {
    let s = pill::now().saturating_sub(at);
    match s {
        0..60 => "à l’instant".into(),
        60..3600 => format!("{} min", s / 60),
        3600..86_400 => format!("{} h", s / 3600),
        _ => format!("{} j", s / 86_400),
    }
}
/// The start of the text, then a few letters still looking for themselves.
fn spell(text: &str, t: f32) -> StyledText {
    const LOOSE: usize = 6;
    if t >= 1. {
        return StyledText::new(text.to_owned());
    }
    let count = text.chars().count();
    let done = ((count + LOOSE) as f32 * t) as usize;
    let tick = (t * 40.) as usize;
    let mut out = String::new();
    let mut spans = vec![];
    for (i, c) in text.chars().take(done).enumerate() {
        let from = out.len();
        let near = done - i;
        if i + LOOSE < done || near > LOOSE || c == ' ' {
            out.push(c);
            continue;
        }
        const POOL: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
        out.push(POOL[(i * 31 + tick * 17 + c as usize) % POOL.len()] as char);
        let style = HighlightStyle {
            fade_out: Some(1. - near as f32 / (LOOSE + 1) as f32),
            ..Default::default()
        };
        spans.push((from..out.len(), style))
    }
    StyledText::new(out).with_highlights(spans)
}
fn small(text: impl Into<SharedString>) -> Div {
    label(text).text_size(px(12.)).whitespace_nowrap()
}
fn code(text: impl Into<SharedString>, cx: &App) -> Div {
    small(text).font_family(ui::mono(cx)).text_size(px(11.))
}
fn chip(name: &str, color: u32, cx: &App) -> Div {
    let mut short: String = name.chars().take(28).collect();
    if name.chars().nth(28).is_some() {
        short.push('…')
    }
    code(short, cx)
        .px(px(5.))
        .rounded(px(5.))
        .line_height(px(17.))
        .text_color(rgb(color))
        .bg(Hsla::from(rgb(color)).opacity(0.13))
}
fn field(input: Entity<editor::TextInput>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .px(px(6.))
        .rounded(px(7.))
        .bg(rgba(0xffffff0a))
        .child(input)
}
fn button(id: &'static str, text: impl Into<SharedString>, main: bool) -> Stateful<Div> {
    row()
        .id(id)
        .h(px(28.))
        .px(px(11.))
        .gap(px(6.))
        .flex_shrink_0()
        .rounded(px(8.))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .bg(if main {
            rgb(0xf6f6f7)
        } else {
            rgba(0xffffff12)
        })
        .text_color(rgb(if main { 0x161617 } else { TEXT }))
        .hover(|d| d.opacity(0.86))
        .child(text.into())
}
/// Points of a line between two rows. Another lane is joined at the very end.
fn trace(from: (f32, f32), to: (f32, f32)) -> Vec<(f32, f32)> {
    if from.0 == to.0 {
        return vec![from, to];
    }
    let bend = (to.1 - from.1).min(ROW * 1.35);
    let top = to.1 - bend;
    let mut out = vec![from, (from.0, top)];
    for i in 1..=14 {
        let t = i as f32 / 14.;
        // A cubic that leaves and arrives vertically.
        let k = t * t * (3. - 2. * t);
        out.push((from.0 + (to.0 - from.0) * k, top + bend * t))
    }
    out
}
/// The part of a line that is already drawn.
fn part(points: &[(f32, f32)], t: f32) -> Vec<(f32, f32)> {
    let long = |a: &(f32, f32), b: &(f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
    let total: f32 = points.windows(2).map(|p| long(&p[0], &p[1])).sum();
    let mut left = total * t.clamp(0., 1.);
    let mut out: Vec<_> = points.first().copied().into_iter().collect();
    for p in points.windows(2) {
        let n = long(&p[0], &p[1]);
        if n >= left {
            let k = if n > 0. { left / n } else { 1. };
            out.push((
                p[0].0 + (p[1].0 - p[0].0) * k,
                p[0].1 + (p[1].1 - p[0].1) * k,
            ));
            break;
        }
        left -= n;
        out.push(p[1])
    }
    out
}
struct Stroke {
    points: Vec<(f32, f32)>,
    color: Rgba,
    dashed: bool,
}
struct Spot {
    at: (f32, f32),
    node: Node,
    color: Rgba,
    spin: bool,
}
fn paint(strokes: Vec<Stroke>, spots: Vec<Spot>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let at = |p: (f32, f32)| b.origin + point(px(p.0), px(p.1));
            for s in &strokes {
                let mut path = PathBuilder::stroke(px(1.5));
                if s.dashed {
                    path = path.dash_array(&[px(2.5), px(3.)])
                }
                let mut points = s.points.iter();
                let Some(first) = points.next() else { continue };
                path.move_to(at(*first));
                points.for_each(|p| path.line_to(at(*p)));
                if let Ok(path) = path.build() {
                    w.paint_path(path, s.color)
                }
            }
            let mut disc = |c: (f32, f32), r: f32, color: Rgba| {
                let corner = at((c.0 - r, c.1 - r));
                let area = Bounds::new(corner, size(px(r * 2.), px(r * 2.)));
                w.paint_quad(fill(area, color).corner_radii(px(r)))
            };
            for s in &spots {
                match s.node {
                    Node::Dot => disc(s.at, 3.5, s.color),
                    Node::Ring => {
                        disc(s.at, 4.5, s.color);
                        disc(s.at, 3., rgb(BACK))
                    }
                    Node::Sign(_) => disc(s.at, 7., s.color),
                }
            }
            for s in spots.iter().filter(|s| s.spin) {
                let turn = motion::alive().unwrap_or(0.) * 1.1;
                let radius = if matches!(s.node, Node::Sign(_)) {
                    9.5
                } else {
                    7.
                };
                ui::sweep(at(s.at), radius, 1.4, turn, 0.62, rgb(look::SOFT), w)
            }
        },
    )
    .absolute()
    .left_0()
    .top_0()
    .w(px(GRAPH))
    .h_full()
}
impl State {
    fn lines(&self) -> Vec<Line> {
        let Some(l) = &self.local else { return vec![] };
        let merged = self.current().is_some_and(|p| p.fate == Fate::Merged);
        let step = match &self.phase {
            Phase::Busy(s) => Some(s),
            _ => None,
        };
        let own = if merged { VIOLET } else { BLUE };
        let mut out = vec![];
        // The merge itself, at the top, once there is a pull request.
        if self.current().is_some() || matches!(step, Some(Step::Open)) {
            let held = self.open_conflicts();
            let (text, tone) = match (&self.phase, self.standing()) {
                (Phase::Busy(Step::Fetch(_) | Step::Check | Step::Open), _) => {
                    ("vérification".into(), Tone::Quiet)
                }
                (Phase::Busy(Step::Settle), _) if held == 0 => ("résolus".into(), Tone::Good),
                (Phase::Busy(Step::Settle), _) => (
                    format!("{held} conflit{}", if held > 1 { "s" } else { "" }),
                    Tone::Warn,
                ),
                (Phase::Busy(Step::Seal | Step::Push(_)), _) if self.settled || held == 0 => {
                    ("résolus".into(), Tone::Good)
                }
                (_, Some((text, tone))) => (text.to_lowercase(), tone),
                _ => (String::new(), Tone::Quiet),
            };
            out.push(Line {
                key: "merge".into(),
                lane: Lane::Base,
                node: match tone {
                    Tone::Quiet => Node::Ring,
                    Tone::Good | Tone::Done => Node::Sign("check"),
                    Tone::Warn | Tone::Bad => Node::Sign("alert"),
                },
                ink: if tone == Tone::Quiet { GREY } else { ink(tone) },
                merge: false,
                spin: matches!(
                    step,
                    Some(Step::Open | Step::Fetch(_) | Step::Check | Step::Merge(_))
                ),
                title: if merged {
                    format!("Fusionnée dans {}", l.base)
                } else {
                    format!("Fusion dans {}", l.base)
                },
                strong: matches!(step, Some(Step::Check | Step::Merge(_))),
                tint: None,
                branch: None,
                held: None,
                right: (String::new(), text, ink(tone)),
            })
        }
        let mut place = self.graph.own;
        let busy = matches!(step, Some(Step::Commit(_)));
        let joining = l.merging || matches!(step, Some(Step::Join(_)));
        let mut named = false;
        if !l.files.is_empty() && !merged || joining {
            named = true;
            let n = l.files.len();
            out.push(Line {
                // The commit to come takes the place of this row.
                key: format!("own-{}", self.graph.own + 1),
                lane: Lane::Own,
                node: Node::Ring,
                ink: own,
                merge: joining,
                spin: busy || joining && step.is_some(),
                title: if joining {
                    format!("Fusion de {} dans {}", l.base, l.branch)
                } else {
                    "Changements non commités".into()
                },
                strong: true,
                tint: joining.then_some(BLUE),
                // On the base, the branch only exists once the text is there.
                branch: match (joining, &self.text) {
                    (true, _) => None,
                    (_, Some(t)) if l.on_base() => Some((t.branch.clone(), own)),
                    _ => Some((l.branch.clone(), own)).filter(|_| !l.on_base()),
                },
                held: None,
                right: (
                    String::new(),
                    match (joining, self.conflicts.len()) {
                        (true, 0) => "en cours".into(),
                        (true, n) => format!("{}/{n}", n - self.open_conflicts().min(n)),
                        _ if n == 1 => "1 fichier".into(),
                        _ => format!("{n} fichiers"),
                    },
                    look::SOFT,
                ),
            })
        }
        let (mut main, mut other) = (false, false);
        let last = self.graph.rows.len().saturating_sub(1);
        for (i, c) in self.graph.rows.iter().enumerate() {
            let hits = self.conflicts.iter().filter(|x| x.commit == c.id);
            let hits: Vec<_> = hits.collect();
            let held = self.held(&hits);
            let first = |seen: &mut bool| !std::mem::replace(seen, true);
            let branch = match c.lane {
                Lane::Own if first(&mut named) => Some((l.branch.clone(), own)),
                Lane::Base if first(&mut main) => Some((l.base.clone(), look::SOFT)),
                Lane::Other if first(&mut other) => self.graph.other.clone().map(|n| (n, TEAL)),
                _ => None,
            };
            let hot = held.is_some_and(|n| n > 0);
            out.push(Line {
                key: self.key(c, &mut place),
                lane: c.lane,
                node: if c.merge && c.lane == Lane::Own {
                    Node::Ring
                } else {
                    Node::Dot
                },
                ink: match c.lane {
                    _ if hot => AMBER,
                    Lane::Own => own,
                    Lane::Base => GREY,
                    Lane::Other => TEAL,
                },
                merge: c.merge && c.lane == Lane::Own,
                spin: c.lane == Lane::Own
                    && place + 1 == self.graph.own
                    && matches!(step, Some(Step::Push(_))),
                title: c.title.clone(),
                strong: c.lane == Lane::Own && c.id != MORE,
                tint: (c.lane == Lane::Base && i != last).then_some(AMBER),
                branch,
                held,
                right: if c.id == MORE {
                    Default::default()
                } else {
                    let who = if c.mine { "Toi" } else { c.author.as_str() };
                    let who: String = who.chars().take(16).collect();
                    (
                        c.id.chars().take(6).collect(),
                        format!("{who} · {}", ago(c.at)),
                        DIM,
                    )
                },
            })
        }
        out
    }
    /// Commits of the branch are counted from the oldest: a new one takes the
    /// place of the uncommitted work, and the others do not move.
    fn key(&self, c: &Commit, place: &mut usize) -> String {
        if c.lane != Lane::Own || c.id == MORE {
            return format!("{}-{:?}", c.id, c.lane);
        }
        let n = *place;
        *place = place.saturating_sub(1);
        format!("own-{n}")
    }
    /// The conflicts of a commit that are still in the files.
    fn held(&self, hits: &[&Conflict]) -> Option<usize> {
        if hits.is_empty() {
            return None;
        }
        if self.settled {
            return Some(0);
        }
        let Some(left) = &self.left else {
            return Some(hits.len());
        };
        // Files are settled from the top: the first conflicts go first.
        let open = hits.iter().filter(|h| {
            let same = self.conflicts.iter().filter(|c| c.file == h.file);
            let all = same.clone().count();
            let place = same.clone().position(|c| c == **h).unwrap_or(0);
            place >= all - left.get(&h.file).copied().unwrap_or(0).min(all)
        });
        Some(open.count())
    }
}
fn dots(
    lines: &[Line],
    drawn: &mut Motion,
    order: impl Fn(&str) -> f32,
) -> (Vec<Stroke>, Vec<Spot>) {
    let commits: Vec<_> = lines
        .iter()
        .map(|l| Commit {
            lane: l.lane,
            merge: l.merge,
            ..Default::default()
        })
        .collect();
    let top = lines.first().is_some_and(|l| l.key == "merge") as usize;
    let mut strokes = vec![];
    let y = |i: usize| order(&lines[i].key) + ROW / 2.;
    let mut add = |a: usize, b: usize, ink: u32, dashed: bool| {
        let pair = (lines[a].key.clone(), lines[b].key.clone());
        let born = *drawn.lines.entry(pair).or_insert_with(Instant::now);
        let t = motion::ease(since(born, 620.));
        // Drawn from the older commit up to the newer one.
        let mut points = trace((x(lines[a].lane), y(a)), (x(lines[b].lane), y(b)));
        points.reverse();
        strokes.push(Stroke {
            points: part(&points, t),
            color: Hsla::from(rgb(ink))
                .opacity(if dashed { 0.75 } else { 0.42 })
                .into(),
            dashed,
        })
    };
    for e in edges(&commits[top..]) {
        let (a, b) = (e.from + top, e.to + top);
        let ink = match e.lanes.0 {
            Lane::Base => GREY,
            Lane::Own if lines[a].ink == VIOLET => VIOLET,
            Lane::Own => BLUE,
            Lane::Other => TEAL,
        };
        add(a, b, ink, false)
    }
    if top == 1
        && let Some(own) = lines.iter().position(|l| l.lane == Lane::Own)
    {
        // Still to come: dashed until it is merged.
        let done = lines[0].ink == VIOLET;
        let pair = ("merge".to_owned(), lines[own].key.clone());
        let born = *drawn.lines.entry(pair).or_insert_with(Instant::now);
        // The same curve as the others, upside down.
        let mut points = trace((x(Lane::Own), -y(own)), (x(Lane::Base), -y(0)));
        points.iter_mut().for_each(|p| p.1 = -p.1);
        strokes.push(Stroke {
            points: part(&points, motion::ease(since(born, 520.))),
            color: Hsla::from(rgb(lines[0].ink)).opacity(0.85).into(),
            dashed: !done,
        })
    }
    let spots = lines
        .iter()
        .enumerate()
        .map(|(i, l)| Spot {
            at: (x(l.lane), y(i)),
            node: l.node,
            color: rgb(l.ink),
            spin: l.spin,
        })
        .collect();
    (strokes, spots)
}
impl Chat {
    fn pr_graph(&self, width: f32, w: &mut Window, cx: &App) -> Div {
        let wide = width > 490.;
        let lines = self.pr.lines();
        let mut m = self.pr.motion.borrow_mut();
        let m = &mut *m;
        let start = *m.opened.get_or_insert_with(Instant::now);
        let fresh = start.elapsed() < Duration::from_millis(60);
        m.rows.retain(|k, _| lines.iter().any(|l| l.key == *k));
        let mut moving = false;
        for (i, l) in lines.iter().enumerate() {
            let goal = i as f32 * ROW;
            let known = m.rows.entry(l.key.clone()).or_insert_with(|| {
                let mut y = motion::Spring::default();
                y.snap(goal);
                Move {
                    y,
                    born: Instant::now()
                        + Duration::from_millis(if fresh { i as u64 * 34 } else { 0 }),
                    order: i,
                    title: l.title.clone(),
                    changed: (!fresh).then(Instant::now),
                }
            });
            if known.title != l.title {
                known.title = l.title.clone();
                known.changed = Some(Instant::now())
            }
            known.order = i;
            known.y.to(goal, w);
            moving |=
                since(known.born, 950.) < 1. || known.changed.is_some_and(|t| since(t, 700.) < 1.);
        }
        let height = m.height.to(lines.len() as f32 * ROW, w);
        let places: HashMap<_, _> = m.rows.iter().map(|(k, r)| (k.clone(), r.y.at)).collect();
        let place = |k: &str| places.get(k).copied().unwrap_or_default();
        let (strokes, spots) = dots(&lines, m, place);
        moving |= m.lines.values().any(|t| since(*t, 640.) < 1.);
        if moving {
            w.request_animation_frame()
        }
        let mut body = div()
            .relative()
            .w_full()
            .h(px(height.max(ROW)))
            .overflow_hidden()
            .child(paint(strokes, spots));
        for l in lines {
            let r = &m.rows[&l.key];
            let age = r.born.max(start);
            let alpha = if age > Instant::now() {
                0.
            } else {
                motion::ease(since(age, 260.))
            };
            let glow = l.tint.filter(|_| r.changed.is_some());
            let glow = glow.map(|c| (c, 1. - since(r.born, 1500.)));
            let t = r.changed.map_or(1., |t| since(t, 640.));
            if let Node::Sign(sign) = l.node {
                let mark = row()
                    .absolute()
                    .left(px(x(l.lane) - 7.))
                    .top(px(r.y.at + ROW / 2. - 7.))
                    .size(px(14.))
                    .justify_center();
                body = body.child(if sign == "alert" {
                    mark.text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0x17171a))
                        .child("!")
                } else {
                    mark.child(ui::glyph(sign, 9., 0x17171a))
                })
            }
            let hot = l.held.is_some_and(|n| n > 0);
            let color = match () {
                _ if hot => AMBER,
                _ if l.strong => TEXT,
                _ => look::MUTED,
            };
            // What stands on the right keeps its place: the title gives way.
            let side = l
                .branch
                .as_ref()
                .map_or(0., |b| b.0.chars().take(30).count() as f32 * 6.7 + 18.)
                + if l.held.is_some() { 24. } else { 0. }
                + if wide && !l.right.0.is_empty() {
                    52.
                } else {
                    0.
                }
                + l.right.1.chars().count() as f32 * 6.4
                + 20.;
            let title = chrome::caption(l.title.clone(), width - GRAPH - side, 13., cx);
            let mut line = row()
                .absolute()
                .left_0()
                .right_0()
                .top(px(r.y.at))
                .h(px(ROW))
                .pl(px(GRAPH))
                .gap(px(8.))
                .opacity(alpha)
                .when_some(glow.filter(|g| g.1 > 0.), |d, (c, a)| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(6.))
                            .bg(Hsla::from(rgb(c)).opacity(0.13 * a)),
                    )
                })
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_size(px(13.))
                        .text_color(rgb(color))
                        .child(spell(&title, t)),
                );
            if let Some((name, c)) = &l.branch {
                line = line.child(chip(name, *c, cx).flex_shrink_0())
            }
            line = match l.held {
                Some(0) => line.child(ui::glyph("check", 13., GREEN)),
                Some(n) => line.child(
                    row()
                        .size(px(16.))
                        .flex_shrink_0()
                        .justify_center()
                        .rounded(px(5.))
                        .bg(Hsla::from(rgb(AMBER)).opacity(0.16))
                        .child(
                            small(n.to_string())
                                .text_size(px(11.))
                                .text_color(rgb(AMBER)),
                        ),
                ),
                None => line,
            };
            let (id, text, c) = l.right;
            body = body.child(
                line.child(div().flex_1())
                    .when(wide && !id.is_empty(), |d| {
                        d.child(code(id, cx).text_color(rgb(0x67676d)))
                    })
                    .child(small(text).flex_shrink_0().text_color(rgb(c))),
            )
        }
        body
    }
    /// The two versions of each conflict.
    fn pr_versions(&self, cx: &App) -> Div {
        let list = &self.pr.conflicts;
        let who = list.first().map_or("", |c| c.author.as_str());
        let alone = list.iter().all(|c| c.author == who);
        let base = self.pr.local.as_ref().map_or("", |l| l.base.as_str());
        let head = if alone && !who.is_empty() {
            format!("{who} a changé les mêmes lignes sur {base}")
        } else {
            format!("Les mêmes lignes ont changé sur {base}")
        };
        let side = |name: &str, lines: &[String], color: u32| {
            let first = lines.first().map_or("(supprimé)", |l| l.trim());
            let mut text: String = first.chars().take(42).collect();
            if first.chars().nth(42).is_some() {
                text.push('…')
            }
            let more = lines.len().saturating_sub(1);
            let name: String = name
                .split_whitespace()
                .next()
                .unwrap_or("")
                .chars()
                .take(10)
                .collect();
            row()
                .gap(px(9.))
                .pl(px(8.))
                .border_l_2()
                .border_color(Hsla::from(rgb(color)).opacity(0.7))
                .child(small(name).w(px(62.)).flex_shrink_0())
                .child(code(text, cx).text_color(rgb(TEXT)))
                .when(more > 0, |d| d.child(small(format!("+{more}"))))
        };
        ui::popover()
            .w(px(430.))
            .p(px(12.))
            .gap(px(9.))
            .child(small(head).text_color(rgb(look::SOFT)))
            .children(list.iter().take(5).map(|c| {
                let file = c.file.rsplit('/').next().unwrap_or(&c.file).to_owned();
                col()
                    .gap(px(3.))
                    .child(
                        row()
                            .gap(px(6.))
                            .child(small(file).text_color(rgb(TEXT)))
                            .when(c.line > 0, |d| d.child(small(format!("ligne {}", c.line)))),
                    )
                    .child(side(&c.author, &c.theirs, AMBER))
                    .child(side("Toi", &c.ours, BLUE))
            }))
            .when(list.len() > 5, |d| {
                d.child(small(format!("et {} autres", list.len() - 5)))
            })
    }
    fn pr_checks(&self, cx: &mut Context<Desk>) -> Option<Div> {
        let p = self.pr.current().filter(|p| !p.checks.is_empty())?;
        let calm = self.pr.conflicts.is_empty() || p.count(Verdict::Failed) > 0;
        if !calm || p.fate != Fate::Open {
            return None;
        }
        // What needs attention comes first.
        let mut list: Vec<_> = p.checks.iter().collect();
        list.sort_by_key(|c| match c.verdict {
            Verdict::Failed => 0,
            Verdict::Waiting => 1,
            Verdict::Passed => 2,
            Verdict::Skipped => 3,
        });
        let more = list.len().saturating_sub(5);
        let items = list.into_iter().take(5).enumerate().map(|(i, c)| {
            let (sign, color, word) = match c.verdict {
                Verdict::Passed => ("check", GREEN, "réussie"),
                Verdict::Failed => ("alert", RED, "en échec"),
                Verdict::Waiting => ("clock", DIM, "en cours"),
                Verdict::Skipped => ("right", DIM, "ignorée"),
            };
            let time = c.seconds.map_or(String::new(), |s| {
                format!(" · {}", timeline::brief(Duration::from_secs(s)))
            });
            let hint = format!("{} : {word}{time}", c.name);
            let url = c.url.clone();
            let mut name: String = c.name.chars().take(24).collect();
            if c.name.chars().nth(24).is_some() {
                name = format!("{}…", name.trim_end())
            }
            row()
                .id(("pr-check", i))
                .gap(px(5.))
                .px(px(5.))
                .h(px(23.))
                .rounded(px(6.))
                .when(!url.is_empty(), |d| {
                    d.cursor_pointer()
                        .hover(|d| d.bg(rgba(0xffffff0d)))
                        .on_click(move |_, _, cx| cx.open_url(&url))
                })
                .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(hint.clone())).into())
                .child(ui::glyph(sign, 12., color))
                .child(small(name).text_color(rgb(look::SOFT)))
        });
        let _ = cx;
        Some(
            row()
                .flex_wrap()
                .gap(px(6.))
                .ml(px(-3.))
                .mt(px(6.))
                .children(items)
                .when(more > 0, |d| d.child(small(format!("+{more}")))),
        )
    }
    /// What would leave the computer, before it does.
    fn pr_preview_body(&self, cx: &mut Context<Desk>) -> Div {
        let Some(l) = &self.pr.local else {
            return col();
        };
        let open = self.pr.unfolded;
        let body = self.pr.text.as_ref().map(|t| t.body.clone());
        let body = body.filter(|b| !b.is_empty() && self.pr.current().is_none());
        let n = l.files.len();
        let what = match (n, body.is_some()) {
            (0, _) => "Description".to_owned(),
            (1, true) => "1 fichier et la description".into(),
            (1, false) => "1 fichier".into(),
            (n, true) => format!("{n} fichiers et la description"),
            (n, false) => format!("{n} fichiers"),
        };
        let mut out = col().mt(px(8.)).gap(px(5.));
        if n > 0 || body.is_some() {
            out = out.child(
                row()
                    .id("pr-unfold")
                    .gap(px(6.))
                    .cursor_pointer()
                    .child(motion::chevron(open, false, 11.))
                    .child(small(what).text_color(rgb(look::SOFT)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        let p = &mut s.chats[s.index].pr;
                        p.unfolded = !p.unfolded;
                        cx.notify()
                    })),
            )
        }
        if open {
            let files = l.files.iter().take(40).map(|c| {
                row()
                    .gap(px(7.))
                    .child(
                        small(if c.new { "+" } else { "·" })
                            .w(px(8.))
                            .text_color(rgb(if c.new { GREEN } else { DIM })),
                    )
                    .child(code(c.path.clone(), cx).min_w_0().truncate())
            });
            let files: Vec<_> = files.collect();
            out = out
                .child(col().pl(px(17.)).gap(px(2.)).children(files))
                .when(n > 40, |d| d.child(small(format!("et {} autres", n - 40))))
                .children(body.map(|b| {
                    label(b)
                        .pl(px(17.))
                        .pt(px(4.))
                        .text_size(px(12.5))
                        .line_height(px(18.))
                        .text_color(rgb(look::SOFT))
                }))
        }
        if !l.aside.is_empty() {
            let names = l
                .aside
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            let more = l.aside.len().saturating_sub(3);
            let more = if more > 0 {
                format!(" et {more} autres")
            } else {
                String::new()
            };
            out = out.child(
                row()
                    .gap(px(6.))
                    .child(ui::glyph("shield", 13., AMBER))
                    .child(
                        small(format!(
                            "{} : {names}{more}",
                            if l.aside.len() > 1 {
                                "Laissés de côté"
                            } else {
                                "Laissé de côté"
                            }
                        ))
                        .text_color(rgb(AMBER)),
                    ),
            )
        }
        out
    }
    fn pr_foot(&self, cx: &mut Context<Desk>) -> Div {
        let p = &self.pr;
        let bar = row().mt(px(11.)).min_h(px(28.)).gap(px(8.));
        let say = |d: Div, sign: AnyElement, text: AnyElement| {
            d.child(
                row()
                    .size(px(18.))
                    .justify_center()
                    .flex_shrink_0()
                    .child(sign),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .child(text),
            )
        };
        let sign = |key: &'static str, color: u32| ui::glyph(key, 14., color).into_any_element();
        let l = p.local.as_ref();
        match &p.phase {
            Phase::Busy(step) => {
                let mut text = step.text();
                if *step == Step::Settle {
                    let all = p.conflicts.len();
                    let done = all - p.open_conflicts().min(all);
                    text = if done < all {
                        format!("L’agent résout le conflit {} sur {all}", done + 1)
                    } else {
                        "L’agent vérifie le résultat".into()
                    }
                }
                say(
                    bar,
                    ui::orb().into_any_element(),
                    motion::sheen(text, true).into_any_element(),
                )
            }
            Phase::Preview => {
                let ready = p.text.is_some();
                let new = l.is_some_and(|l| l.on_base());
                let name = match (&p.text, l) {
                    (Some(t), _) if new => t.branch.clone(),
                    (_, Some(l)) if !new => l.branch.clone(),
                    _ => "une nouvelle branche".into(),
                };
                let base = l.map_or("", |l| l.base.as_str());
                let update = p.current().is_some();
                let text = match (ready, update) {
                    (false, _) => {
                        motion::sheen("Rédaction du titre…".into(), true).into_any_element()
                    }
                    (_, true) => format!("Envoi sur {name}").into_any_element(),
                    _ => format!("{name} → {base}").into_any_element(),
                };
                let icon = if ready {
                    sign("branch6", look::SOFT)
                } else {
                    ui::orb().into_any_element()
                };
                say(bar, icon, text)
                    .child(button("pr-cancel", "Annuler", false).on_click(cx.listener(
                        |s, _, _, cx| {
                            let c = &mut s.chats[s.index];
                            c.pr_turn_page();
                            c.pr.phase = Phase::Rest;
                            c.pr.note = None;
                            c.pr.text = None;
                            c.pr.title = None;
                            c.pr_stir();
                            cx.notify()
                        },
                    )))
                    .child(
                        button(
                            "pr-send",
                            if update { "Envoyer" } else { "Créer la PR" },
                            true,
                        )
                        .when(!ready, |d| d.opacity(0.4))
                        .on_click(cx.listener(|s, _, _, cx| s.pr_confirm(cx))),
                    )
            }
            Phase::Rest => {
                let Some(pull) = p.current() else {
                    let text = match l {
                        Some(l) if l.worth() => "Prêt à devenir une pull request",
                        _ => "Rien à envoyer pour le moment",
                    };
                    return say(bar, sign("pull", DIM), text.into_any_element()).when(
                        p.offers(),
                        |d| {
                            d.child(
                                button("pr-start", "Créer la PR", true)
                                    .on_click(cx.listener(|s, _, _, cx| s.pr_preview(cx))),
                            )
                        },
                    );
                };
                let url = pull.url.clone();
                let web =
                    button("pr-web", "GitHub", false).on_click(move |_, _, cx| cx.open_url(&url));
                if l.is_some_and(|l| l.merging) {
                    return say(
                        bar,
                        sign("alert", AMBER),
                        "Une fusion est en cours dans ce dossier".into_any_element(),
                    )
                    .child(
                        button("pr-abort", "Abandonner", false)
                            .on_click(cx.listener(|s, _, _, cx| s.pr_give_up(cx))),
                    )
                    .child(
                        button("pr-resolve", "Reprendre", true)
                            .on_click(cx.listener(|s, _, _, cx| s.pr_resolve(cx))),
                    );
                }
                let (text, tone) = p.standing().unwrap_or_default();
                match tone {
                    Tone::Warn if !p.conflicts.is_empty() || pull.dirty => {
                        let base = pull.base.clone();
                        let seen = !p.conflicts.is_empty();
                        let link =
                            row()
                                .id("pr-conflicts")
                                .relative()
                                .gap(px(5.))
                                .child(
                                    div()
                                        .text_color(rgb(AMBER))
                                        .when(seen, |d| {
                                            d.border_b_1()
                                                .border_color(Hsla::from(rgb(AMBER)).opacity(0.5))
                                        })
                                        .child(text),
                                )
                                .child(format!("avec {base}"))
                                .on_hover(cx.listener(|s, on: &bool, _, cx| {
                                    s.chats[s.index].pr.peek = *on;
                                    cx.notify()
                                }))
                                .when(p.peek && seen, |d| {
                                    d.child(
                                        div().absolute().left_0().top_0().size(px(0.)).child(
                                            deferred(
                                                anchored()
                                                    .anchor(Corner::BottomLeft)
                                                    .offset(point(px(-8.), px(-8.)))
                                                    .snap_to_window_with_margin(px(10.))
                                                    .child(motion::appear(
                                                        self.pr_versions(cx),
                                                        "pr-peek",
                                                        150,
                                                        4.,
                                                    )),
                                            ),
                                        ),
                                    )
                                });
                        // No `truncate` here: it would also cut the card above.
                        bar.child(
                            row()
                                .size(px(18.))
                                .justify_center()
                                .child(sign("alert", AMBER)),
                        )
                        .child(row().text_size(px(13.)).child(link))
                        .child(div().flex_1())
                        .child(web)
                        .child(
                            button("pr-resolve", "Résoudre les conflits", true)
                                .on_click(cx.listener(|s, _, _, cx| s.pr_resolve(cx))),
                        )
                    }
                    Tone::Warn => {
                        let n = p.unsent();
                        let what = if n == 1 {
                            "1 changement pas encore envoyé".to_owned()
                        } else {
                            format!("{n} changements pas encore envoyés")
                        };
                        say(bar, sign("refresh6", AMBER), what.into_any_element())
                            .child(web)
                            .child(
                                button("pr-more", "Envoyer", true)
                                    .on_click(cx.listener(|s, _, _, cx| s.pr_preview(cx))),
                            )
                    }
                    Tone::Done => say(
                        bar,
                        sign("branch6", VIOLET),
                        format!("Fusionnée dans {}", pull.base).into_any_element(),
                    )
                    .child(web),
                    _ => {
                        let method = p.repo.as_ref().map(|r| r.method.text());
                        let good = tone == Tone::Good;
                        let words = match (p.sure, good) {
                            (true, _) => format!(
                                "Fusionner #{} dans {}, {} ?",
                                pull.number,
                                pull.base,
                                method.unwrap_or_default()
                            ),
                            (_, true) => "Prête à fusionner".into(),
                            _ => text,
                        };
                        let icon = match tone {
                            Tone::Good => sign("check", GREEN),
                            Tone::Bad => sign("alert", RED),
                            _ => sign("clock", DIM),
                        };
                        let bar = say(bar, icon, words.into_any_element());
                        if p.sure {
                            return bar
                                .child(button("pr-keep", "Annuler", false).on_click(cx.listener(
                                    |s, _, _, cx| {
                                        s.chats[s.index].pr.sure = false;
                                        cx.notify()
                                    },
                                )))
                                .child(
                                    button("pr-merge-now", "Fusionner", true)
                                        .on_click(cx.listener(|s, _, _, cx| s.pr_merge(cx))),
                                );
                        }
                        let can = good && p.repo.as_ref().is_some_and(|r| r.writes);
                        bar.child(web).when(can, |d| {
                            d.child(
                                button("pr-merge", "Fusionner", true)
                                    .on_click(cx.listener(|s, _, _, cx| s.pr_merge(cx))),
                            )
                        })
                    }
                }
            }
        }
    }
    pub fn pr_card(&self, i: usize, width: Pixels, w: &mut Window, cx: &mut Context<Desk>) -> Div {
        let p = &self.pr;
        if p.card != Some(i) {
            return row()
                .gap(px(7.))
                .child(ui::glyph("pull", 13., DIM))
                .child(small("La carte de la pull request est plus bas"));
        }
        let pull = p.current();
        let title = match (&p.phase, pull, &p.text) {
            (Phase::Preview, None, _) if p.title.is_some() => None,
            (Phase::Preview, None, None) => Some("Nouvelle pull request".to_owned()),
            (Phase::Busy(_), None, Some(t)) => Some(t.title.clone()),
            (_, Some(p), _) => Some(p.title.clone()),
            _ => p.local.as_ref().map(|l| l.branch.clone()),
        };
        let mut head = row().h(px(34.)).gap(px(7.));
        if let Some(title) = title {
            head = head
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .children(pull.map(|p| {
                    small(format!("#{}", p.number))
                        .text_size(px(14.))
                        .flex_shrink_0()
                }))
                .child(div().flex_1())
        } else if let Some(input) = &p.title {
            head = head.child(field(input.clone()).mx(px(-6.)))
        }
        // More work for the same pull request: only its commit has a new name.
        let note = p.title.clone().filter(|_| {
            p.phase == Phase::Preview
                && pull.is_some()
                && p.local.as_ref().is_some_and(|l| !l.files.is_empty())
        });
        if let Some(pull) = pull {
            let (text, color) = match pull.fate {
                Fate::Merged => ("Fusionnée", VIOLET),
                Fate::Closed => ("Fermée", RED),
                Fate::Open if pull.draft => ("Brouillon", DIM),
                Fate::Open => ("Ouverte", GREEN),
            };
            head = head
                .child(
                    div()
                        .size(px(6.))
                        .rounded_full()
                        .flex_shrink_0()
                        .bg(rgb(color)),
                )
                .child(small(text).text_color(rgb(color)))
        }
        let inner = f32::from(width) - 32.;
        col()
            .w_full()
            .px(px(15.))
            .pt(px(8.))
            .pb(px(12.))
            .rounded(px(14.))
            .border_1()
            .border_color(rgba(0xffffff17))
            .bg(rgb(BACK))
            .child(head)
            .children(note.map(|input| {
                row()
                    .h(px(30.))
                    .gap(px(9.))
                    .child(small("Message du commit"))
                    .child(field(input))
            }))
            .child(self.pr_graph(inner, w, cx).mt(px(4.)))
            .when(p.phase == Phase::Preview, |d| {
                d.child(self.pr_preview_body(cx))
            })
            .children(self.pr_checks(cx))
            .child(self.pr_foot(cx))
            .children(p.note.as_ref().map(|n| {
                label(n.clone())
                    .mt(px(6.))
                    .text_size(px(12.5))
                    .line_height(px(17.))
                    .text_color(rgb(AMBER))
            }))
    }
}
impl Desk {
    /// The number, the state and its tone: what the composer says of it.
    fn pr_face(&self, c: &Chat) -> Option<(Option<String>, String, Tone)> {
        let p = &c.pr;
        p.local.as_ref().filter(|_| p.shown())?;
        let (text, tone) = match (&p.phase, p.standing()) {
            (Phase::Busy(Step::Settle | Step::Seal | Step::Join(_)), _) => {
                ("Résolution".into(), Tone::Quiet)
            }
            (Phase::Busy(Step::Merge(_)), _) => ("Fusion".into(), Tone::Quiet),
            (Phase::Busy(_), None) => ("Création de la PR".into(), Tone::Quiet),
            (Phase::Busy(_), Some(_)) => ("Mise à jour".into(), Tone::Quiet),
            (_, Some(s)) => s,
            _ => ("Créer la PR".into(), Tone::Quiet),
        };
        Some((p.current().map(|p| format!("#{}", p.number)), text, tone))
    }
    fn pr_sized(&self, c: &Chat, tone: Tone) -> bool {
        let l = c.pr.local.as_ref();
        tone != Tone::Done && l.is_some_and(|l| l.plus + l.minus > 0)
    }
    /// What the chip keeps beside the notice of the thread, and its width. The
    /// size of the changes goes first, then the words; the number always stays.
    pub fn pr_room(&self, c: &Chat, column: f32, notice: bool, w: &Window) -> (bool, bool, f32) {
        /// Enough for a question or a permission.
        const NOTICE: f32 = 420.;
        let Some((number, text, tone)) = self.pr_face(c) else {
            return (false, false, 0.);
        };
        let wide = |t: &str| pill::measure(t, 12.5, FontWeight::NORMAL, w);
        let words = wide(&text) + 6.;
        let base = match &number {
            Some(n) => 48. + wide(n),
            None => 42. + words,
        };
        let words = if number.is_some() { words } else { 0. };
        let sized = c.pr.local.as_ref().filter(|_| self.pr_sized(c, tone));
        let size = sized.map_or(0., |l| wide(&format!("+{}−{}", l.plus, l.minus)) + 75.);
        let most = column - if notice { NOTICE + 10. } else { 0. };
        let sized = base + words + size <= most;
        let spoken = base + words <= most;
        let kept = base + if spoken { words } else { 0. } + if sized { size } else { 0. };
        (spoken, sized, kept)
    }
    /// Above the draft, on the left: the pull request, and its size.
    pub fn pr_chip(
        &self,
        c: &Chat,
        words: bool,
        sized: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        // It floats over the end of the thread, like the notices beside it.
        let shell = |id: &'static str| {
            row()
                .id(id)
                .h(px(pill::FOOT))
                .px(px(12.))
                .gap(px(6.))
                .flex_shrink_0()
                .rounded(px(pill::FOOT / 2.))
                .border_1()
                .border_color(rgba(0xffffff1f))
                .bg(rgb(0x212123))
                .shadow_lg()
                .occlude()
                .cursor_pointer()
                .hover(|d| d.bg(rgb(0x2a2a2d)))
        };
        let (number, text, tone) = self.pr_face(c)?;
        let l = c.pr.local.as_ref()?;
        let busy = matches!(c.pr.phase, Phase::Busy(_));
        let idle = c.run.start.is_none();
        let color = if tone == Tone::Quiet {
            look::SOFT
        } else {
            ink(tone)
        };
        let main = shell("pr-chip")
            .when(!idle && !busy && number.is_none(), |d| d.opacity(0.45))
            .map(|d| match busy {
                true => d.child(row().size(px(15.)).justify_center().child(ui::orb())),
                // Its colour is the state, as on GitHub.
                false => d.child(ui::glyph("pull", 14., color)),
            })
            .children(
                number
                    .clone()
                    .map(|n| small(n).text_size(px(12.5)).text_color(rgb(TEXT))),
            )
            .when(words || number.is_none(), |d| {
                d.child(
                    small(text.clone())
                        .text_size(px(12.5))
                        .text_color(rgb(color)),
                )
            })
            .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(text.clone())).into())
            .on_click(cx.listener(|s, _, _, cx| s.pr_open(cx)));
        let mut out = row().flex_shrink_0().gap(px(6.)).child(main);
        if sized && self.pr_sized(c, tone) {
            let all = (l.plus + l.minus) as f32;
            let green = (l.plus as f32 / all * 5.).round() as usize;
            let squares = (0..5).map(|i| {
                div()
                    .size(px(5.))
                    .rounded(px(1.))
                    .bg(rgb(if i < green { GREEN } else { RED }))
            });
            out = out.child(
                shell("pr-size")
                    .child(small(format!("+{}", l.plus)).text_color(rgb(GREEN)))
                    .child(small(format!("−{}", l.minus)).text_color(rgb(RED)))
                    .child(row().gap(px(1.5)).children(squares))
                    .tooltip(|_, cx| cx.new(|_| ui::Tip("Voir les changements")).into())
                    .on_click(cx.listener(|s, _, w, cx| s.show_review(w, cx))),
            )
        }
        Some(out)
    }
}
#[cfg(test)]
mod tests {
    use super::{part, trace};
    #[test]
    fn a_line_grows_from_its_start_and_reaches_its_end() {
        let line = trace((21., 0.), (9., 100.));
        assert_eq!((line[0], *line.last().unwrap()), ((21., 0.), (9., 100.)));
        // Straight down its own lane, then across.
        assert_eq!(line[1].0, 21.);
        assert!(line[1].1 > 60.);
        let end = part(&line, 1.);
        let end = end.last().unwrap();
        assert!((end.0 - 9.).abs() < 0.01 && (end.1 - 100.).abs() < 0.01);
        let half = part(&line, 0.5);
        assert!(half.last().unwrap().1 < 60. && half.last().unwrap().0 == 21.);
        assert_eq!(part(&line, 0.).last(), Some(&(21., 0.)));
        assert_eq!(trace((9., 0.), (9., 27.)).len(), 2);
    }
}
