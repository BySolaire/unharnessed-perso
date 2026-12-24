//! Project-scoped file access. Save by exchanging two directory entries on macOS.
use std::{
    ffi::CString,
    fs::File,
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt},
        },
    },
    path::{Component, Path},
    sync::atomic::{AtomicU64, Ordering},
};
const MAX: usize = 256 * 1024;
const CONFLICT: &str = "Le fichier a changé sur disque. Ton brouillon est conservé.";
struct Target {
    dir: File,
    name: CString,
}
fn err() -> String {
    std::io::Error::last_os_error().to_string()
}
fn open(dir: &File, name: &CString, flags: i32) -> Result<File, String> {
    // SAFETY: name is NUL-terminated, dir stays live, successful fd is owned once.
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
            0o600 as libc::c_int,
        )
    };
    if fd < 0 {
        return Err(err());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}
impl Target {
    fn new(root: &Path, rel: &Path) -> Result<Self, String> {
        let mut dir = File::options()
            .read(true)
            .custom_flags(libc::O_DIRECTORY)
            .open(root)
            .map_err(|e| e.to_string())?;
        let mut parts = rel.components().peekable();
        while let Some(part) = parts.next() {
            let Component::Normal(p) = part else {
                return Err("Chemin hors projet".into());
            };
            if p.eq_ignore_ascii_case(".git") {
                return Err("Répertoire interne Git".into());
            }
            let name = CString::new(p.as_bytes()).map_err(|e| e.to_string())?;
            if parts.peek().is_none() {
                return Ok(Self { dir, name });
            }
            dir = open(&dir, &name, libc::O_RDONLY | libc::O_DIRECTORY)?;
        }
        Err("Chemin vide".into())
    }
    fn read(&self, name: &CString) -> Result<(File, String), String> {
        let mut f = open(&self.dir, name, libc::O_RDONLY)?;
        let meta = f.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() {
            return Err("Fichier ordinaire requis".into());
        }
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
    fn swap(&self, other: &CString) -> Result<(), String> {
        let d = self.dir.as_raw_fd();
        if unsafe {
            libc::renameatx_np(d, self.name.as_ptr(), d, other.as_ptr(), libc::RENAME_SWAP)
        } != 0
        {
            Err(err())
        } else {
            Ok(())
        }
    }
    fn commit(&self, base: &str, text: &str, at_exchange: impl FnOnce()) -> Result<(), String> {
        if text.len() > MAX || text.contains('\0') {
            return Err("Texte UTF-8 uniquement · 256 Kio maximum".into());
        }
        let (original, source) = self.read(&self.name)?;
        if source != base {
            return Err(CONFLICT.into());
        }
        let meta = original.metadata().map_err(|e| e.to_string())?;
        if meta.nlink() != 1
            || meta.mode() & 0o6000 != 0
            || meta.uid() != unsafe { libc::geteuid() }
            || meta.permissions().readonly()
        {
            return Err("Fichier protégé ou lié · écriture refusée".into());
        }
        let _lock = open(&self.dir, &self.name, libc::O_WRONLY)?;
        original
            .try_lock()
            .map_err(|_| "Fichier en cours d’utilisation")?;
        static N: AtomicU64 = AtomicU64::new(0);
        let tmp = format!(
            ".uh-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        );
        let name = CString::new(tmp.clone()).unwrap();
        let mut file = open(
            &self.dir,
            &name,
            libc::O_CREAT | libc::O_EXCL | libc::O_WRONLY,
        )?;
        let mut preserve = false;
        let result = (|| -> Result<(), String> {
            file.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
            if unsafe {
                libc::fcopyfile(
                    original.as_raw_fd(),
                    file.as_raw_fd(),
                    std::ptr::null_mut(),
                    libc::COPYFILE_METADATA,
                )
            } != 0
            {
                return Err(err());
            }
            file.sync_all().map_err(|e| e.to_string())?;
            let check = |entry: &CString| {
                self.read(entry).is_ok_and(|(f, s)| {
                    s == base
                        && f.metadata().is_ok_and(|m| {
                            m.ino() == meta.ino()
                                && m.dev() == meta.dev()
                                && m.mode() == meta.mode()
                        })
                })
            };
            if !check(&self.name) {
                return Err(CONFLICT.into());
            }
            at_exchange();
            self.swap(&name)?;
            preserve = true;
            // A writer may have replaced the file after the last check. Never unlink
            // a displaced version we did not expect; put it back if ours is still live.
            if !check(&name) {
                let ours = self.read(&self.name).is_ok_and(|(f, s)| {
                    s == text
                        && f.metadata()
                            .ok()
                            .zip(file.metadata().ok())
                            .is_some_and(|(a, b)| a.ino() == b.ino())
                });
                if ours && self.swap(&name).is_ok() {
                    return Err(format!("{CONFLICT} Copie : {tmp}"));
                }
                return Err(format!(
                    "Conflit simultané · vérifier {tmp} avant de continuer"
                ));
            }
            preserve = false;
            Ok(())
        })();
        if !preserve {
            unsafe {
                libc::unlinkat(self.dir.as_raw_fd(), name.as_ptr(), 0);
            }
        }
        result
    }
}
pub fn load(root: &Path, rel: &Path) -> Result<String, String> {
    let t = Target::new(root, rel)?;
    t.read(&t.name).map(|p| p.1)
}
pub fn save(root: &Path, rel: &Path, base: &str, text: &str) -> Result<(), String> {
    Target::new(root, rel)?.commit(base, text, || {})
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };
    #[test]
    fn exchange_keeps_mode_and_detects_same_size_changes() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let p = Path::new("demo.rs");
        let f = r.join(p);
        fs::write(&f, "abc").unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o751)).unwrap();
        save(r, p, "abc", "déf\r\n").unwrap();
        assert_eq!(load(r, p).unwrap(), "déf\r\n");
        assert_eq!(fs::metadata(&f).unwrap().mode() & 0o777, 0o751);
        fs::write(&f, "xyz").unwrap();
        assert!(save(r, p, "abc", "new").is_err());
        assert_eq!(load(r, p).unwrap(), "xyz");
        assert_eq!(fs::read_dir(r).unwrap().count(), 1);
    }
    #[test]
    fn racing_writer_wins() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        let p = Path::new("code");
        fs::write(r.join(p), "base").unwrap();
        let target = Target::new(r, p).unwrap();
        assert!(
            target
                .commit("base", "draft", || fs::write(r.join(p), "agent").unwrap())
                .is_err()
        );
        assert_eq!(load(r, p).unwrap(), "agent");
    }
    #[test]
    fn no_traversal_or_links() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        fs::write(r.join("a"), "ok").unwrap();
        symlink(r, r.join("link")).unwrap();
        symlink("a", r.join("b")).unwrap();
        for p in ["link/a", "b", "../a", "/tmp/a", ".git/config"] {
            assert!(save(r, Path::new(p), "ok", "bad").is_err());
        }
        assert_eq!(load(r, Path::new("a")).unwrap(), "ok");
    }
}
