//! Project-scoped file access on Windows. `ReplaceFileW` keeps the attributes and
//! permissions of the file and hands back the version it replaced.
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::windows::{ffi::OsStrExt, io::AsRawHandle},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use windows::{
    Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle, REPLACE_FILE_FLAGS,
            ReplaceFileW,
        },
    },
    core::PCWSTR,
};
const MAX: usize = 256 * 1024;
const CONFLICT: &str = "Le fichier a changé sur disque. Ton brouillon est conservé.";
struct Target {
    path: PathBuf,
}
#[derive(Clone, Copy, PartialEq)]
struct Identity {
    volume: u32,
    index: (u32, u32),
    links: u32,
}
fn identity(file: &File) -> Result<Identity, String> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is live and info belongs to this function.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
        .map_err(|e| e.message())?;
    Ok(Identity {
        volume: info.dwVolumeSerialNumber,
        index: (info.nFileIndexHigh, info.nFileIndexLow),
        links: info.nNumberOfLinks,
    })
}
/// Windows has several names for one file: `.git.`, `.git::$DATA` and `GIT~1` are
/// all `.git`.
fn plain(name: &str) -> Result<(), String> {
    let low = name.to_ascii_lowercase();
    if low == ".git" || low.starts_with("git~") {
        return Err("Répertoire interne Git".into());
    }
    if name.contains(':') || name.ends_with(['.', ' ']) {
        return Err("Nom de fichier non pris en charge".into());
    }
    Ok(())
}
fn replace(path: &Path, with: &Path, old: &Path) -> Result<(), String> {
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() };
    let (path, with, old) = (wide(path), wide(with), wide(old));
    // SAFETY: three NUL-terminated strings that outlive the call.
    unsafe {
        ReplaceFileW(
            PCWSTR(path.as_ptr()),
            PCWSTR(with.as_ptr()),
            PCWSTR(old.as_ptr()),
            REPLACE_FILE_FLAGS(0),
            None,
            None,
        )
    }
    .map_err(|e| e.message())
}
impl Target {
    fn new(root: &Path, rel: &Path) -> Result<Self, String> {
        let mut path = root.canonicalize().map_err(|e| e.to_string())?;
        let mut parts = rel.components().peekable();
        if parts.peek().is_none() {
            return Err("Chemin vide".into());
        }
        while let Some(part) = parts.next() {
            let Component::Normal(name) = part else {
                return Err("Chemin hors projet".into());
            };
            plain(name.to_str().ok_or("Nom de fichier non pris en charge")?)?;
            path.push(name);
            let kind = path.symlink_metadata().map_err(|e| e.to_string())?;
            // Links and junctions both count as links here.
            if kind.file_type().is_symlink() || parts.peek().is_some() && !kind.is_dir() {
                return Err("Lien refusé · ouvre le fichier d’origine".into());
            }
        }
        Ok(Self { path })
    }
    fn read(path: &Path) -> Result<(File, String), String> {
        let kind = path.symlink_metadata().map_err(|e| e.to_string())?;
        if !kind.is_file() {
            return Err("Fichier ordinaire requis".into());
        }
        let mut f = File::open(path).map_err(|e| e.to_string())?;
        let mut b = vec![];
        (&mut f)
            .take(MAX as u64 + 1)
            .read_to_end(&mut b)
            .map_err(|e| e.to_string())?;
        if b.len() > MAX {
            return Err("Limite : 256 Kio".into());
        }
        let text = String::from_utf8(b)
            .ok()
            .filter(|s| !s.contains('\0'))
            .ok_or("Fichier binaire ou non UTF-8")?;
        Ok((f, text))
    }
    fn commit(&self, base: &str, text: &str, at_exchange: impl FnOnce()) -> Result<(), String> {
        if text.len() > MAX || text.contains('\0') {
            return Err("Texte UTF-8 uniquement · 256 Kio maximum".into());
        }
        let (original, source) = Self::read(&self.path)?;
        if source != base {
            return Err(CONFLICT.into());
        }
        let id = identity(&original)?;
        let locked = original.metadata().map_err(|e| e.to_string())?;
        if id.links != 1 || locked.permissions().readonly() {
            return Err("Fichier protégé ou lié · écriture refusée".into());
        }
        drop(original);
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let name = format!(".uh-{}-{n}", std::process::id());
        let (next, old) = (
            self.path.with_file_name(&name),
            self.path.with_file_name(format!("{name}-avant")),
        );
        let written = (|| {
            let mut file = File::options().write(true).create_new(true).open(&next)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })();
        let expected = |path: &Path| {
            Self::read(path).is_ok_and(|(f, s)| s == base && identity(&f).is_ok_and(|i| i == id))
        };
        if written.is_err() || !expected(&self.path) {
            let _ = fs::remove_file(&next);
            return Err(written.map_or_else(|e| e.to_string(), |_| CONFLICT.into()));
        }
        at_exchange();
        if let Err(e) = replace(&self.path, &next, &old) {
            // Windows may have moved the file away before it failed.
            if !self.path.exists() && old.exists() {
                let _ = fs::rename(&old, &self.path);
            }
            let _ = fs::remove_file(&next);
            return Err(e);
        }
        if expected(&old) {
            let _ = fs::remove_file(&old);
            return Ok(());
        }
        // Someone wrote after the last check. Never delete a version we did not
        // expect; put it back if ours is still the one on disk.
        let ours = Self::read(&self.path).is_ok_and(|(_, s)| s == text);
        if ours && replace(&self.path, &old, &next).is_ok() {
            return Err(format!("{CONFLICT} Copie : {name}"));
        }
        Err(format!(
            "Conflit simultané · vérifier {name}-avant avant de continuer"
        ))
    }
}
pub fn load(root: &Path, rel: &Path) -> Result<String, String> {
    Target::read(&Target::new(root, rel)?.path).map(|p| p.1)
}
pub fn save(root: &Path, rel: &Path, base: &str, text: &str) -> Result<(), String> {
    Target::new(root, rel)?.commit(base, text, || {})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replaces_the_file_and_detects_changes() {
        let t = tempfile::tempdir().unwrap();
        let (r, p) = (t.path(), Path::new("demo.rs"));
        fs::write(r.join(p), "abc").unwrap();
        save(r, p, "abc", "déf\r\n").unwrap();
        assert_eq!(load(r, p).unwrap(), "déf\r\n");
        fs::write(r.join(p), "xyz").unwrap();
        assert!(save(r, p, "abc", "new").is_err());
        assert_eq!(load(r, p).unwrap(), "xyz");
        assert_eq!(fs::read_dir(r).unwrap().count(), 1);
    }
    #[test]
    fn racing_writer_wins() {
        let t = tempfile::tempdir().unwrap();
        let (r, p) = (t.path(), Path::new("code"));
        fs::write(r.join(p), "base").unwrap();
        let target = Target::new(r, p).unwrap();
        let race = || fs::write(r.join(p), "agent").unwrap();
        assert!(target.commit("base", "draft", race).is_err());
        assert_eq!(load(r, p).unwrap(), "agent");
    }
    #[test]
    fn no_traversal_links_or_other_names() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        fs::write(r.join("a"), "ok").unwrap();
        fs::create_dir(r.join(".git")).unwrap();
        fs::write(r.join(".git/config"), "ok").unwrap();
        fs::hard_link(r.join("a"), r.join("same")).unwrap();
        for p in [
            "../a",
            "/a",
            r"C:\a",
            ".git/config",
            ".GIT/config",
            ".git./config",
            "git~1/config",
            "a:flux",
            "a.",
            "same",
        ] {
            assert!(save(r, Path::new(p), "ok", "bad").is_err(), "{p}");
        }
        assert_eq!(load(r, Path::new("a")).unwrap(), "ok");
    }
}
