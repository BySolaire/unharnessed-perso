use super::*;
use base64::Engine;
use serde_json::{Value, json};
use std::io::Read;
const LIMIT: u64 = 16 * 1024 * 1024;
#[derive(Default)]
pub struct Draft {
    pub files: Vec<pictures::Attachment>,
    pub error: String,
    pub commands: Vec<(String, String)>,
    pub usage: Option<(u64, u64)>,
    paths: Vec<String>,
    index: Option<Receiver<Vec<String>>>,
}
impl Draft {
    pub fn suggestions(&self, word: &str) -> Vec<(String, String)> {
        let d = self;
        let q = word[1..].to_lowercase();
        let file = word.starts_with('@');
        let choices: Vec<_> = if file {
            d.paths
                .iter()
                .filter(|p| !p.is_empty() && p.to_lowercase().contains(&q))
                .take(8)
                .map(|p| (format!("@{p}"), String::new()))
                .collect()
        } else {
            d.commands
                .iter()
                .filter(|(k, _)| k.to_lowercase().starts_with(&word.to_lowercase()))
                .take(8)
                .cloned()
                .collect()
        };
        choices
    }

    pub fn attach_files(&mut self, paths: Vec<PathBuf>) {
        self.error.clear();
        for path in paths {
            if self.files.iter().any(|a| a.path == path) {
                continue;
            }
            if self.files.len() >= 6 {
                self.error = "6 fichiers maximum".into();
                break;
            }
            self.files.push(pictures::Attachment::new(path));
        }
    }
    pub fn indexed(&self) -> bool {
        !self.paths.is_empty()
    }
    pub fn poll(&mut self, dir: &PathBuf, mention: bool) -> bool {
        if let Some(rx) = &self.index {
            if let Ok(paths) = rx.try_recv() {
                self.paths = paths;
                self.index = None;
                return true;
            }
        } else if mention && self.paths.is_empty() {
            let path = dir.clone();
            let (tx, rx) = channel();
            self.index = Some(rx);
            std::thread::spawn(move || {
                let mut files = vec![];
                let mut stack = vec![path.clone()];
                let mut budget = 20000;
                while let Some(p) = stack.pop() {
                    if budget == 0 {
                        break;
                    }
                    for f in std::fs::read_dir(p).into_iter().flatten().flatten() {
                        if budget == 0 {
                            break;
                        }
                        budget -= 1;
                        let name = f.file_name();
                        let n = name.to_string_lossy();
                        if n.starts_with('.')
                            || matches!(
                                &*n,
                                "target"
                                    | "dist"
                                    | "node_modules"
                                    | "build"
                                    | "vendor"
                                    | "__pycache__"
                            )
                        {
                            continue;
                        }
                        if let Ok(t) = f.file_type() {
                            if t.is_dir() {
                                stack.push(f.path())
                            } else if t.is_file() {
                                if let Ok(rel) = f.path().strip_prefix(&path) {
                                    files.push(rel.to_string_lossy().to_string())
                                }
                            }
                        }
                    }
                }
                files.sort();
                if files.is_empty() {
                    files.push(String::new())
                }
                let _ = tx.send(files);
            });
        }
        false
    }
}
/// The prompt for the CLI. Files are read now, not when they were attached.
pub fn blocks(text: &str, files: &[pictures::Attachment]) -> Result<Vec<Value>, String> {
    let mut blocks = vec![json!({"type":"text","text":text})];
    let mut left = LIMIT;
    for path in files.iter().map(|a| &a.path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mut bytes = vec![];
        if !path.is_file() {
            return Err(format!("Fichier introuvable : {name}"));
        }
        std::fs::File::open(path)
            .and_then(|f| f.take(left + 1).read_to_end(&mut bytes))
            .map_err(|_| format!("Lecture impossible : {name}"))?;
        if bytes.len() as u64 > left {
            return Err("Limite de 16 Mio par envoi".into());
        }
        left -= bytes.len() as u64;
        let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some("image/png")
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            Some("image/jpeg")
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            Some("image/webp")
        } else {
            None
        };
        if let Some(mime) = mime {
            blocks.push(json!({"type":"image","mimeType":mime,"data":base64::engine::general_purpose::STANDARD.encode(bytes)}))
        } else {
            if bytes.len() > 256 * 1024 {
                return Err(format!("Texte limité à 256 Kio : {name}"));
            }
            let body = std::str::from_utf8(&bytes)
                .ok()
                .filter(|s| !s.contains('\0'))
                .ok_or_else(|| format!("Format non pris en charge : {name}"))?;
            blocks.push(json!({"type":"resource","resource":{"uri":format!("attachment:{name}"),"text":body}}))
        }
    }
    Ok(blocks)
}
impl Desk {
    /// Attach the clipboard's image or files. Text keeps the editor's own path.
    pub fn paste_media(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.chats.get_mut(self.index) else {
            return;
        };
        if self.overlay.is_some() || !c.editor.focus_handle(cx).is_focused(w) {
            return;
        }
        match clipboard::read() {
            Some(clipboard::Content::Files(files)) => c.draft.attach_files(files),
            Some(clipboard::Content::Image(bytes, ext)) => {
                let saved = workspace::directory()
                    .ok_or_else(|| std::io::Error::other("Aucun dossier de préférences"))
                    .and_then(|dir| clipboard::store(&dir, &bytes, ext));
                match saved {
                    Ok(path) => c.draft.attach_files(vec![path]),
                    Err(e) => c.draft.error = format!("Image non collée · {e}"),
                }
            }
            None => return,
        }
        cx.stop_propagation();
        cx.notify()
    }
    pub fn drop_files(&mut self, paths: &ExternalPaths, w: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.chats.get_mut(self.index).filter(|c| !c.dormant) else {
            return;
        };
        let files: Vec<_> = paths
            .paths()
            .iter()
            .filter(|p| p.is_file())
            .cloned()
            .collect();
        if files.is_empty() {
            c.draft.error = "Dépose des fichiers, pas des dossiers.".into();
        } else {
            c.draft.attach_files(files);
            w.focus(&c.editor.focus_handle(cx));
        }
        cx.notify()
    }
    pub fn extras(&self, c: &Chat, cx: &mut Context<Self>) -> Div {
        let mut area = col().gap_1();
        let d = &c.draft;
        if !d.files.is_empty() {
            area = area.child(self.draft_files(&d.files, cx))
        }
        area
    }
    pub fn attach(&self, _: &Chat, cx: &mut Context<Self>) -> Div {
        row().w(px(34.)).flex_shrink_0().child(
            ui::square("attach-files", "plus")
                .mb(px(9.))
                .tooltip(|_, cx| {
                    cx.new(|_| ui::Tip("Joindre des fichiers ou des images"))
                        .into()
                })
                .on_click(cx.listener(|s, _, w, cx| {
                    s.select_paths(Some(s.index), w, cx);
                })),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Draft, blocks};
    #[test]
    fn multiple_selection() {
        let mut d = Draft::default();
        d.attach_files(vec!["a".into(), "a".into(), "b".into()]);
        assert_eq!(d.files.len(), 2);
        d.attach_files((0..6).map(|i| i.to_string().into()).collect());
        assert_eq!(d.files.len(), 6);
        assert!(!d.error.is_empty());
    }
    #[test]
    fn files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("exemple.txt");
        let mut d = Draft::default();
        d.attach_files(vec![file.clone()]);
        std::fs::write(&file, "été\nligne").unwrap();
        let sent = blocks("test", &d.files).unwrap();
        assert_eq!(sent[1]["resource"]["text"], "été\nligne");
        std::fs::write(&file, b"\x00\x01").unwrap();
        assert!(blocks("test", &d.files).is_err());
        std::fs::write(file, b"\x89PNG\r\n\x1a\n").unwrap();
        assert_eq!(
            blocks("image", &d.files).unwrap()[1]["mimeType"],
            "image/png"
        );
    }
}
