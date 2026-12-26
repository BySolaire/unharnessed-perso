//! Tokens used by each account in the threads of the CLI, counted in its own
//! session files. Other apps on the same account do not appear here.
use super::*;
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
};

pub const PERIODS: [(&str, u64); 3] =
    [("24 h", 86_400), ("7 j", 7 * 86_400), ("30 j", 30 * 86_400)];
const FRESH: u64 = 30;
const HEAD: &[u8] = br#"{"type":"message","message":{"role":"assistant""#;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sum {
    pub threads: usize,
    pub tokens: u64,
    /// Read again from the cache of the provider, and part of `tokens`.
    pub cached: u64,
}
impl Sum {
    /// What the provider really had to read or write.
    pub fn fresh(&self) -> u64 {
        self.tokens - self.cached
    }
}
/// A thread, and what it used over the second period, without the cache.
#[derive(Clone, Debug, PartialEq)]
pub struct Top {
    pub session: String,
    pub file: PathBuf,
    pub folder: PathBuf,
    pub title: String,
    pub tokens: u64,
    /// Its folder is still there: it can be resumed.
    pub here: bool,
}
pub const DAYS: usize = 30;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    pub periods: [Sum; 3],
    /// Without the cache, today at the end.
    pub days: [u64; DAYS],
    pub top: Vec<Top>,
}
type Tallies = BTreeMap<&'static str, Tally>;
struct Row {
    at: u64,
    id: &'static str,
    tokens: u64,
    cached: u64,
}
/// A session file only grows: what was read once is not read again.
#[derive(Default)]
struct Seen {
    offset: u64,
    rows: Vec<Row>,
    session: String,
    folder: PathBuf,
    /// The start of the first message.
    title: String,
}
#[derive(Deserialize)]
struct Head {
    id: String,
    cwd: PathBuf,
}
#[derive(Deserialize)]
struct Line {
    timestamp: String,
    message: Message,
}
#[derive(Deserialize)]
struct Message {
    provider: String,
    usage: Usage,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Usage {
    total_tokens: u64,
    #[serde(default)]
    cache_read: u64,
}
static SEEN: Mutex<Option<HashMap<PathBuf, Seen>>> = Mutex::new(None);
static TALLIES: Mutex<Option<(u64, Tallies)>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

fn row(line: &[u8]) -> Option<Row> {
    if !line.starts_with(HEAD) {
        return None;
    }
    let line: Line = serde_json::from_slice(line).ok()?;
    let id = KNOWN.into_iter().find(|k| *k == line.message.provider)?;
    let usage = line.message.usage;
    (usage.total_tokens > 0).then_some(Row {
        at: pill::iso(&line.timestamp)?,
        id,
        tokens: usage.total_tokens,
        cached: usage.cache_read.min(usage.total_tokens),
    })
}
fn title(line: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(line).ok()?;
    let content = &v["message"]["content"];
    let parts = content.as_array().into_iter().flatten();
    let text = content
        .as_str()
        .or_else(|| parts.filter_map(|p| p["text"].as_str()).next())?;
    let words: Vec<_> = text.split_whitespace().take(24).collect();
    let text: String = words.join(" ").chars().take(96).collect();
    (!text.is_empty()).then_some(text)
}
impl Seen {
    fn note(&mut self, line: &[u8]) {
        if self.session.is_empty() && line.starts_with(br#"{"type":"session""#) {
            if let Ok(head) = serde_json::from_slice::<Head>(line) {
                (self.session, self.folder) = (head.id, head.cwd)
            }
        } else if self.title.is_empty()
            && line.starts_with(br#"{"type":"message","message":{"role":"user""#)
        {
            self.title = title(line).unwrap_or_default()
        }
        self.rows.extend(row(line))
    }
    fn follow(&mut self, path: &Path) -> std::io::Result<()> {
        let mut file = File::open(path)?;
        if file.metadata()?.len() < self.offset {
            *self = Self::default()
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut file = BufReader::new(file);
        let mut line = vec![];
        // The last line may still be being written: it is for the next time.
        while file.read_until(b'\n', &mut line)? > 0 && line.ends_with(b"\n") {
            self.offset += line.len() as u64;
            self.note(&line);
            line.clear();
        }
        Ok(())
    }
}
/// The same moment of each day, so that a change of clock skips none.
fn noon(now: u64, back: usize) -> Option<libc::tm> {
    let t = sys::local(now)?;
    let passed = (t.tm_hour * 3600 + t.tm_min * 60 + t.tm_sec) as u64;
    sys::local(now + 43_200 - passed - back as u64 * 86_400)
}
/// `24/12`, for a bar of the chart.
pub fn day(now: u64, back: usize) -> String {
    match back {
        0 => "Aujourd’hui".into(),
        1 => "Hier".into(),
        _ => noon(now, back).map_or(String::new(), |t| {
            format!("{:02}/{:02}", t.tm_mday, t.tm_mon + 1)
        }),
    }
}
fn add(all: &mut Tallies, path: &Path, seen: &Seen, days: &[(i32, i32)], now: u64) {
    for id in KNOWN {
        let since = |length: u64| {
            let recent = move |r: &&Row| r.id == id && r.at + length > now;
            seen.rows.iter().filter(recent)
        };
        if since(PERIODS[2].1).next().is_none() {
            continue;
        }
        let tally = all.entry(id).or_default();
        for (sum, (_, length)) in tally.periods.iter_mut().zip(PERIODS) {
            sum.threads += since(length).next().is_some() as usize;
            for r in since(length) {
                sum.tokens += r.tokens;
                sum.cached += r.cached;
            }
        }
        for r in since(PERIODS[2].1) {
            let day = sys::local(r.at).map(|t| (t.tm_year, t.tm_yday));
            if let Some(i) = days.iter().position(|d| Some(*d) == day) {
                tally.days[DAYS - 1 - i] += r.tokens - r.cached
            }
        }
        let tokens = since(PERIODS[1].1).map(|r| r.tokens - r.cached).sum();
        if tokens > 0 && !seen.session.is_empty() {
            tally.top.push(Top {
                session: seen.session.clone(),
                file: path.to_owned(),
                folder: seen.folder.clone(),
                title: seen.title.clone(),
                tokens,
                here: false,
            })
        }
    }
}
fn count(folder: &Path, seen: &mut HashMap<PathBuf, Seen>, now: u64) -> Tallies {
    let mut all = Tallies::new();
    let oldest = now.saturating_sub(PERIODS[2].1);
    let days = (0..DAYS).filter_map(|i| noon(now, i));
    let days: Vec<_> = days.map(|t| (t.tm_year, t.tm_yday)).collect();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let changed = entry.metadata().and_then(|m| m.modified()).ok();
        let changed = changed.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        if path.extension().is_none_or(|e| e != "jsonl")
            || changed.is_none_or(|t| t.as_secs() < oldest)
        {
            continue;
        }
        let file = seen.entry(path.clone()).or_default();
        if file.follow(&path).is_ok() {
            add(&mut all, &path, file, &days, now)
        }
    }
    for tally in all.values_mut() {
        tally.top.sort_by(|a, b| b.tokens.cmp(&a.tokens));
        tally.top.truncate(3);
        for t in &mut tally.top {
            t.here = t.folder.is_dir()
        }
    }
    all
}
/// `None` until the files have been read once.
pub fn of(id: &str) -> Option<Tally> {
    let known = TALLIES.lock().ok()?;
    let (_, all) = known.as_ref()?;
    Some(all.get(id).cloned().unwrap_or_default())
}
pub fn want() {
    let now = pill::now();
    let fresh = |s: &Option<(u64, Tallies)>| s.as_ref().is_some_and(|(t, _)| now < t + FRESH);
    if TALLIES.lock().is_ok_and(|s| fresh(&s)) || BUSY.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        if let Some(home) = sys::home()
            && let Ok(mut seen) = SEEN.lock()
        {
            let folder = home.join(".unharnessed").join("sessions");
            let all = count(&folder, seen.get_or_insert_default(), now);
            if let Ok(mut known) = TALLIES.lock() {
                *known = Some((now, all))
            }
            NEWS.store(true, Relaxed);
        }
        BUSY.store(false, Relaxed);
    });
}
/// `46,8 k`, `81,3 M`.
pub fn short(n: u64) -> String {
    let (value, unit) = match n {
        0..1_000 => return n.to_string(),
        1_000..999_950 => (n as f64 / 1e3, "k"),
        999_950..999_950_000 => (n as f64 / 1e6, "M"),
        _ => (n as f64 / 1e9, "Md"),
    };
    let value = format!("{value:.1}").replace('.', ",");
    format!("{} {unit}", value.strip_suffix(",0").unwrap_or(&value))
}
#[cfg(test)]
mod tests {
    use super::{DAYS, HashMap, Sum, count, day, short};
    use std::io::Write;
    const NOW: u64 = 1_798_200_000; // 2026-12-25T12:00:00Z
    fn line(day: &str, provider: &str, tokens: u64) -> String {
        format!(
            r#"{{"type":"message","message":{{"role":"assistant","provider":"{provider}","usage":{{"input":1,"totalTokens":{tokens},"cacheRead":10}}}},"timestamp":"2026-12-{day}T11:00:00.000Z"}}"#
        )
    }
    #[test]
    fn periods_accounts_and_growing_files() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("a.jsonl");
        let head = r#"{"type":"session","version":3,"id":"s1","cwd":"/projet"}"#;
        let user = r#"{"type":"message","message":{"role":"user","content":[{"type":"text","text":"Range  le\n\"role\":\"assistant\""}]}}"#;
        let text = [
            head.to_owned(),
            user.to_owned(),
            line("25", "anthropic", 100),
            line("20", "anthropic", 50),
            line("20", "xai", 0),
            line("20", "maison", 70),
        ];
        std::fs::write(&path, text.join("\n") + "\n").unwrap();
        std::fs::write(d.path().join("b.jsonl"), line("01", "anthropic", 17) + "\n").unwrap();
        std::fs::write(d.path().join("c.txt"), line("25", "anthropic", 9) + "\n").unwrap();
        let mut seen = HashMap::new();
        let sum = |threads, tokens, cached| Sum {
            threads,
            tokens,
            cached,
        };
        let all = count(d.path(), &mut seen, NOW);
        assert_eq!(all.len(), 1);
        let one = &all["anthropic"];
        assert_eq!(
            one.periods,
            [sum(1, 100, 10), sum(1, 150, 20), sum(2, 167, 30)]
        );
        let bars: Vec<_> = one.days.into_iter().filter(|n| *n > 0).collect();
        assert_eq!(bars, [7, 40, 90]);
        // Only threads of the last seven days, and only those that can be opened.
        assert_eq!(one.top.len(), 1);
        let top = &one.top[0];
        assert_eq!((top.session.as_str(), top.tokens), ("s1", 130));
        assert_eq!(top.title, r#"Range le "role":"assistant""#);
        assert!(!top.here);
        // A line still being written waits for its end, and nothing counts twice.
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        let next = line("25", "anthropic", 1000);
        file.write_all(&next.as_bytes()[..60]).unwrap();
        assert_eq!(count(d.path(), &mut seen, NOW), all);
        file.write_all(&next.as_bytes()[60..]).unwrap();
        file.write_all(b"\n").unwrap();
        let all = count(d.path(), &mut seen, NOW);
        assert_eq!(all["anthropic"].periods[0], sum(1, 1100, 20));
    }
    #[test]
    fn days_are_named_from_today() {
        assert_eq!(day(NOW, 0), "Aujourd’hui");
        assert_eq!(day(NOW, 1), "Hier");
        let names: std::collections::HashSet<_> = (0..DAYS).map(|i| day(NOW, i)).collect();
        assert_eq!(names.len(), DAYS);
    }
    #[test]
    fn short_numbers() {
        for (n, text) in [
            (0, "0"),
            (999, "999"),
            (46_800, "46,8 k"),
            (999_960, "1 M"),
            (81_341_879, "81,3 M"),
            (1_200_000_000, "1,2 Md"),
        ] {
            assert_eq!(short(n), text)
        }
    }
}
