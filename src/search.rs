//! Workspace search. No project crawl, persistent index, tool output or agent calls.
use crate::sys::Careful;
use serde_json::Value;
use std::{
    fs::OpenOptions,
    io::{BufRead, BufReader, Read},
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use unicode_segmentation::UnicodeSegmentation;

pub const LIMIT: usize = 60;
/// Raw bytes walked on disk per query, tool results included.
const SCAN_BYTES: u64 = 1024 * 1024 * 1024;
/// Bytes decoded as JSON per query. Tool results are skipped before decoding.
const PARSE_BYTES: usize = 128 * 1024 * 1024;
/// One record. A prompt with pasted images is far larger than its text.
const RECORD_BYTES: usize = 32 * 1024 * 1024;
const LINE_BYTES: usize = 1024 * 1024;
// The CLI writes the role first. Any other layout takes the slow, decoded path.
const TOOL_RESULT: &[u8] = br#"{"type":"message","message":{"role":"toolResult""#;
const MAX_ROWS: usize = 50_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Author {
    Me,
    Agent,
}
impl Author {
    fn visible(role: &str) -> Option<Self> {
        match role {
            "Vous" => Some(Self::Me),
            "Unharnessed" => Some(Self::Agent),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Me => "Vous",
            Self::Agent => "Unharnessed",
        }
    }
}

pub struct Saved {
    pub path: PathBuf,
    pub id: String,
    pub project: PathBuf,
}
struct Line {
    author: Author,
    text: String,
    live_index: Option<usize>,
}
#[derive(Default)]
pub struct Source {
    pub index: usize,
    pub title: String,
    pub project: String,
    pub pinned: bool,
    pub saved: Option<Saved>,
    pub needs_file: bool,
    lines: Vec<Line>,
}
impl Source {
    pub fn new(index: usize, title: String, project: String, pinned: bool) -> Self {
        Self {
            index,
            title,
            project,
            pinned,
            ..Self::default()
        }
    }
}

// Snapshot only displayed exchanges after debounce; never copy drafts, events or tools.
#[derive(Default)]
pub struct Batch {
    pub sources: Vec<Source>,
    bytes: usize,
    rows: usize,
    partial: bool,
}
impl Batch {
    pub fn push(&mut self, mut src: Source, log: &[(&str, String)]) {
        for (i, (role, text)) in log.iter().enumerate().rev() {
            if self.rows >= MAX_ROWS || self.bytes >= 16 * 1024 * 1024 {
                self.partial = true;
                break;
            }
            self.rows += 1;
            let Some(author) = Author::visible(role) else {
                continue;
            };
            if text.len() > LINE_BYTES || self.bytes + text.len() > 16 * 1024 * 1024 {
                self.partial = true;
                continue;
            }
            self.bytes += text.len();
            src.lines.push(Line {
                author,
                text: text.clone(),
                live_index: Some(i),
            });
        }
        self.sources.push(src);
    }
}

#[derive(Clone, Debug)]
pub struct Passage {
    pub author: Author,
    pub text: String,
    pub spans: Vec<Range<usize>>,
    pub live_index: Option<usize>,
    needle: String,
}
impl Passage {
    // ACP replay may group chunks and tools differently from the saved JSONL.
    pub fn locate(&self, log: &[(&str, String)]) -> Option<usize> {
        if let Some(i) = self.live_index
            && log.get(i).is_some_and(|(r, t)| {
                Author::visible(r) == Some(self.author) && t.contains(&self.needle)
            })
        {
            return Some(i);
        }
        log.iter()
            .rposition(|(r, t)| Author::visible(r) == Some(self.author) && t.contains(&self.needle))
    }
}
#[derive(Debug)]
pub struct Found {
    pub index: usize,
    pub passage: Option<Passage>,
}
#[derive(Default)]
pub struct Results {
    pub rows: Vec<Found>,
    pub partial: bool,
    pub more: bool,
}

// Use the very same accent folding as the command palette. Only snippets need
// the reverse map from normalized bytes to original UTF-8 graphemes.
fn folded(c: char) -> impl Iterator<Item = char> {
    c.to_lowercase()
        .filter(|c| !matches!(c, '\u{300}'..='\u{36f}'))
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
            'ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ÿ' => 'y',
            '’' => '\'',
            _ => c,
        })
}
pub fn fold(text: &str) -> String {
    text.chars().flat_map(folded).collect()
}

