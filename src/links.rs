//! Web addresses: found in plain text, shown in the accent colour with the logo
//! of their site. `https://` gives its place to the logo; what is copied, sent
//! or opened is always the full address.
use super::*;
#[cfg(target_os = "macos")]
use std::process::Command;
use std::{
    collections::HashMap,
    io::Read,
    ops::Range,
    process::Stdio,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Sender, channel},
    },
};

/// Where a logo is drawn. These letters are never visible: they are as long in
/// bytes as the scheme they replace, so that offsets in a draft stay true, and
/// they count as letters, so that a line never breaks after the logo.
const PAD: &str = "ŧŧŧŧ";
const PAD_HTTP: &str = "ŧŧŧl";
const SIDE: f32 = 14.;

fn scheme(url: &str) -> usize {
    ["https://", "http://"]
        .iter()
        .find(|s| url.starts_with(**s))
        .map_or(0, |s| s.len())
}
fn pad(scheme: usize) -> &'static str {
    if scheme == 7 { PAD_HTTP } else { PAD }
}
pub fn web(url: &str) -> bool {
    scheme(url) > 0
}
/// Addresses written in a text, without the punctuation of the sentence.
pub fn find(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = vec![];
    for (at, _) in text.match_indices("http") {
        let skip = scheme(&text[at..]);
        let glued = text[..at].chars().next_back();
        if skip == 0
            || glued.is_some_and(char::is_alphanumeric)
            || out.last().is_some_and(|r| r.end > at)
        {
            continue;
        }
        let rest = &text[at + skip..];
        let stop = |c: char| c.is_whitespace() || c.is_control() || "<>\"`«»“”|\\^{}".contains(c);
        let mut url = &rest[..rest.find(stop).unwrap_or(rest.len())];
        while let Some(c) = url.chars().next_back() {
            let open = |a: char, b: char| url.matches(a).count() < url.matches(b).count();
            let loose = match c {
                ')' => open('(', ')'),
                ']' => open('[', ']'),
                _ => ".,;:!?'’*_…".contains(c),
            };
            if !loose {
                break;
            }
            url = &url[..url.len() - c.len_utf8()];
        }
        if url.starts_with(|c: char| c.is_ascii_alphanumeric()) {
            out.push(at..at + skip + url.len())
        }
    }
    out
}
/// The site that really answers: `https://github.com@evil.fr` is `evil.fr`.
fn host(url: &str) -> Option<String> {
    let rest = &url[scheme(url)..];
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let name = rest[..end].rsplit('@').next()?.split(':').next()?;
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    let safe = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-');
    (!name.is_empty() && name.len() < 120 && !name.starts_with('.') && name.chars().all(safe))
        .then_some(name)
}
/// Whether the name of the site is complete, while a text is still written.
fn settled(text: &str, range: &Range<usize>) -> bool {
    let url = &text[range.clone()];
    url[scheme(url)..].contains('/')
        || text[range.end..].starts_with(|c: char| !matches!(c, '.' | '-' | ':'))
}

