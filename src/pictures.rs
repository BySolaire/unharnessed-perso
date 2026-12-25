//! Files that travel with a message: kept copies of pictures, thumbnails in the
//! draft, the queue and the thread, and a full-size viewer inside the window.
use super::*;
use crate::sys::Careful;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    hash::{DefaultHasher, Hasher},
    io::{self, Read, Write},
    path::Path,
};
/// Kept copies are only a cache for display: the CLI has its own.
const KEEP: Duration = Duration::from_secs(60 * 24 * 3600);
const LARGEST: u64 = 24 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    pub path: PathBuf,
    /// Pixels, for pictures only.
    #[serde(default)]
    pub size: Option<(u32, u32)>,
}
impl Attachment {
    pub fn new(path: PathBuf) -> Self {
        Self {
            size: dimensions(&path),
            path,
        }
    }
    pub fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }
}
/// Read the size from the header: the thread must know it before decoding.
fn dimensions(path: &Path) -> Option<(u32, u32)> {
    let mut head = Vec::new();
    let file = fs::File::open(path).ok()?;
    file.take(512 * 1024).read_to_end(&mut head).ok()?;
    measured(&head).filter(|(w, h)| *w > 0 && *h > 0)
}
fn measured(b: &[u8]) -> Option<(u32, u32)> {
    let be = |i: usize| Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]) as u32);
    let le = |i: usize| Some(u16::from_le_bytes([*b.get(i)?, *b.get(i + 1)?]) as u32);
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((be(16)? << 16 | be(18)?, be(20)? << 16 | be(22)?));
    }
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        return match b.get(12..16)? {
            b"VP8X" => Some((
                1 + le(24)? + ((*b.get(26)? as u32) << 16),
                1 + le(27)? + ((*b.get(29)? as u32) << 16),
            )),
            b"VP8L" => {
                let bits = le(21)? | le(23)? << 16;
                Some((1 + (bits & 0x3fff), 1 + (bits >> 14 & 0x3fff)))
            }
            b"VP8 " => Some((le(26)? & 0x3fff, le(28)? & 0x3fff)),
            _ => None,
        };
    }
    if b.starts_with(b"\xff\xd8") {
        let mut i = 2;
        while *b.get(i)? == 0xff {
            let kind = *b.get(i + 1)?;
            // Start of frame, except the tables that share its range.
            if (0xc0..=0xcf).contains(&kind) && !matches!(kind, 0xc4 | 0xc8 | 0xcc) {
                return Some((be(i + 7)?, be(i + 5)?));
            }
            i += 2 + be(i + 2)? as usize;
        }
    }
    None
}
fn folder() -> io::Result<PathBuf> {
    workspace::directory()
        .map(|d| d.join("pictures"))
        .ok_or_else(|| io::Error::other("Aucun dossier de préférences"))
}
/// Store a private copy. The same picture is kept once, under its own name.
fn keep_in(root: &Path, bytes: &[u8], name: &str) -> io::Result<PathBuf> {
    let mut hash = DefaultHasher::new();
    hash.write(bytes);
    let dir = root.join(format!("{:016x}-{:x}", hash.finish(), bytes.len()));
    let path = dir.join(name);
    if path.metadata().is_ok_and(|m| m.len() == bytes.len() as u64) {
        return Ok(path);
    }
    fs::create_dir_all(&dir)?;
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .private()
        .open(&path)?
        .write_all(bytes)?;
    Ok(path)
}
/// A picture sent back by the CLI when a conversation is loaded.
pub fn received(data: &str, mime: &str) -> Option<PathBuf> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    let ext = match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        _ => return None,
    };
    measured(&bytes)?;
    keep_in(&folder().ok()?, &bytes, &format!("Image.{ext}")).ok()
}
/// Screenshots are often deleted right after they are sent, and a pasted image
/// is temporary: the thread and the queue need their own copy.
pub fn keep(files: &[Attachment]) -> Vec<Attachment> {
    let copy = |a: &Attachment| {
        let path = &a.path;
        a.size?;
        let small = path.metadata().is_ok_and(|m| m.len() <= LARGEST);
        let bytes = small.then(|| fs::read(path).ok()).flatten()?;
        let name = path.file_name()?.to_string_lossy();
        let path = keep_in(&folder().ok()?, &bytes, &name).ok()?;
        Some(Attachment { path, size: a.size })
    };
    files
        .iter()
        .map(|p| copy(p).unwrap_or_else(|| p.clone()))
        .collect()
}
pub fn prune() {
    let Ok(root) = folder() else { return };
    for dir in fs::read_dir(root).into_iter().flatten().flatten() {
        let old = fs::read_dir(dir.path())
            .into_iter()
            .flatten()
            .flatten()
            .all(|f| {
                let time = f.metadata().and_then(|m| m.modified());
                time.is_ok_and(|t| t.elapsed().is_ok_and(|age| age > KEEP))
            });
        if old && dir.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = fs::remove_dir_all(dir.path());
        }
    }
}