// Keep the anchor in the raw transcript. Decode Markdown only for display and
// only on a short excerpt, never on a whole transcript or the UI thread.
fn display_excerpt(original: &str, author: Author, terms: &[&str]) -> String {
    let compact = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let raw = compact(original);
    if author == Author::Me || !original.contains(['*', '`', '[', '_', '#', '>']) {
        return raw;
    }
    use pulldown_cmark::{Event, Parser};
    let mut rendered = String::new();
    for event in Parser::new(original) {
        match event {
            Event::Text(text) | Event::Code(text) | Event::InlineHtml(text) | Event::Html(text) => {
                rendered.push_str(&text)
            }
            Event::SoftBreak
            | Event::HardBreak
            | Event::End(
                pulldown_cmark::TagEnd::Paragraph
                | pulldown_cmark::TagEnd::Heading(_)
                | pulldown_cmark::TagEnd::Item
                | pulldown_cmark::TagEnd::CodeBlock,
            ) => rendered.push(' '),
            _ => {}
        }
    }
    let plain = compact(&rendered);
    let before = fold(&raw);
    let after = fold(&plain);
    // Never hide a literal code token or a URL that was itself the match.
    if plain.is_empty()
        || terms
            .iter()
            .any(|t| before.contains(t) && !after.contains(t))
    {
        raw
    } else {
        plain
    }
}

fn snippet(line: &Line, at: usize, terms: &[&str]) -> Passage {
    let mut consumed = 0;
    let mut start = 0;
    for (i, c) in line.text.char_indices() {
        consumed += folded(c).map(char::len_utf8).sum::<usize>();
        if consumed > at {
            start = i;
            break;
        }
    }
    // Prefer a whole leading word, without losing the match to a long identifier.
    let mut first = 0;
    if let Some((cut, _)) = line.text[..start].grapheme_indices(true).rev().nth(26) {
        first = line.text[cut..start]
            .find(char::is_whitespace)
            .map_or(cut, |k| cut + k);
    }
    let mut end = line.text[first..]
        .grapheme_indices(true)
        .nth(94)
        .map_or(line.text.len(), |(i, _)| i + first);
    if end < line.text.len()
        && let Some(boundary) = line.text[first..end].rfind(char::is_whitespace)
        && first + boundary > start
        && end - (first + boundary) < 16
        && first + boundary > start + 32
    {
        end = first + boundary;
    }
    // A single Unicode grapheme may contain thousands of combining marks.
    // Never allocate an unbounded offset map or render it as a menu label.
    if end - first > 4096 {
        first = line.text.ceil_char_boundary(start.saturating_sub(96));
        end = line
            .text
            .floor_char_boundary((start + 384).min(line.text.len()));
    }
    let original = line.text[first..end].trim();
    let mut text = display_excerpt(original, line.author, terms);
    if first > 0 {
        text.insert_str(0, "… ");
    }
    if end < line.text.len() {
        text.push('…');
    }
    let mut index = Vec::new();
    let mut flat = String::new();
    for (i, g) in text.grapheme_indices(true) {
        flat.extend(g.chars().flat_map(folded));
        index.resize(flat.len(), i..i + g.len());
    }
    let mut ranges = Vec::new();
    for t in terms {
        for (i, word) in flat.match_indices(t) {
            ranges.push(index[i].start..index[i + word.len() - 1].end);
        }
    }
    ranges.sort_by_key(|r| r.start);
    let mut spans: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        if let Some(last) = spans.last_mut()
            && (last.end >= range.start || &text[last.end..range.start] == " ")
        {
            last.end = last.end.max(range.end);
        } else {
            spans.push(range);
        }
    }
    Passage {
        author: line.author,
        text,
        spans,
        live_index: line.live_index,
        needle: original.to_owned(),
    }
}

