//! What macOS and Windows name differently: folders, programs, open flags, the
//! keyboard. Larger differences have their own file in `windows/`.
use gpui::Modifiers;
use std::{
    fs::OpenOptions,
    path::{Path, PathBuf},
    process::Command,
};

pub const WINDOWS: bool = cfg!(windows);
/// A fixed-width font that ships with the system.
pub const MONO: &str = if WINDOWS { "Consolas" } else { "Menlo" };
pub const CLI: &str = if WINDOWS {
    "unharnessed.exe"
} else {
    "unharnessed"
};

fn folder(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}
pub fn home() -> Option<PathBuf> {
    folder(if WINDOWS { "USERPROFILE" } else { "HOME" })
}
/// Where this app keeps its own state.
pub fn data() -> Option<PathBuf> {
    let base = if WINDOWS {
        folder("APPDATA")
    } else {
        home().map(|h| h.join("Library/Application Support"))
    };
    Some(base?.join("Unharnessed Perso"))
}
/// Usual install folders of command line tools, before PATH.
pub fn tools() -> Vec<PathBuf> {
    let mut out: Vec<_> = home().map(|h| h.join(".local/bin")).into_iter().collect();
    if WINDOWS {
        // `current` is the junction made by the CLI's own installer.
        out.extend(folder("LOCALAPPDATA").map(|d| d.join("unharnessed").join("current")));
    } else {
        out.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    out
}
/// A child process that never opens a console window of its own.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}
/// Without Apple's developer tools `/usr/bin/git` only opens a window that asks to
/// install them, at every call. Look first, and then never call it.
#[cfg(not(windows))]
pub fn git() -> &'static Path {
    static GIT: std::sync::LazyLock<&str> = std::sync::LazyLock::new(|| {
        let tools = Command::new("/usr/bin/xcode-select")
            .arg("-p")
            .output()
            .is_ok_and(|o| o.status.success());
        let own = ["/opt/homebrew/bin/git", "/usr/local/bin/git"];
        match own.into_iter().find(|p| Path::new(p).is_file()) {
            _ if tools => "/usr/bin/git",
            Some(own) => own,
            None => "/var/empty/git",
        }
    });
    Path::new(*GIT)
}
/// Always a full path: a bare name could be found in the project itself.
#[cfg(windows)]
pub fn git() -> &'static Path {
    static GIT: std::sync::LazyLock<PathBuf> = std::sync::LazyLock::new(|| {
        let usual = [
            folder("ProgramFiles").map(|p| p.join("Git")),
            folder("LOCALAPPDATA").map(|p| p.join("Programs").join("Git")),
        ];
        search("git.exe")
            .or_else(|| {
                let mut usual = usual.into_iter().flatten();
                usual.find_map(|p| Some(p.join("cmd").join("git.exe")).filter(|p| p.is_file()))
            })
            .unwrap_or_else(|| r"C:\Program Files\Git\cmd\git.exe".into())
    });
    &GIT
}
pub fn has_git() -> bool {
    git().is_file()
}
/// Git is only needed for the review and the branches: offered, never required.
pub fn get_git(cx: &mut gpui::App) {
    if WINDOWS {
        cx.open_url("https://git-scm.com/download/win");
    } else {
        let _ = Command::new("/usr/bin/xcode-select")
            .arg("--install")
            .spawn();
    }
}
/// A program in one of the absolute folders of PATH.
#[cfg(windows)]
pub fn search(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .find(|p| p.is_file())
}
/// A path printed by Git: raw bytes on macOS, UTF-8 on Windows.
pub fn path(raw: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        std::ffi::OsStr::from_bytes(raw).into()
    }
    #[cfg(windows)]
    {
        String::from_utf8_lossy(raw).into_owned().into()
    }
}
/// Paths typed or read in a message always use `/`.
pub fn slashed(path: &Path) -> String {
    let text = path.to_string_lossy();
    if WINDOWS {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}

pub trait Careful {
    /// Readable by its owner only. On Windows the profile folder already is.
    fn private(&mut self) -> &mut Self;
    /// Open a link itself, never what it points to. Check `is_file` after.
    fn no_follow(&mut self) -> &mut Self;
}
#[cfg(unix)]
impl Careful for OpenOptions {
    fn private(&mut self) -> &mut Self {
        std::os::unix::fs::OpenOptionsExt::mode(self, 0o600)
    }
    fn no_follow(&mut self) -> &mut Self {
        let flags = libc::O_NOFOLLOW | libc::O_NONBLOCK;
        std::os::unix::fs::OpenOptionsExt::custom_flags(self, flags)
    }
}
#[cfg(windows)]
impl Careful for OpenOptions {
    fn private(&mut self) -> &mut Self {
        self
    }
    fn no_follow(&mut self) -> &mut Self {
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        std::os::windows::fs::OpenOptionsExt::custom_flags(self, FILE_FLAG_OPEN_REPARSE_POINT)
    }
}

/// A Unix time on the clock of the user.
pub fn local(at: u64) -> Option<libc::tm> {
    let at: libc::time_t = at.try_into().ok()?;
    let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: both write the whole of the caller's own tm, unless they fail.
    unsafe {
        #[cfg(unix)]
        let done = !libc::localtime_r(&at, tm.as_mut_ptr()).is_null();
        #[cfg(windows)]
        let done = libc::localtime_s(tm.as_mut_ptr(), &at) == 0;
        done.then(|| tm.assume_init())
    }
}

/// Shortcuts are written for macOS: ⌘ is Ctrl on Windows.
pub fn keys(key: &str) -> String {
    if WINDOWS {
        key.replace("cmd-", "ctrl-")
    } else {
        key.into()
    }
}
/// On macOS a click with ⌃ is the secondary click. On Windows it is not.
pub fn context_click(m: &Modifiers) -> bool {
    !WINDOWS && m.control
}

/// The full path of a test folder, without links. Windows adds a `\\?\` prefix
/// that Git and many programs refuse as a working folder.
#[cfg(test)]
pub fn real(path: &Path) -> PathBuf {
    let full = path.canonicalize().unwrap();
    match full.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(short) if WINDOWS => short.into(),
        _ => full,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folders_are_absolute_and_git_is_never_searched_in_a_project() {
        assert!(home().is_some_and(|p| p.is_absolute()));
        assert!(data().is_some_and(|p| p.ends_with("Unharnessed Perso")));
        assert!(git().is_absolute());
        assert_eq!(slashed(&Path::new("src").join("a.rs")), "src/a.rs");
        assert_eq!(path("été/a b".as_bytes()), Path::new("été/a b"));
    }
    #[test]
    fn the_local_clock_is_a_real_date() {
        let t = local(1_767_268_800).unwrap();
        // Noon in UTC on 1 January 2026: the same day in every inhabited zone but the last.
        assert_eq!(t.tm_year, 126);
        assert!(t.tm_yday <= 1 && (0..24).contains(&t.tm_hour));
    }
}