/// Largest size inside a box, never enlarged.
fn fit((w, h): (u32, u32), max_w: f32, max_h: f32) -> (f32, f32) {
    // Screenshots are captured at two pixels per point.
    let (w, h) = (w as f32 / 2., h as f32 / 2.);
    let scale = (max_w / w).min(max_h / h).min(1.);
    ((w * scale).max(1.).round(), (h * scale).max(1.).round())
}
fn frame(a: &Attachment, w: f32, h: f32, radius: f32) -> Div {
    let missing = || {
        row()
            .size_full()
            .justify_center()
            .child(ui::glyph("image", 18., DIM))
            .into_any_element()
    };
    // The whole picture, never a crop: GPUI paints a cropped one out of bounds.
    div()
        .w(px(w))
        .h(px(h))
        .flex_shrink_0()
        .overflow_hidden()
        .rounded(px(radius))
        .bg(rgba(0xffffff0a))
        .child(
            img(a.path.clone())
                .w(px(w))
                .h(px(h))
                .rounded(px(radius))
                .object_fit(ObjectFit::Contain)
                .with_fallback(missing),
        )
}
pub fn small(a: &Attachment, height: f32) -> Div {
    let (w, h) = a.size.unwrap_or((1, 1));
    let width = (height * w as f32 / h as f32).clamp(height * 0.6, height * 1.6);
    frame(a, width.round(), height, 4.)
}
fn tile(a: &Attachment, height: f32) -> Div {
    let (w, h) = a.size.unwrap_or((4, 3));
    let width = (height * w as f32 / h as f32).clamp(height * 0.6, height * 2.4);
    frame(a, width.round(), height, 9.)
}
fn file_chip(a: &Attachment) -> Div {
    row()
        .gap_2()
        .h(px(36.))
        .max_w(px(240.))
        .px(px(10.))
        .rounded(px(9.))
        .border_1()
        .border_color(rgba(0xffffff1c))
        .bg(rgb(0x252527))
        .child(icons::path(&a.path, 16.))
        .child(label(a.name()).min_w_0().truncate().text_color(rgb(TEXT)))
}
pub struct Viewer {
    list: Vec<Attachment>,
    index: usize,
}
/// Pictures of a sent message, above its text.
pub fn sent_files(list: &[Attachment], row_ix: usize, cx: &mut Context<Desk>) -> Div {
    let pictures: Vec<_> = list.iter().filter(|a| a.size.is_some()).cloned().collect();
    let alone = pictures.len() == 1;
    let mut wall = row().flex_wrap().justify_end().gap_2();
    for (i, a) in pictures.iter().enumerate() {
        let view = if alone {
            let (w, h) = fit(a.size.unwrap_or((4, 3)), 380., 260.);
            frame(a, w, h, 14.)
        } else {
            tile(a, 116.)
        };
        let all = pictures.clone();
        wall = wall.child(
            view.id(SharedString::from(format!("sent-{row_ix}-{i}")))
                .border_1()
                .border_color(rgba(0xffffff1c))
                .cursor_pointer()
                .hover(|d| d.border_color(rgb(ICE)))
                .tooltip(|_, cx| cx.new(|_| ui::Tip("Agrandir")).into())
                .on_click(cx.listener(move |s, _, w, cx| s.view_pictures(all.clone(), i, w, cx))),
        )
    }
    for a in list.iter().filter(|a| a.size.is_none()) {
        wall = wall.child(file_chip(a))
    }
    wall
}
impl Desk {
    pub fn view_pictures(
        &mut self,
        list: Vec<Attachment>,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index < list.len() {
            self.viewer = Some(Viewer { list, index });
            w.focus(&self.focus);
            cx.notify()
        }
    }
    pub fn close_viewer(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.viewer.take().is_none() {
            return false;
        }
        if let Some(c) = self.chats.get(self.index).filter(|c| !c.dormant) {
            w.focus(&c.editor.focus_handle(cx))
        }
        cx.notify();
        true
    }
    pub fn step_viewer(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        let Some(v) = &mut self.viewer else {
            return false;
        };
        v.index = (v.index as isize + step).rem_euclid(v.list.len() as isize) as usize;
        cx.notify();
        true
    }
    /// Attachments of the draft, with their own way out.
    pub fn draft_files(&self, files: &[Attachment], cx: &mut Context<Self>) -> Div {
        let pictures: Vec<_> = files.iter().filter(|a| a.size.is_some()).cloned().collect();
        let mut line = row().flex_wrap().gap(px(8.)).px_1().pt(px(6.)).pb(px(8.));
        for (i, a) in files.iter().enumerate() {
            let group = SharedString::from(format!("attached-{i}"));
            let hint = a.name();
            let body = if a.size.is_some() {
                let all = pictures.clone();
                let at = pictures.iter().position(|p| p == a).unwrap_or(0);
                tile(a, 64.)
                    .id(("draft-picture", i))
                    .border_1()
                    .border_color(rgba(0xffffff1c))
                    .cursor_pointer()
                    .on_click(
                        cx.listener(move |s, _, w, cx| s.view_pictures(all.clone(), at, w, cx)),
                    )
            } else {
                file_chip(a).id(("draft-file", i))
            };
            line =
                line.child(
                    div()
                        .relative()
                        .flex_shrink_0()
                        .group(group)
                        .child(body.tooltip(move |_, cx| {
                            cx.new(|_| navigation::PathTip(hint.clone())).into()
                        }))
                        .child(
                            row()
                                .id(("detach", i))
                                .absolute()
                                .top(px(-6.))
                                .right(px(-6.))
                                .size(px(19.))
                                .justify_center()
                                .rounded_full()
                                .border_1()
                                .border_color(rgba(0xffffff30))
                                .bg(rgb(0x39393c))
                                .cursor_pointer()
                                .hover(|d| d.bg(rgb(0x55555a)))
                                .child(ui::glyph("close", 10., TEXT))
                                .tooltip(|_, cx| cx.new(|_| ui::Tip("Retirer")).into())
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    cx.stop_propagation();
                                    let d = &mut s.chats[s.index].draft;
                                    if i < d.files.len() {
                                        d.files.remove(i);
                                    }
                                    d.error.clear();
                                    cx.notify()
                                })),
                        ),
                )
        }
        line
    }
    pub fn viewer_layer(&self, w: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = self.viewer.as_ref()?;
        let a = v.list.get(v.index)?;
        let room = w.viewport_size();
        let (max_w, max_h) = (f32::from(room.width) - 120., f32::from(room.height) - 150.);
        let (width, height) = fit(a.size.unwrap_or((800, 600)), max_w, max_h);
        let path = a.path.clone();
        let many = v.list.len() > 1;
        let bar = row()
            .gap_2()
            .h(px(40.))
            .px_3()
            .rounded(px(12.))
            .bg(rgb(0x28282b))
            .border_1()
            .border_color(rgba(0xffffff1c))
            .occlude()
            .when(many, |d| {
                d.child(
                    ui::action("back", "Précédente  ←")
                        .id("picture-back")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.step_viewer(-1, cx);
                        })),
                )
                .child(label(format!("{} / {}", v.index + 1, v.list.len())))
                .child(
                    ui::action("right", "Suivante  →")
                        .id("picture-next")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.step_viewer(1, cx);
                        })),
                )
            })
            .child(label(chrome::caption(a.name(), 300., 12., cx)).whitespace_nowrap())
            .child(
                btn("Ouvrir dans Aperçu")
                    .py_1()
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_with_system(&path))),
            )
            .child(
                ui::action("close", "Fermer  Échap")
                    .id("picture-close")
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.close_viewer(w, cx);
                    })),
            );
        let layer = col()
            .id("viewer")
            .absolute()
            .inset_0()
            .items_center()
            .justify_center()
            .gap_4()
            .bg(rgba(0x0c0c0de6))
            .occlude()
            .on_click(cx.listener(|s, _, w, cx| {
                s.close_viewer(w, cx);
            }))
            .child(
                frame(a, width, height, 10.)
                    .id("viewer-picture")
                    .on_click(|_, _, cx| cx.stop_propagation()),
            )
            .child(
                bar.id("viewer-bar")
                    .on_click(|_, _, cx| cx.stop_propagation()),
            );
        Some(layer.into_any_element())
    }
}
#[cfg(test)]
mod tests {
    use super::{Attachment, fit, keep_in, measured};
    #[test]
    fn sizes_come_from_the_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 4, 0, 0, 0, 3, 0]);
        assert_eq!(measured(&png), Some((1024, 768)));
        let mut jpg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2];
        jpg.extend([0xff, 0xc0, 0, 17, 8, 0, 100, 0, 200, 3]);
        assert_eq!(measured(&jpg), Some((200, 100)));
        let mut webp = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".to_vec();
        webp.extend([0x3f, 1, 0, 0xef, 0, 0]);
        assert_eq!(measured(&webp), Some((320, 240)));
        for bad in [&b""[..], b"\x89PNG\r\n\x1a\n", b"\xff\xd8\xff", b"texte"] {
            assert_eq!(measured(bad), None);
        }
    }
    #[test]
    fn pictures_shrink_but_never_grow_or_stretch() {
        assert_eq!(fit((2000, 1000), 380., 260.), (380., 190.));
        assert_eq!(fit((200, 100), 380., 260.), (100., 50.));
        assert_eq!(fit((100, 4000), 380., 260.), (7., 260.));
    }
    #[test]
    fn copies_are_private_shared_and_keep_their_name() {
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let a = keep_in(d.path(), b"abc", "Capture d’écran.png").unwrap();
        assert_eq!(keep_in(d.path(), b"abc", "Capture d’écran.png").unwrap(), a);
        assert_ne!(keep_in(d.path(), b"abd", "Capture d’écran.png").unwrap(), a);
        #[cfg(unix)]
        assert_eq!(
            std::fs::metadata(&a).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let kept = Attachment::new(a);
        assert_eq!(
            (kept.name().as_str(), kept.size),
            ("Capture d’écran.png", None)
        );
    }
}