fn visible_content(msg: &Value) -> Option<(Author, String)> {
    let role = match msg["role"].as_str()? {
        "user" => Author::Me,
        "assistant" => Author::Agent,
        _ => return None,
    };
    let text = match &msg["content"] {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|v| v["type"] == "text")
            .filter_map(|v| v["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    (!text.trim().is_empty()).then_some((role, text))
}

struct Budget {
    scan: u64,
    parse: usize,
}
impl Default for Budget {
    fn default() -> Self {
        Self {
            scan: SCAN_BYTES,
            parse: PARSE_BYTES,
        }
    }
}

// A path in the workspace is not, on its own, proof of session identity.
// Read only regular JSONL files with an exact id + project match. Skip invalid
// records and limit all allocation before parsing a possibly oversized line.
// Tool output is never searched, so skipping it does not make a result partial.
fn saved_lines(
    saved: &Saved,
    budget: &mut Budget,
    cancel: &AtomicBool,
    partial: &mut bool,
) -> Option<Vec<Line>> {
    if budget.scan == 0
        || saved.id.is_empty()
        || !saved.path.is_absolute()
        || saved.path.extension()? != "jsonl"
        || !saved.project.is_absolute()
    {
        return None;
    }
    let file = OpenOptions::new()
        .read(true)
        .no_follow()
        .open(&saved.path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > budget.scan {
        return None;
    }
    budget.scan -= meta.len();
    let mut reader = BufReader::with_capacity(256 * 1024, file.take(meta.len()));
    let mut buf = Vec::new();
    let mut rows = Vec::new();
    for number in 0..MAX_ROWS {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        buf.clear();
        let n = reader
            .by_ref()
            .take(TOOL_RESULT.len() as u64)
            .read_until(b'\n', &mut buf)
            .ok()?;
        if n == 0 {
            return (number > 0).then_some(rows);
        }
        if number > 0 && buf == TOOL_RESULT {
            reader.skip_until(b'\n').ok()?;
            continue;
        }
        let cap = if number == 0 {
            LINE_BYTES
        } else {
            RECORD_BYTES
        };
        if !buf.ends_with(b"\n") {
            reader
                .by_ref()
                .take((cap + 1 - n) as u64)
                .read_until(b'\n', &mut buf)
                .ok()?;
        }
        if buf.len() > cap {
            if number == 0 {
                return None;
            }
            *partial = true;
            if !buf.ends_with(b"\n") {
                reader.skip_until(b'\n').ok()?;
            }
            continue;
        }
        let Some(left) = budget.parse.checked_sub(buf.len()) else {
            *partial = true;
            return Some(rows);
        };
        budget.parse = left;
        let Ok(v) = serde_json::from_slice::<Value>(&buf) else {
            if number == 0 {
                return None;
            }
            *partial = true;
            continue;
        };
        if number == 0 {
            if v["type"] != "session"
                || v["id"] != saved.id
                || Path::new(v["cwd"].as_str()?) != saved.project
            {
                return None;
            }
            continue;
        }
        if v["type"] == "session" {
            return None;
        }
        if v["type"] == "message"
            && let Some((author, text)) = visible_content(&v["message"])
        {
            if text.len() > LINE_BYTES {
                *partial = true;
                continue;
            }
            rows.push(Line {
                author,
                text,
                live_index: None,
            });
        }
    }
    *partial = true;
    Some(rows)
}

/// The messages of a saved session, as `Vous` or `Unharnessed`.
pub fn talk(saved: &Saved) -> Vec<(String, String)> {
    let never = AtomicBool::new(false);
    saved_lines(saved, &mut Budget::default(), &never, &mut false)
        .unwrap_or_default()
        .into_iter()
        .map(|l| (l.author.label().to_owned(), l.text))
        .collect()
}
pub fn run(batch: Batch, query: &str, cancel: &AtomicBool) -> Results {
    let mut result = Results {
        partial: batch.partial,
        ..Results::default()
    };
    if query.trim().len() > 512 {
        return result;
    }
    let phrase = fold(query.trim());
    let terms = phrase.split_whitespace().collect::<Vec<_>>();
    if terms.is_empty() || terms.len() > 24 || phrase.len() > 512 {
        return result;
    }
    let mut budget = Budget::default();
    let mut matches = Vec::new();
    for mut src in batch.sources {
        if cancel.load(Ordering::Relaxed) {
            return Results::default();
        }
        let title = fold(&src.title);
        let project = fold(&src.project);
        let missing: Vec<_> = terms
            .iter()
            .copied()
            .filter(|t| !title.contains(t) && !project.contains(t))
            .collect();
        let mut rank = if title == phrase {
            0
        } else if title.starts_with(&phrase) {
            1
        } else if missing.is_empty() {
            2
        } else {
            9
        };
        let mut passage = None;
        // Automatic titles often repeat the first message. Keep the high title
        // rank but still locate the matching exchange. Pure project queries do
        // not need to touch session files.
        let title_match = missing.is_empty();
        if !title_match || terms.iter().any(|term| !project.contains(term)) {
            if let Some(ref saved) = src.saved {
                match saved_lines(saved, &mut budget, cancel, &mut result.partial) {
                    Some(mut lines) => {
                        lines.reverse();
                        src.lines = lines;
                    }
                    None => result.partial = true,
                }
            } else if src.needs_file {
                result.partial = true;
            }
            let needed = if title_match { &terms } else { &missing };
            let mut best_passage = 9;
            for line in &src.lines {
                if cancel.load(Ordering::Relaxed) {
                    return Results::default();
                }
                let txt = fold(&line.text);
                if !needed.iter().all(|t| txt.contains(t)) {
                    continue;
                }
                let (priority, at) = if let Some(at) = txt.find(&phrase) {
                    (3, at)
                } else {
                    let at = needed.iter().filter_map(|t| txt.find(t)).min().unwrap_or(0);
                    (
                        if terms.iter().all(|t| txt.contains(t)) {
                            4
                        } else {
                            5
                        },
                        at,
                    )
                };
                if priority < best_passage {
                    best_passage = priority;
                    rank = rank.min(priority);
                    passage = Some(snippet(line, at, &terms));
                }
                if priority == 3 {
                    break;
                }
            }
        }
        if rank < 9 {
            matches.push((
                (rank, !src.pinned),
                Found {
                    index: src.index,
                    passage,
                },
            ));
        }
    }
    matches.sort_by_key(|(score, _)| *score);
    result.more = matches.len() > LIMIT;
    result.rows = matches
        .into_iter()
        .take(LIMIT)
        .map(|(_, hit)| hit)
        .collect();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    fn source(i: usize, title: &str) -> Source {
        Source::new(i, title.into(), "Halo".into(), false)
    }
    fn one(src: Source, log: &[(&str, String)], q: &str) -> Results {
        let mut batch = Batch::default();
        batch.push(src, log);
        run(batch, q, &AtomicBool::new(false))
    }
    fn session(lines: &str) -> (tempfile::TempDir, Saved) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("exemple.jsonl");
        let project = dir.path().join("Halo");
        let header = json!({"type":"session","id":"demo","cwd":project});
        fs::write(&path, format!("{header}\n{lines}")).unwrap();
        (
            dir,
            Saved {
                path,
                id: "demo".into(),
                project,
            },
        )
    }
    fn saved(s: Saved, q: &str) -> Results {
        let mut src = source(0, "Navigation");
        src.saved = Some(s);
        one(src, &[], q)
    }
    #[test]
    fn accents_apostrophes_and_combining_marks_preserve_display_spans() {
        let log = [(
            "Vous",
            "🧑🏽‍💻 L’écran affiche une E\u{301}TAPE réglée. 🎨".into(),
        )];
        let r = one(source(0, "Projet"), &log, "l'ecran etape reglee");
        let p = r.rows[0].passage.as_ref().unwrap();
        assert_eq!(p.text, log[0].1);
        assert_eq!(
            p.spans
                .iter()
                .map(|s| &p.text[s.clone()])
                .collect::<Vec<_>>(),
            ["L’écran", "E\u{301}TAPE réglée"]
        );
        assert_eq!(p.locate(&log), Some(0));
    }
    #[test]
    fn snippets_avoid_broken_words_and_keep_markdown_out_of_labels() {
        let raw = format!(
            "{}pour garder le **bleu glacier** sur les graphiques, utilise `accent` dans `theme.ts`. {}",
            "Autre texte. ".repeat(12),
            "Encore un mot. ".repeat(12)
        );
        let log = [("Unharnessed", raw)];
        let r = one(source(3, "Thème"), &log, "glacier graphiques");
        let p = r.rows[0].passage.as_ref().unwrap();
        assert!(p.text.starts_with("… ") && p.text.ends_with('…'));
        assert!(p.text.contains("garder le bleu glacier sur les graphiques"));
        assert!(!p.text.contains(['*', '`']));
        assert_eq!(p.locate(&log), Some(0));
        assert_eq!(
            p.locate(&[("Unharnessed", "Pas le bon passage".into())]),
            None
        );
        assert_eq!(
            display_excerpt("[site](https://local.test)", Author::Agent, &["local.test"]),
            "[site](https://local.test)"
        );
    }
    #[test]
    fn overlapping_matches_merge_and_never_split_a_grapheme() {
        let log = [("Vous", format!("{}👩‍💻 Livraison", "é".repeat(130)))];
        let r = one(source(0, "X"), &log, "💻 liv livraison");
        let p = r.rows[0].passage.as_ref().unwrap();
        assert_eq!(p.spans.len(), 1);
        assert_eq!(&p.text[p.spans[0].clone()], "👩‍💻 Livraison");
    }
    #[test]
    fn title_repeated_from_first_prompt_still_links_to_message() {
        let log = [("Vous", "Comment régler la livraison ?".to_owned())];
        let r = one(source(2, &log[0].1), &log, "regler");
        assert_eq!(r.rows[0].passage.as_ref().unwrap().live_index, Some(0));
        assert!(
            one(source(2, "Livraison"), &log, "halo").rows[0]
                .passage
                .is_none()
        );
    }
    #[test]
    fn filter_by_project_and_message_excludes_tools_thoughts_and_unrelated_turns() {
        let log = [
            ("Activité", "masque".into()),
            ("Réflexion", "masque".into()),
            ("Cellule", "masque".into()),
            ("Erreur", "masque".into()),
            ("Vous", "carte".into()),
            ("Unharnessed", "Remise spéciale".into()),
        ];
        let r = one(source(0, "Tarifs"), &log, "halo tarifs remise");
        assert_eq!(r.rows[0].passage.as_ref().unwrap().author, Author::Agent);
        for q in ["masque", "carte remise", "autre remise"] {
            assert!(one(source(0, "Tarifs"), &log, q).rows.is_empty());
        }
    }
    #[test]
    fn exact_title_beats_pinned_prefix_then_pins_break_ties() {
        let mut b = Batch::default();
        for (i, title, pinned) in [
            (0, "Carte", false),
            (1, "Carte de paiement", false),
            (2, "Carte bancaire", true),
            (3, "Autre", true),
        ] {
            let mut s = source(i, title);
            s.pinned = pinned;
            b.push(s, &[("Vous", "carte".into())]);
        }
        let r = run(b, "CARTE", &AtomicBool::new(false));
        assert_eq!(
            r.rows.iter().map(|r| r.index).collect::<Vec<_>>(),
            [0, 2, 1, 3]
        );
    }
    #[test]
    fn prefers_most_recent_exact_passage_in_the_same_thread() {
        let log = [
            ("Vous", "bleu glacier".into()),
            ("Unharnessed", "le bleu glacier".into()),
            ("Vous", "glacier bleu".into()),
        ];
        let r = one(source(1, "Teinte"), &log, "bleu glacier");
        assert_eq!(r.rows.len(), 1);
        assert_eq!(r.rows[0].passage.as_ref().unwrap().live_index, Some(1));
    }
    #[test]
    fn local_jsonl_respects_roles_and_can_locate_after_replay() {
        let msgs = [
            json!({"role":"user","content":"Un exemple"}),
            json!({"role":"toolResult","content":"confidentiel"}),
            json!({"role":"assistant","content":[{"type":"thinking","text":"confidentiel"},{"type":"toolCall","text":"confidentiel"},{"type":"text","text":"Bleu glacier"}]}),
        ];
        let data = msgs
            .into_iter()
            .map(|m| json!({"type":"message","message":m}).to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let (_d, s) = session(&data);
        let original = fs::read(&s.path).unwrap();
        let say = |who: &str, text: &str| (who.to_owned(), text.to_owned());
        assert_eq!(
            super::talk(&s),
            [
                say("Vous", "Un exemple"),
                say("Unharnessed", "Bleu glacier")
            ]
        );
        let r = saved(s, "bleu glacier");
        let p = r.rows[0].passage.as_ref().unwrap();
        assert!(!r.partial && p.live_index.is_none());
        assert_eq!(
            p.locate(&[
                ("Vous", "Bleu glacier".into()),
                ("Activité", "Lecture".into()),
                ("Unharnessed", "Bleu glacier".into())
            ]),
            Some(2)
        );
        let (_d2, s2) = session(&data);
        assert!(saved(s2, "confidentiel").rows.is_empty());
        assert_eq!(fs::read(_d.path().join("exemple.jsonl")).unwrap(), original);
    }
    const MESSAGE: &str = r#"{"type":"message","message":{"role":"user","content":"passage"}}"#;
    #[test]
    fn mismatched_identity_project_symlink_directory_missing_and_mixed_session_are_rejected() {
        for mode in 0..7 {
            let (d, mut s) = session(MESSAGE);
            match mode {
                0 => s.id = "inconnu".into(),
                1 => s.project.push("Ailleurs"),
                #[cfg(unix)]
                2 => {
                    let link = d.path().join("alias.jsonl");
                    symlink(&s.path, &link).unwrap();
                    s.path = link;
                }
                3 => {
                    s.path = d.path().join("sous-dossier.jsonl");
                    fs::create_dir(&s.path).unwrap();
                }
                #[cfg(windows)]
                2 => continue,
                4 => fs::remove_file(&s.path).unwrap(),
                5 => s.path = "non-absolu.jsonl".into(),
                _ => {
                    let mut data = fs::read_to_string(&s.path).unwrap();
                    data.push_str("\n{\"type\":\"session\"}\n");
                    fs::write(&s.path, data).unwrap();
                }
            }
            let r = saved(s, "passage");
            assert!(r.partial && r.rows.is_empty(), "{mode}");
        }
    }
    #[test]
    fn file_budget_cancellation_and_sparse_oversize_file() {
        let (_d, s) = session(MESSAGE);
        let mut budget = Budget {
            scan: 8,
            ..Budget::default()
        };
        let mut partial = false;
        assert!(saved_lines(&s, &mut budget, &AtomicBool::new(false), &mut partial).is_none());
        assert_eq!(budget.scan, 8);
        budget = Budget::default();
        assert!(saved_lines(&s, &mut budget, &AtomicBool::new(true), &mut partial).is_none());
        OpenOptions::new()
            .write(true)
            .open(&s.path)
            .unwrap()
            .set_len(SCAN_BYTES + 1)
            .unwrap();
        let r = saved(s, "passage");
        assert!(r.rows.is_empty() && r.partial);
    }
    #[test]
    fn large_session_stays_searchable_and_tool_output_is_not_partial() {
        let tool = |text: String| {
            format!(
                r#"{{"type":"message","message":{{"role":"toolResult","content":[{{"type":"text","text":"{text}"}}]}}}}"#
            )
        };
        let image = json!({"type":"message","message":{"role":"user","content":[
            {"type":"text","text":"capture glacier"},
            {"type":"image","data":"A".repeat(2 * LINE_BYTES)},
        ]}});
        // 21 MiB of tool output, beyond the former 12 MiB per-file limit.
        let bulk = vec![tool("confidentiel".repeat(LINE_BYTES / 4)); 7].join("\n");
        let (_d, s) = session(&format!("{MESSAGE}\n{bulk}\n{image}\n{MESSAGE}"));
        let copy = || Saved {
            path: s.path.clone(),
            id: s.id.clone(),
            project: s.project.clone(),
        };
        for query in ["passage", "capture glacier"] {
            let r = saved(copy(), query);
            assert!(r.rows.len() == 1 && !r.partial, "{query}");
        }
        assert!(saved(copy(), "confidentiel").rows.is_empty());
        // Out of decoding budget: keep what was read and say so.
        let mut budget = Budget {
            parse: 1024,
            ..Budget::default()
        };
        let mut partial = false;
        let rows = saved_lines(&s, &mut budget, &AtomicBool::new(false), &mut partial).unwrap();
        assert!(partial && rows.len() == 1);
    }
    #[test]
    fn oversized_and_malformed_lines_do_not_hide_a_valid_exchange() {
        let (_d, s) = session(&format!(
            "{}\n{{malformed\n{MESSAGE}",
            "x".repeat(LINE_BYTES + 16)
        ));
        let r = saved(s, "passage");
        assert!(r.partial);
        assert_eq!(r.rows.len(), 1);
        let r = one(
            source(8, "A"),
            &[
                ("Vous", "x".repeat(LINE_BYTES + 1)),
                ("Vous", "trouvé".into()),
            ],
            "trouve",
        );
        assert!(r.partial);
        assert_eq!(r.rows[0].passage.as_ref().unwrap().live_index, Some(1));
    }
    #[test]
    fn huge_combining_cluster_does_not_expand_a_menu_label() {
        let log = [("Vous", format!("a{} texte utile", "\u{301}".repeat(15_000)))];
        let r = one(source(2, "X"), &log, "utile");
        let p = r.rows[0].passage.as_ref().unwrap();
        assert!(p.text.len() < 1024 && p.text.contains("utile"));
        assert_eq!(p.locate(&log), Some(0));
    }
    #[test]
    fn unavailable_transcript_is_partial_but_title_remains_available() {
        let mut src = source(7, "Couleurs du profil");
        src.needs_file = true;
        let r = one(src, &[], "profil");
        assert!(r.partial && r.rows[0].passage.is_none());
        let mut src = source(7, "Couleurs du profil");
        src.needs_file = true;
        let r = one(src, &[], "introuvable");
        assert!(r.partial && r.rows.is_empty());
    }
    #[test]
    fn bounds_empty_long_cancelled_and_truncated_searches() {
        for query in ["   ".into(), "mot ".repeat(25), "X".repeat(513)] {
            assert!(one(source(0, &query), &[], &query).rows.is_empty());
        }
        let mut b = Batch::default();
        b.push(source(0, "Titre"), &[]);
        assert!(run(b, "titre", &AtomicBool::new(true)).rows.is_empty());
        let mut b = Batch::default();
        for i in 0..LIMIT + 23 {
            b.push(source(i, "Bleu"), &[]);
        }
        let r = run(b, "bleu", &AtomicBool::new(false));
        assert_eq!(r.rows.len(), LIMIT);
        assert!(r.more && !r.partial);
    }
}