// ---- Logos
#[derive(Clone)]
enum Site {
    Waiting,
    Found(PathBuf),
    Missing,
}
static SITES: LazyLock<Mutex<HashMap<String, Site>>> = LazyLock::new(Default::default);
static NEWS: AtomicBool = AtomicBool::new(false);
/// A logo has just arrived: the text around it can be drawn again.
pub fn arrived() -> bool {
    NEWS.swap(false, Relaxed)
}
fn folder() -> Option<PathBuf> {
    Some(workspace::directory()?.join("sites"))
}
/// Logos are read again after a month.
pub fn prune() {
    let files = folder().and_then(|d| std::fs::read_dir(d).ok());
    for f in files.into_iter().flatten().flatten() {
        let age = f.metadata().and_then(|m| m.modified());
        if age.is_ok_and(|t| {
            t.elapsed()
                .is_ok_and(|a| a > Duration::from_secs(30 * 86_400))
        }) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}
/// Machines of a private network are never contacted.
fn public(host: &str) -> bool {
    let Some((_, last)) = host.rsplit_once('.') else {
        return false;
    };
    const PRIVATE: [&str; 11] = [
        "local",
        "localhost",
        "internal",
        "intranet",
        "lan",
        "home",
        "corp",
        "test",
        "invalid",
        "example",
        "arpa",
    ];
    last.len() > 1 && last.chars().any(|c| c.is_ascii_alphabetic()) && !PRIVATE.contains(&last)
}
fn site(host: &str, ask: bool) -> Site {
    static QUEUE: LazyLock<Mutex<Sender<String>>> = LazyLock::new(|| {
        let (tx, rx) = channel::<String>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..3 {
            let rx = rx.clone();
            std::thread::spawn(move || {
                loop {
                    let next = rx.lock().ok().and_then(|r| r.recv().ok());
                    let Some(host) = next else { return };
                    let found = fetch(&host).map_or(Site::Missing, Site::Found);
                    if let Ok(mut sites) = SITES.lock() {
                        sites.insert(host, found);
                    }
                    NEWS.store(true, Relaxed);
                }
            });
        }
        Mutex::new(tx)
    });
    let Ok(mut sites) = SITES.lock() else {
        return Site::Missing;
    };
    if let Some(known) = sites.get(host) {
        return known.clone();
    }
    let saved = folder().map(|d| d.join(format!("{host}.png")));
    let state = match saved.filter(|p| p.is_file()) {
        Some(path) => Site::Found(path),
        None if !public(host) => Site::Missing,
        None if !ask => return Site::Waiting,
        None => {
            let sent = QUEUE.lock().is_ok_and(|q| q.send(host.into()).is_ok());
            if sent { Site::Waiting } else { Site::Missing }
        }
    };
    sites.insert(host.into(), state.clone());
    state
}
/// Both systems ship it.
pub fn curl() -> PathBuf {
    if !sys::WINDOWS {
        return "/usr/bin/curl".into();
    }
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(root).join("System32").join("curl.exe")
}
/// Any icon format in, one small PNG out: it is all the app keeps.
#[cfg(target_os = "macos")]
fn convert(from: &std::path::Path, to: &std::path::Path) -> bool {
    Command::new("/usr/bin/sips")
        .args(["-s", "format", "png", "-Z", "32"])
        .arg(from)
        .arg("--out")
        .arg(to)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
#[cfg(windows)]
fn convert(from: &std::path::Path, to: &std::path::Path) -> bool {
    let open = || {
        let mut reader = image::ImageReader::open(from)
            .ok()?
            .with_guessed_format()
            .ok()?;
        // The file comes from the web: a tiny one may announce a huge picture.
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(96 * 1024 * 1024);
        reader.limits(limits);
        reader.decode().ok()
    };
    open().is_some_and(|i| {
        let small = i.thumbnail(32, 32);
        small.save_with_format(to, image::ImageFormat::Png).is_ok()
    })
}
/// Read from the site itself, without cookies, and never through a third party.
fn get(url: &str, cap: u64) -> Option<(Vec<u8>, String)> {
    let mut child = sys::command(curl())
        .args([
            "-q",
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
        ])
        .args(["--max-redirs", "5", "--max-time", "8"])
        .args([
            "-A",
            if sys::WINDOWS {
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"
            } else {
                "Mozilla/5.0 (Macintosh)"
            },
        ])
        .args(["-w", "%{stderr}%{url_effective}", "--url", url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let mut body = vec![];
    let read = child
        .stdout
        .take()?
        .take(cap)
        .read_to_end(&mut body)
        .is_ok();
    let cut = body.len() as u64 == cap;
    if cut {
        let _ = child.kill();
    }
    let mut end = String::new();
    let _ = child.stderr.take()?.take(4096).read_to_string(&mut end);
    let done = child.wait().is_ok_and(|s| s.success()) || cut;
    (read && done && !body.is_empty()).then_some((body, end))
}
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let low = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = low[from..].find(name).map(|i| i + from) {
        from = i + name.len();
        if !low[..i].ends_with(|c: char| c.is_ascii_whitespace() || c == '"' || c == '\'') {
            continue;
        }
        let Some(value) = tag[from..].trim_start().strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        return match value.chars().next()? {
            q @ ('"' | '\'') => value[1..].split(q).next(),
            _ => value.split(|c: char| c.is_whitespace() || c == '>').next(),
        };
    }
    None
}
/// Icons declared by a page, best first, as full addresses.
fn declared(page: &str, root: &str) -> Vec<String> {
    let mut found = vec![];
    for part in page.split("<link").skip(1) {
        let tag = part.split('>').next().unwrap_or_default();
        let rel = attribute(tag, "rel").unwrap_or_default().to_lowercase();
        let Some(href) = attribute(tag, "href").filter(|h| !h.is_empty()) else {
            continue;
        };
        let drawing = href.split('?').next().unwrap_or(href).ends_with(".svg");
        if !rel.contains("icon") || rel.contains("mask") || drawing || href.starts_with("data:") {
            continue;
        }
        let size = attribute(tag, "sizes").and_then(|s| s.split(['x', 'X']).next()?.parse().ok());
        let rank = match (rel.contains("apple"), size.unwrap_or(0u32)) {
            (false, 32..) => 0,
            (true, _) => 1,
            _ => 2,
        };
        let href = href.replace("&amp;", "&");
        let url = if href.starts_with("https://") {
            href
        } else if let Some(rest) = href.strip_prefix("//") {
            format!("https://{rest}")
        } else if href.contains("://") {
            continue;
        } else {
            format!(
                "{root}/{}",
                href.trim_start_matches("./").trim_start_matches('/')
            )
        };
        found.push((rank, url));
    }
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, url)| url).take(3).collect()
}
fn fetch(name: &str) -> Option<PathBuf> {
    let mut root = format!("https://{name}");
    let mut list = vec![];
    if let Some((page, end)) = get(&format!("{root}/"), 512 * 1024) {
        if let Some(real) = host(&end).filter(|_| web(&end)) {
            root = format!("https://{real}")
        }
        list = declared(&String::from_utf8_lossy(&page), &root);
    }
    list.push(format!("{root}/favicon.ico"));
    let folder = folder()?;
    std::fs::create_dir_all(&folder).ok()?;
    let target = folder.join(format!("{name}.png"));
    list.iter().find_map(|url| {
        let (raw, _) = get(url, 1024 * 1024)?;
        let work = tempfile::tempdir_in(&folder).ok()?;
        let (from, to) = (work.path().join("icon"), work.path().join("icon.png"));
        std::fs::write(&from, raw).ok()?;
        (convert(&from, &to) && std::fs::rename(&to, &target).is_ok()).then(|| target.clone())
    })
}
#[derive(Clone)]
pub enum Logo {
    Glyph(&'static str, u32),
    /// With a light plate behind a logo drawn for a white page.
    Picture(Arc<RenderImage>, bool),
}
fn dark(image: &RenderImage) -> bool {
    let (mut sum, mut seen, mut all) = (0u64, 0u64, 0u64);
    for p in image.as_bytes(0).unwrap_or_default().chunks_exact(4) {
        all += 1;
        if p[3] > 100 {
            seen += 1;
            sum += p[..3].iter().map(|v| *v as u64).max().unwrap_or(0);
        }
    }
    seen > 0 && seen < all * 97 / 100 && sum / seen < 90
}
/// Call while an element is prepared for painting. `ask` allows one request to
/// the site when its logo is not known yet.
pub fn logo(url: &str, ask: bool, w: &mut Window, cx: &mut App) -> Logo {
    let other = Logo::Glyph("world", ICE);
    let Some(host) = host(url) else {
        return other;
    };
    if let Some(mark) = icons::site(&host) {
        return Logo::Glyph(mark.0, mark.1);
    }
    let Site::Found(path) = site(&host, ask) else {
        return other;
    };
    match w.use_asset::<ImgResourceLoader>(&Resource::Path(path.into()), cx) {
        Some(Ok(image)) => {
            let plate = dark(&image);
            Logo::Picture(image, plate)
        }
        _ => other,
    }
}
/// `at` is the start of the address, on the top of its line.
pub fn paint(logo: &Logo, at: Point<Pixels>, line: Pixels, w: &mut Window, cx: &mut App) {
    let side = px(SIDE);
    let origin = point(at.x + px(1.), at.y + ((line - side) / 2.).round());
    let area = Bounds::new(origin, size(side, side));
    match logo {
        Logo::Glyph(key, ink) => {
            let none = TransformationMatrix::unit();
            let _ = w.paint_svg(area, (*key).into(), none, rgb(*ink).into(), cx);
        }
        Logo::Picture(image, plate) => {
            if *plate {
                let back = area.dilate(px(1.));
                w.paint_quad(fill(back, rgba(0xf4f4f6ff)).corner_radii(px(3.5)));
            }
            let real = image.size(0);
            let (x, y) = (i32::from(real.width) as f32, i32::from(real.height) as f32);
            let k = SIDE / x.max(y).max(1.);
            let fit = size(px(x * k), px(y * k));
            let inset = point((side - fit.width) / 2., (side - fit.height) / 2.);
            let area = Bounds::new(area.origin + inset, fit);
            let _ = w.paint_image(area, Corners::all(px(3.)), image.clone(), 0, false);
        }
    }
}

pub fn open(url: &str, cx: &mut App) {
    // A scripted check must not open the user's browser.
    #[cfg(debug_assertions)]
    if std::env::var_os("UH_DEMO").is_some() {
        eprintln!("Ouvre {url}");
        return;
    }
    cx.open_url(url)
}
/// Where a click on the logo of a draft opens the address.
pub fn spot(at: Point<Pixels>, line: Pixels) -> Bounds<Pixels> {
    Bounds::new(at, size(px(SIDE + 3.), line))
}

// ---- In a thread
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// Logo included.
    pub range: Range<usize>,
    pub url: String,
    pub settled: bool,
    pub logo: bool,
}
pub type Spans = Vec<(Range<usize>, HighlightStyle)>;
fn ink(base: HighlightStyle) -> HighlightStyle {
    HighlightStyle {
        color: Some(rgb(ICE).into()),
        ..base
    }
}
/// Add a link at the end of a text that is being built.
pub fn add(
    text: &mut String,
    spans: &mut Spans,
    label: &str,
    url: &str,
    base: HighlightStyle,
    logo: bool,
) -> Link {
    let start = text.len();
    let skip = if logo { scheme(label) } else { 0 };
    if logo {
        text.push_str(pad(scheme(url)));
        spans.push((
            start..text.len(),
            HighlightStyle {
                // An invisible colour would be blended with the text's own.
                fade_out: Some(1.),
                ..Default::default()
            },
        ));
    }
    let from = text.len();
    text.push_str(&label[skip..]);
    spans.push((from..text.len(), ink(base)));
    Link {
        range: start..text.len(),
        url: url.into(),
        settled: true,
        logo,
    }
}
/// Plain text, with its addresses turned into links.
pub fn append(
    text: &mut String,
    spans: &mut Spans,
    links: &mut Vec<Link>,
    raw: &str,
    base: HighlightStyle,
    logo: bool,
) {
    let plain = |text: &mut String, spans: &mut Spans, part: &str| {
        let start = text.len();
        text.push_str(part);
        if base != HighlightStyle::default() && !part.is_empty() {
            spans.push((start..text.len(), base))
        }
    };
    let mut from = 0;
    for r in find(raw) {
        plain(text, spans, &raw[from..r.start]);
        let url = &raw[r.clone()];
        let mut link = add(text, spans, url, url, base, logo);
        link.settled = settled(raw, &r);
        links.push(link);
        from = r.end;
    }
    plain(text, spans, &raw[from..]);
}
/// `live`: the end of the text may still change.
pub fn view(id: SharedString, text: &str, spans: Spans, links: &[Link], live: bool) -> AnyElement {
    let shown = StyledText::new(text.to_owned()).with_highlights(spans);
    if links.is_empty() {
        return shown.into_any_element();
    }
    let layout = shown.layout().clone();
    let ranges = links.iter().map(|l| l.range.clone()).collect();
    let urls: Vec<_> = links.iter().map(|l| l.url.clone()).collect();
    let hints: Vec<_> = links
        .iter()
        .map(|l| (l.range.clone(), l.url.clone()))
        .collect();
    let logos: Vec<_> = links.iter().filter(|l| l.logo).cloned().collect();
    div()
        .relative()
        .child(
            InteractiveText::new(id, shown)
                .on_click(ranges, move |i, _, cx| open(&urls[i], cx))
                .tooltip(move |at, _, cx| {
                    let (_, url) = hints.iter().find(|(r, _)| r.contains(&at))?;
                    let url = url.clone();
                    Some(cx.new(|_| navigation::PathTip(url)).into())
                }),
        )
        .child(
            canvas(
                move |_, w, cx| {
                    let line = layout.line_height();
                    let placed = logos.iter().filter_map(|l| {
                        // The offset of a line break belongs to the line above:
                        // measure from the letters after the first one.
                        let step = "ŧ".len();
                        let a = layout.position_for_index(l.range.start + step)?;
                        let b = layout.position_for_index(l.range.start + 2 * step)?;
                        let at = point(a.x - (b.x - a.x), a.y);
                        Some((logo(&l.url, l.settled || !live, w, cx), at))
                    });
                    (placed.collect::<Vec<_>>(), line)
                },
                |_, (placed, line), w, cx| {
                    for (logo, at) in placed {
                        paint(&logo, at, line, w, cx)
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}
/// A message of the user: no Markdown, only its links.
pub fn message(id: SharedString, raw: &str) -> AnyElement {
    let (mut text, mut spans, mut links) = (String::new(), vec![], vec![]);
    append(
        &mut text,
        &mut spans,
        &mut links,
        raw,
        Default::default(),
        true,
    );
    view(id, &text, spans, &links, false)
}

// ---- In a draft
/// The same text with every scheme hidden, byte for byte.
pub fn hide(text: &SharedString, links: &[Range<usize>]) -> SharedString {
    if links.is_empty() {
        return text.clone();
    }
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for r in links {
        let skip = scheme(&text[r.clone()]);
        out.push_str(&text[from..r.start]);
        out.push_str(pad(skip));
        from = r.start + skip;
    }
    out.push_str(&text[from..]);
    out.into()
}
/// The scheme moves and is erased as one character.
pub fn whole(text: &str, links: &[Range<usize>], at: usize) -> Option<Range<usize>> {
    links
        .iter()
        .map(|r| r.start..r.start + scheme(&text[r.clone()]))
        .find(|r| r.start < at && at < r.end)
}
/// Colours of a row: what is hidden, what is a link.
pub fn tint(text: &str, links: &[Range<usize>], at: usize) -> Option<Hsla> {
    let r = links.iter().find(|r| r.contains(&at))?;
    Some(if at < r.start + scheme(&text[r.clone()]) {
        transparent_black()
    } else {
        rgb(ICE).into()
    })
}
pub fn cuts(text: &str, links: &[Range<usize>]) -> Vec<usize> {
    let edges = |r: &Range<usize>| [r.start, r.start + scheme(&text[r.clone()]), r.end];
    links.iter().flat_map(edges).collect()
}
pub fn draft_logo(text: &str, r: &Range<usize>, w: &mut Window, cx: &mut App) -> Logo {
    logo(&text[r.clone()], settled(text, r), w, cx)
}
#[cfg(test)]
mod tests {
    use super::{SharedString, declared, find, hide, host, icons, public, settled, whole};
    fn urls(text: &str) -> Vec<&str> {
        find(text).into_iter().map(|r| &text[r]).collect()
    }
    #[test]
    fn addresses_end_before_the_punctuation_of_the_sentence() {
        assert_eq!(
            urls("Vois https://a.fr/x, (http://b.fr/y) et « https://c.fr »."),
            ["https://a.fr/x", "http://b.fr/y", "https://c.fr"]
        );
        assert_eq!(
            urls("https://fr.wikipedia.org/wiki/Rust_(langage)."),
            ["https://fr.wikipedia.org/wiki/Rust_(langage)"]
        );
        assert!(urls("https:// xhttps://a.fr http://, httpsx").is_empty());
        assert_eq!(urls("https://a.fr/?u=https://b.fr").len(), 1);
    }
    #[test]
    fn the_logo_is_the_one_of_the_site_that_answers() {
        assert_eq!(host("https://GitHub.com/x").as_deref(), Some("github.com"));
        assert_eq!(
            host("https://github.com@evil.fr/x").as_deref(),
            Some("evil.fr")
        );
        assert_eq!(host("https://../../x"), None);
        assert!(icons::site("github.com").is_some() && icons::site("github.com.evil.fr").is_none());
        for name in [
            "localhost",
            "192.168.1.1",
            "nas.local",
            "routeur",
            "a.internal",
        ] {
            assert!(!public(name), "{name}");
        }
        assert!(public("docs.rs"));
    }
    #[test]
    fn a_site_is_not_contacted_while_its_name_is_typed() {
        let ready = |t: &str| settled(t, &find(t)[0]);
        assert!(!ready("https://docs.r") && !ready("https://docs."));
        assert!(ready("https://docs.rs/") && ready("https://docs.rs puis"));
    }
    #[test]
    fn hiding_the_scheme_keeps_every_offset() {
        let raw: SharedString = "Été https://a.fr et http://b.fr/é fin".into();
        let links = find(&raw);
        let shown = hide(&raw, &links);
        assert_eq!(shown.len(), raw.len());
        for (i, _) in shown.char_indices() {
            assert!(raw.is_char_boundary(i));
        }
        assert!(shown.ends_with("b.fr/é fin") && !shown.contains("://"));
        let start = links[0].start;
        assert_eq!(whole(&raw, &links, start + 3), Some(start..start + 8));
        assert_eq!(whole(&raw, &links, start + 8), None);
    }
    #[test]
    fn icons_of_a_page_are_ranked_and_made_absolute() {
        let page = r#"<link rel="icon" href="/a.svg"><link rel="shortcut icon" href="b.ico">
            <LINK><link rel='apple-touch-icon' href=/c.png><link sizes="32x32" rel="icon" href="//cdn.fr/d.png">
            <link rel="stylesheet" href="x.css"><link rel="icon" href="http://plain.fr/e.png">"#;
        assert_eq!(
            declared(page, "https://s.fr"),
            [
                "https://cdn.fr/d.png",
                "https://s.fr/c.png",
                "https://s.fr/b.ico"
            ]
        );
    }
}
