use super::*;
use pulldown_cmark::{
    Alignment, CodeBlockKind, Event as Md, Options, Parser, Tag, TagEnd, TextMergeStream,
};
use std::{ops::Range, sync::LazyLock};
use syntect::{
    easy::HighlightLines, highlighting::ThemeSet, parsing::SyntaxSet, util::LinesWithEndings,
};
type Spans = Vec<(Range<usize>, HighlightStyle)>;
static SYNTAX: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
static THEMES: LazyLock<ThemeSet> = LazyLock::new(ThemeSet::load_defaults);
type HighlightCache = std::collections::VecDeque<(String, String, Spans)>;
thread_local! {
    static HIGHLIGHTS: std::cell::RefCell<HighlightCache> = const {
        std::cell::RefCell::new(std::collections::VecDeque::new())
    };
}
pub(crate) fn highlight(lang: &str, src: &str) -> Spans {
    if src.len() > 32000 || lang.is_empty() || lang.len() > 80 {
        return vec![];
    }
    HIGHLIGHTS.with(|cache| {
        let mut items = cache.borrow_mut();
        if let Some((_, _, spans)) = items.iter().find(|(l, s, _)| l == lang && s == src) {
            return spans.clone();
        }
        let spans = highlight_uncached(lang, src);
        if items.len() >= 24 {
            items.pop_back();
        }
        items.push_front((lang.to_owned(), src.to_owned(), spans.clone()));
        spans
    })
}
fn highlight_uncached(lang: &str, src: &str) -> Spans {
    let Some(syntax) = SYNTAX.find_syntax_by_token(lang) else {
        return vec![];
    };
    let mut h = HighlightLines::new(syntax, &THEMES.themes["base16-ocean.dark"]);
    let mut spans = vec![];
    let mut pos = 0;
    for line in LinesWithEndings::from(src) {
        let Ok(parts) = h.highlight_line(line, &SYNTAX) else {
            break;
        };
        for (style, s) in parts {
            let c = style.foreground;
            let color = rgb((c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32);
            spans.push((
                pos..pos + s.len(),
                HighlightStyle {
                    color: Some(color.into()),
                    ..Default::default()
                },
            ));
            pos += s.len();
        }
    }
    spans
}
#[derive(Default, Debug, PartialEq)]
enum Marker {
    #[default]
    None,
    Bullet,
    Number(u64),
    Task(bool),
}
#[derive(Default)]
struct Block {
    text: String,
    lang: Option<String>,
    heading: u8,
    depth: usize,
    marker: Marker,
    quoted: bool,
    divider: bool,
    spans: Spans,
    links: Vec<links::Link>,
    table: Option<Table>,
}
#[derive(Default)]
struct Table {
    align: Vec<Alignment>,
    rows: Vec<Vec<Block>>,
}
impl Table {
    /// Relative widths follow the longest line of each column, within bounds
    /// that keep a one-word column readable next to a paragraph.
    fn shares(&self) -> Vec<f32> {
        let count = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut size = vec![7f32; count];
        for row in &self.rows {
            for (i, cell) in row.iter().enumerate() {
                let n = cell.text.lines().map(|l| l.chars().count()).max();
                size[i] = size[i].max((n.unwrap_or(0) as f32).min(46.));
            }
        }
        let total: f32 = size.iter().sum();
        size.iter().map(|n| n / total.max(1.)).collect()
    }
}
fn parse(src: &str) -> Vec<Block> {
    let mut blocks = vec![];
    let mut b = Block::default();
    let mut bold = 0usize;
    let mut italic = 0usize;
    let mut lists = vec![];
    let mut quotes = 0usize;
    let mut strike = 0usize;
    let mut link: Option<(usize, String)> = None;
    let mut table: Option<Table> = None;
    let flush = |blocks: &mut Vec<Block>, b: &mut Block| {
        if !b.text.is_empty()
            || b.lang.is_some()
            || b.divider
            || b.table.is_some()
            || b.marker != Marker::None
        {
            if let Some(lang) = &b.lang {
                b.spans = highlight(lang, &b.text);
            }
            blocks.push(std::mem::take(b))
        }
    };
    // Keep bullets, numbers and checkboxes out of the UTF-8 byte ranges used by
    // StyledText. Wrapped lines then align with the item, not its marker.
    let options =
        Options::ENABLE_TASKLISTS | Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    for event in TextMergeStream::new(Parser::new_ext(src, options)) {
        // Aligned cells move their text: a logo could not follow it.
        let logo = !table.as_ref().is_some_and(|t| {
            let column = t.rows.last().map_or(0, Vec::len);
            matches!(
                t.align.get(column),
                Some(Alignment::Right | Alignment::Center)
            )
        });
        let style = HighlightStyle {
            font_weight: (bold > 0).then_some(FontWeight::BOLD),
            font_style: (italic > 0).then_some(FontStyle::Italic),
            strikethrough: (strike > 0).then_some(StrikethroughStyle {
                thickness: px(1.),
                color: None,
            }),
            ..Default::default()
        };
        if b.text.is_empty() && b.lang.is_none() {
            b.depth = lists.len();
            b.quoted = quotes > 0;
        }
        match event {
            Md::Start(Tag::Table(align)) => {
                flush(&mut blocks, &mut b);
                table = Some(Table {
                    align,
                    rows: vec![],
                });
            }
            Md::Start(Tag::TableHead | Tag::TableRow) => {
                if let Some(t) = &mut table {
                    t.rows.push(vec![]);
                }
            }
            Md::End(TagEnd::TableCell) => {
                let cell = std::mem::take(&mut b);
                if let Some(row) = table.as_mut().and_then(|t| t.rows.last_mut()) {
                    row.push(cell);
                }
            }
            Md::End(TagEnd::Table) => {
                b = Block {
                    table: table.take(),
                    depth: lists.len(),
                    quoted: quotes > 0,
                    ..Default::default()
                };
                flush(&mut blocks, &mut b);
            }
            Md::Start(Tag::Strikethrough) => strike += 1,
            Md::End(TagEnd::Strikethrough) => strike = strike.saturating_sub(1),
            Md::Start(Tag::Link { dest_url, .. }) => {
                link = Some((b.text.len(), dest_url.to_string()))
            }
            Md::End(TagEnd::Link) => {
                if let Some((start, url)) = link.take()
                    && start < b.text.len()
                    && links::web(&url)
                {
                    // Highlights must not overlap: the link style replaces any
                    // emphasis or code style inside its label.
                    let label = b.text.split_off(start);
                    b.spans.retain(|(r, _)| r.end <= start);
                    let link = links::add(&mut b.text, &mut b.spans, &label, &url, style, logo);
                    b.links.push(link);
                }
            }
            Md::Start(Tag::CodeBlock(k)) => {
                if !b.text.is_empty() {
                    flush(&mut blocks, &mut b);
                }
                b.depth = lists.len();
                b.quoted = quotes > 0;
                b.lang = Some(match k {
                    CodeBlockKind::Fenced(l) => {
                        l.split_whitespace().next().unwrap_or("").to_owned()
                    }
                    _ => String::new(),
                })
            }
            Md::Start(Tag::Heading { level, .. }) => b.heading = level as u8,
            Md::Start(Tag::Strong) => bold += 1,
            Md::End(TagEnd::Strong) => bold = bold.saturating_sub(1),
            Md::Start(Tag::Emphasis) => italic += 1,
            Md::End(TagEnd::Emphasis) => italic = italic.saturating_sub(1),
            Md::Start(Tag::List(n)) => {
                flush(&mut blocks, &mut b);
                lists.push(n)
            }
            Md::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Md::Start(Tag::Item) => {
                b.marker = if let Some(Some(n)) = lists.last_mut() {
                    let value = *n;
                    *n = n.saturating_add(1);
                    Marker::Number(value)
                } else {
                    Marker::Bullet
                };
            }
            Md::TaskListMarker(done) => b.marker = Marker::Task(done),
            Md::Start(Tag::BlockQuote(_)) => {
                quotes += 1;
                b.quoted = true;
            }
            Md::End(TagEnd::BlockQuote(_)) => {
                flush(&mut blocks, &mut b);
                quotes = quotes.saturating_sub(1);
            }
            Md::Rule => {
                flush(&mut blocks, &mut b);
                b.divider = true;
                flush(&mut blocks, &mut b);
            }
            Md::End(TagEnd::Paragraph | TagEnd::Item | TagEnd::Heading(_) | TagEnd::CodeBlock) => {
                flush(&mut blocks, &mut b)
            }
            Md::HardBreak | Md::SoftBreak => b.text.push('\n'),
            Md::Code(t) if link.is_none() && links::find(&t) == [0..t.len()] => {
                let made = links::add(&mut b.text, &mut b.spans, &t, &t, style, logo);
                b.links.push(made);
            }
            Md::Code(t) => {
                let start = b.text.len();
                b.text.push_str(&t);
                b.spans.push((
                    start..b.text.len(),
                    HighlightStyle {
                        color: Some(rgb(ICE).into()),
                        background_color: Some(rgb(0x22262a).into()),
                        ..Default::default()
                    },
                ))
            }
            Md::Text(t) if link.is_none() && b.lang.is_none() => {
                links::append(&mut b.text, &mut b.spans, &mut b.links, &t, style, logo)
            }
            Md::Text(t) | Md::Html(t) | Md::InlineHtml(t) => {
                let start = b.text.len();
                b.text.push_str(&t);
                if style != HighlightStyle::default() {
                    b.spans.push((start..b.text.len(), style))
                }
            }
            _ => {}
        }
    }
    // A table still being streamed has no end event in some truncated inputs.
    if table.as_ref().is_some_and(|t| !t.rows.is_empty()) {
        b = Block {
            table: table.take(),
            ..Default::default()
        };
    }
    flush(&mut blocks, &mut b);
    blocks
}
fn prose(b: &Block, id: SharedString, live: bool) -> AnyElement {
    links::view(id, &b.text, b.spans.clone(), &b.links, live)
}
fn table_view(t: &Table, id: String, short: bool, live: bool) -> Stateful<Div> {
    let shares = t.shares();
    let last = t.rows.len().saturating_sub(1);
    let grid = col()
        .w_full()
        .min_w(px(shares.len() as f32 * 104.))
        .children(t.rows.iter().enumerate().map(|(y, cells)| {
            div()
                .flex()
                .w_full()
                .when(y < last, |d| d.border_b_1().border_color(rgba(0xffffff0e)))
                .when(y == 0, |d| {
                    d.bg(rgba(0xffffff07))
                        .text_color(rgb(look::SOFT))
                        .font_weight(FontWeight::MEDIUM)
                })
                .children(shares.iter().enumerate().map(|(x, share)| {
                    div()
                        .w(relative(*share))
                        .min_w_0()
                        .flex_shrink_0()
                        .px_3()
                        .py(px(if short { 6. } else { 8. }))
                        .map(|d| match t.align.get(x) {
                            Some(Alignment::Right) => d.text_right(),
                            Some(Alignment::Center) => d.text_center(),
                            _ => d,
                        })
                        .children(
                            cells
                                .get(x)
                                .map(|c| prose(c, format!("{id}-{y}-{x}").into(), live)),
                        )
                }))
        }));
    div()
        .id(SharedString::from(id))
        .w_full()
        .rounded(px(11.))
        .border_1()
        .border_color(rgba(0xffffff14))
        .bg(motion::glass(0x1a1a1b9c))
        .overflow_x_scroll()
        .text_size(px(13.5 * theme::scale()))
        .line_height(px((20. * theme::scale()).round()))
        .child(grid)
}
// The transcript is append-only. A streaming message replaces only its own entry.
#[derive(Default)]
pub struct Cache(std::cell::RefCell<std::collections::HashMap<usize, (usize, Vec<Block>)>>);
pub fn render(src: &str, index: usize, c: &Chat, short: bool, cx: &mut Context<Desk>) -> Div {
    let live = c.run.start.is_some() && index + 1 == c.log.len();
    let mut cache = c.markup.0.borrow_mut();
    if cache.len() >= 128 && !cache.contains_key(&index) {
        cache.retain(|i, _| i.abs_diff(index) < 64);
    }
    let entry = cache
        .entry(index)
        .or_insert_with(|| (src.len(), parse(src)));
    if entry.0 != src.len() {
        *entry = (src.len(), parse(src));
    }
    col().children(entry.1.iter().enumerate().map(|(i, b)| {
        let previous = i.checked_sub(1).map(|p| &entry.1[p]);
        // Compact height changes the rhythm, not the reading size. In a short
        // window keep the prompt in view for a typical answer with code.
        let (normal, compact) = match previous {
            None => (0., 0.),
            Some(_) if b.heading > 0 => (17., 12.),
            Some(p) if p.heading > 0 => (7., 5.),
            Some(p) if p.depth > 0 && b.depth > 0 => (3., 2.),
            _ => (10., 8.),
        };
        let spacing = if short { compact } else { normal };
        let scale = theme::scale();
        let leading = px((if short { 22. } else { 23. } * scale).round());
        if b.divider {
            return div().mt(px(spacing)).h(px(1.)).bg(rgba(0xffffff16));
        }
        let mut line = row()
            .items_start()
            .min_w_0()
            .mt(px(spacing))
            .when(b.quoted, |d| {
                d.border_l_2()
                    .border_color(rgb(0x48515a))
                    .pl_3()
                    .text_color(rgb(0xbabac1))
            })
            .when(b.depth > 0, |d| {
                d.ml(px(3. + 18. * (b.depth - 1).min(5) as f32))
            });
        if b.depth > 0 {
            let mut marker = row()
                .min_w(px(20.))
                .pr(px(6.))
                .h(leading)
                .flex_shrink_0()
                .justify_center();
            marker = match b.marker {
                Marker::Bullet => marker.child(div().size(px(4.)).rounded_full().bg(rgb(0xbdbdc3))),
                Marker::Number(n) => marker.child(label(format!("{n}.")).text_size(px(13.))),
                Marker::Task(done) => marker.child(
                    row()
                        .size(px(14.))
                        .rounded(px(4.))
                        .border_1()
                        .justify_center()
                        .border_color(rgb(if done { 0x69a4b9 } else { 0x64646a }))
                        .when(done, |d| {
                            d.bg(rgba(0x86defc1c)).child(ui::glyph("check", 11., ICE))
                        }),
                ),
                Marker::None => marker,
            };
            line = line.child(marker);
        }
        if let Some(t) = &b.table {
            let id = format!("table-{index}-{i}");
            return line.child(table_view(t, id, short, live).flex_1().min_w_0());
        }
        if b.lang.as_deref() == Some("question")
            && let Some(q) = pill::Question::body(&b.text)
        {
            // While it waits for an answer, the pill already shows it.
            if c.question().is_some_and(|(row, _)| row == index) {
                return div();
            }
            return line.child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .line_height(leading)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(q.title))
                    .children(q.options.into_iter().enumerate().map(|(n, o)| {
                        row()
                            .gap_2()
                            .items_start()
                            .child(label(format!("{}.", n + 1)).line_height(leading))
                            .child(div().min_w_0().flex_1().child(o))
                    })),
            );
        }
        let content = if let Some(lang) = &b.lang {
            let copied = c
                .copied
                .is_some_and(|(row, block, _)| row == index && block == Some(i));
            let source = b.text.clone();
            // Hide only the fence's last line break, never alter the clipboard.
            let display = source.strip_suffix('\n').unwrap_or(&source);
            let spans = b
                .spans
                .iter()
                .filter(|(r, _)| r.start < display.len())
                .map(|(r, style)| (r.start..r.end.min(display.len()), *style));
            let text = StyledText::new(display.to_owned()).with_highlights(spans);
            col()
                .rounded(px(11.))
                .border_1()
                .border_color(rgba(0xffffff12))
                .bg(motion::glass(0x1a1a1bdc))
                .overflow_hidden()
                .child(
                    row()
                        .justify_between()
                        .px_3()
                        .h(px(if short { 30. } else { 34. }))
                        .border_b_1()
                        .border_color(rgba(0xffffff0a))
                        .bg(rgba(0xffffff04))
                        .gap_2()
                        .child(icons::language(lang).small(15.))
                        .child(
                            label(if lang.is_empty() {
                                "Code".into()
                            } else {
                                lang.clone()
                            })
                            .truncate()
                            .min_w_0()
                            .flex_1(),
                        )
                        .child(
                            row()
                                .flex_shrink_0()
                                .gap_1()
                                .text_size(px(12.))
                                .text_color(rgb(DIM))
                                .group(lunicons::GROUP)
                                .child(if copied {
                                    motion::copied(13.).into_any_element()
                                } else {
                                    lunicons::control("copy", 13., DIM, false).into_any_element()
                                })
                                .child(if copied { "Copié" } else { "Copier" })
                                .when(copied, |d| d.text_color(rgb(ICE)))
                                .id(SharedString::from(format!("copy-{index}-{i}")))
                                .cursor_pointer()
                                .hover(|d| d.text_color(rgb(ICE)))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        source.clone(),
                                    ));
                                    s.chats[s.index].copied =
                                        Some((index, Some(i), std::time::Instant::now()));
                                    cx.notify()
                                })),
                        ),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("code-{index}-{i}")))
                        .min_w_0()
                        .w_full()
                        .overflow_x_scroll()
                        .whitespace_nowrap()
                        .px_3()
                        .py(px(if short { 8. } else { 12. }))
                        .font_family(sys::MONO)
                        .text_size(px(13. * scale))
                        .line_height(px((20. * scale).round()))
                        .child(text),
                )
        } else {
            div()
                .line_height(leading)
                .when(b.heading > 0, |d| {
                    let sz = match b.heading {
                        1 => 21.,
                        2 => 19.,
                        3 => 17.,
                        _ => 15.,
                    };
                    let sz = sz * scale;
                    d.text_size(px(sz))
                        .line_height(px((sz + 6.).round()))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .child(prose(b, format!("text-{index}-{i}").into(), live))
        };
        line.child(content.flex_1().min_w_0())
    }))
}
#[cfg(test)]
mod tests {
    use super::{highlight, parse};
    #[test]
    fn streaming() {
        let b = parse("## Étapes\n\n1. **Créer** `lib`\n\n```rust\nlet x = 1;");
        assert_eq!(b[0].heading, 2);
        assert_eq!(b[1].text, "Créer lib");
        assert_eq!(b[1].marker, super::Marker::Number(1));
        assert_eq!(b[1].spans.len(), 2);
        assert_eq!(b[2].lang.as_deref(), Some("rust"));
        assert_eq!(b[2].text, "let x = 1;");
    }
    #[test]
    fn code_cache_tracks_language_and_content() {
        super::HIGHLIGHTS.with(|cache| cache.borrow_mut().clear());
        let _ = highlight("rust", "let a = 1;");
        let _ = highlight("rust", "let a = 1;");
        super::HIGHLIGHTS.with(|cache| assert_eq!(cache.borrow().len(), 1));
        assert!(highlight("no-such-language", "let a = 1;").is_empty());
        let changed = highlight("rust", "let a = 22;");
        assert_eq!(changed.last().unwrap().0.end, 11);
        for n in 0..35 {
            let _ = highlight("rust", &format!("let a = {n};"));
        }
        super::HIGHLIGHTS.with(|cache| assert_eq!(cache.borrow().len(), 24));
    }
    #[test]
    fn markers_keep_utf8_spans_and_nesting_separate() {
        use super::Marker;
        let b = parse("3. **Été** et `taxe`\n   - [x] déjà vu\n   - [ ] à faire\n4. Suite\n\nFin");
        assert_eq!(b[0].marker, Marker::Number(3));
        assert_eq!(&b[0].text[b[0].spans[0].0.clone()], "Été");
        assert_eq!(&b[0].text[b[0].spans[1].0.clone()], "taxe");
        assert_eq!((b[1].depth, &b[1].marker), (2, &Marker::Task(true)));
        assert_eq!(b[2].marker, Marker::Task(false));
        assert_eq!((b[3].depth, &b[3].marker), (1, &Marker::Number(4)));
        assert_eq!(b[4].depth, 0);
    }
    #[test]
    fn quote_style_stops_at_boundary_and_code_keeps_its_newline() {
        let b = parse("> Un détail\n\n---\n\n## Bilan\n\n```rust\nlet x = 1;\n``` ");
        assert!(b[0].quoted && b[1].divider && !b[2].quoted);
        assert_eq!(b[2].heading, 2);
        assert_eq!(b[3].text, "let x = 1;\n");
    }
    #[test]
    fn tables_keep_cells_styles_and_alignment() {
        let b = parse(
            "Avant\n\n| Demande | État |\n|---|:-:|\n| **Réglé** `x` | [lien](https://a.fr) |\n| seul |\n\nAprès",
        );
        assert_eq!(b.len(), 3);
        let t = b[1].table.as_ref().unwrap();
        assert_eq!(t.rows.len(), 3);
        assert_eq!(t.rows[0][0].text, "Demande");
        assert_eq!(t.rows[1][0].text, "Réglé x");
        assert_eq!(t.rows[1][0].spans.len(), 2);
        assert_eq!(t.rows[1][1].links[0].url, "https://a.fr");
        assert_eq!(t.align[1], super::Alignment::Center);
        assert!((t.shares().iter().sum::<f32>() - 1.).abs() < 0.001);
        assert_eq!(b[2].text, "Après");
        // While the answer streams, a partial row must not hide the table.
        let live = parse("| A | B |\n|---|---|\n| 1 | en co");
        assert_eq!(live[0].table.as_ref().unwrap().rows.len(), 2);
    }
    #[test]
    fn only_web_links_are_clickable_and_spans_never_overlap() {
        let b =
            parse("[**gras** `code`](https://x.fr) puis [local](file:///etc/passwd) et ~~vieux~~");
        assert_eq!(b[0].links.len(), 1);
        for pair in b[0].spans.windows(2) {
            assert!(pair[0].0.end <= pair[1].0.start);
        }
    }
    #[test]
    fn plain_addresses_are_links_even_in_bold_or_with_underscores() {
        let b = parse(
            "**https://a.fr/b_c_d** puis `https://e.fr` et <https://f.fr>.\n\n```sh\ncurl https://g.fr\n```",
        );
        let urls: Vec<_> = b[0].links.iter().map(|l| l.url.as_str()).collect();
        assert_eq!(urls, ["https://a.fr/b_c_d", "https://e.fr", "https://f.fr"]);
        assert!(!b[0].text.contains("://") && b[0].text.ends_with("f.fr."));
        assert_eq!(b[1].text, "curl https://g.fr\n");
        for pair in b[0].spans.windows(2) {
            assert!(pair[0].0.end <= pair[1].0.start);
        }
    }
    #[test]
    fn unicode() {
        let src = "print('été')\n";
        let spans = highlight("python", src);
        assert_eq!(spans.last().unwrap().0.end, src.len());
    }
}
