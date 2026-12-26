//! New versions, found on GitHub and installed without getting in the way. They
//! arrive in the background, wait for a click or for the app to close, and are
//! refused unless they carry the signature of this project: a stolen account or a
//! changed file is not enough.
use super::*;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::Path,
    process::Stdio,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
// Only a test build may look elsewhere, with a key of its own.
const FEED: &str = match option_env!("UH_UPDATE_FEED") {
    Some(v) => v,
    None => "https://api.github.com/repos/BySolaire/unharnessed-perso/releases?per_page=15",
};
const FILES: &str = match option_env!("UH_UPDATE_FILES") {
    Some(v) => v,
    None => "https://github.com/BySolaire/unharnessed-perso/releases/download",
};
const KEY: &str = match option_env!("UH_UPDATE_KEY") {
    Some(v) => v,
    None => include_str!("../packaging/update.pub"),
};
/// Signed with the manifest, so that no other signature can ever stand for it.
const PURPOSE: &[u8] = b"unharnessed-perso-update-v1\n";
const LIST: &str = "update.json";
const LARGEST: u64 = 400 * 1024 * 1024;
const FIRST: Duration = Duration::from_secs(if cfg!(feature = "update-test") { 2 } else { 25 });
const EVERY: Duration = Duration::from_secs(5 * 3600);
#[cfg(windows)]
const SYSTEM: &str = "windows-x64";
#[cfg(target_os = "macos")]
const SYSTEM: &str = "macos-arm64";
#[cfg(target_os = "macos")]
const APP: &str = "Unharnessed Perso.app";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Package {
    name: String,
    size: u64,
    sha256: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Manifest {
    version: String,
    notes: Vec<String>,
    files: HashMap<String, Package>,
}
type Version = (u32, u32, u32);
fn version(text: &str) -> Option<Version> {
    let mut parts = text.split('.').map(|p| {
        let plain = !p.is_empty() && p.len() < 7 && p.bytes().all(|b| b.is_ascii_digit());
        plain.then(|| p.parse().ok()).flatten()
    });
    let found = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(found)
}
/// Older or equal versions are never offered, even with a valid signature.
fn newer(text: &str) -> bool {
    version(text) > version(CURRENT)
}
fn check(bytes: &[u8], signature: &str, key: &str) -> Result<Manifest, String> {
    let decode = |t: &str| base64::engine::general_purpose::STANDARD.decode(t.trim());
    let bad = "Signature de mise à jour refusée";
    let (key, signature) = (
        decode(key).map_err(|_| bad)?,
        decode(signature).map_err(|_| bad)?,
    );
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(&[PURPOSE, bytes].concat(), &signature)
        .map_err(|_| bad)?;
    let m: Manifest = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let safe = |n: &str| {
        !n.starts_with('.')
            && n.len() < 120
            && n.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    let fine = version(&m.version).is_some()
        && m.files
            .values()
            .all(|p| safe(&p.name) && p.size <= LARGEST && p.sha256.len() == 64);
    fine.then_some(m)
        .ok_or_else(|| "Mise à jour mal formée".into())
}
fn digest(path: &Path) -> Option<(u64, String)> {
    let mut file = fs::File::open(path).ok()?;
    let mut sum = ring::digest::Context::new(&ring::digest::SHA256);
    let (mut buf, mut size) = (vec![0; 256 * 1024], 0);
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        sum.update(&buf[..n]);
        size += n as u64;
    }
    let sum = sum.finish();
    let hex = sum.as_ref().iter().map(|b| format!("{b:02x}"));
    Some((size, hex.collect()))
}
fn intact(path: &Path, p: &Package) -> bool {
    digest(path).is_some_and(|(size, sum)| size == p.size && sum.eq_ignore_ascii_case(&p.sha256))
}
/// The newest release that comes with a manifest, as listed by GitHub.
fn latest(releases: &serde_json::Value) -> Option<String> {
    let has = |r: &serde_json::Value, name: &str| {
        let assets = r["assets"].as_array();
        assets.is_some_and(|a| a.iter().any(|x| x["name"] == name))
    };
    let found = releases.as_array()?.iter().filter(|r| r["draft"] != true);
    found
        .filter(|r| has(r, LIST) && has(r, "update.json.sig"))
        .filter_map(|r| Some(r["tag_name"].as_str()?.strip_prefix('v')?.to_owned()))
        .filter(|v| version(v).is_some())
        .max_by_key(|v| version(v))
}
/// With the system's own `curl`, without cookies or any identifier.
fn fetch(url: &str, to: &Path, cap: u64) -> Result<(), String> {
    let only = if FEED.starts_with("http://127.0.0.1") {
        "=http"
    } else {
        "=https"
    };
    let ok = sys::command(links::curl())
        .args(["-q", "-fsSL", "--proto", only, "--proto-redir", only])
        .args(["--max-redirs", "5", "--connect-timeout", "20"])
        .args(["--speed-limit", "500", "--speed-time", "60", "--retry", "2"])
        .args([
            "-A",
            "Unharnessed-Perso",
            "--max-filesize",
            &cap.to_string(),
        ])
        .arg("-o")
        .arg(to)
        .args(["--url", url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let size = to.metadata().map_or(0, |m| m.len());
    if ok && size <= cap {
        return Ok(());
    }
    let _ = fs::remove_file(to);
    Err("Téléchargement interrompu".into())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Idle,
    Loading,
    /// Checked and unpacked: only the exchange is left.
    Ready,
    /// This copy of the app cannot replace itself: offer the page instead.
    Manual,
    /// Just installed.
    Fresh,
}
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub stage: Stage,
    pub version: String,
    pub notes: Vec<String>,
    #[cfg_attr(not(windows), allow(dead_code))]
    package: Option<Package>,
}
static STATUS: Mutex<Option<Status>> = Mutex::new(None);
static NEWS: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
/// The user's setting: without it, nothing is looked up.
static ALLOWED: AtomicBool = AtomicBool::new(true);
/// Open the app again after this exchange.
static REOPEN: AtomicBool = AtomicBool::new(false);
pub fn status() -> Status {
    let known = STATUS.lock().ok().and_then(|s| s.clone());
    known.unwrap_or_default()
}
fn report(status: Status) {
    if let Ok(mut now) = STATUS.lock() {
        *now = Some(status);
        NEWS.store(true, Relaxed);
    }
}
pub fn changed() -> bool {
    NEWS.swap(false, Relaxed)
}
pub fn allow(on: bool) {
    ALLOWED.store(on, Relaxed)
}
/// A build from the sources never replaces itself.
pub fn able() -> bool {
    !cfg!(debug_assertions)
}
fn folder() -> Option<PathBuf> {
    Some(workspace::directory()?.join("updates"))
}
/// What this version did, read by the next one.
#[derive(Serialize, Deserialize)]
struct Applied {
    version: String,
    notes: Vec<String>,
}
fn refused(dir: &Path, version: &str) -> bool {
    fs::read_to_string(dir.join("refused")).is_ok_and(|v| v.trim() == version)
}
/// Called once the window is there: this version works.
pub fn start(allowed: bool) {
    allow(allowed);
    if !able() {
        return;
    }
    if let Some(dir) = folder() {
        let _ = fs::create_dir_all(&dir);
        settle(&dir);
    }
    std::thread::spawn(|| {
        std::thread::sleep(FIRST);
        loop {
            if ALLOWED.load(Relaxed) {
                look()
            }
            std::thread::sleep(EVERY);
        }
    });
}
fn settle(dir: &Path) {
    let note = dir.join("applied.json");
    if let Ok(raw) = fs::read(&note)
        && let Ok(done) = serde_json::from_slice::<Applied>(&raw)
    {
        if done.version == CURRENT {
            let _ = fs::write(dir.join(format!("started-{CURRENT}")), "");
            report(Status {
                stage: Stage::Fresh,
                version: done.version,
                notes: done.notes,
                package: None,
            });
        } else {
            // It did not take, or it was put back: never insist by itself.
            let _ = fs::write(dir.join("refused"), &done.version);
        }
    }
    let _ = fs::remove_file(note);
    let dir = dir.to_owned();
    std::thread::spawn(move || {
        // The version that was replaced stays until this one has proved itself.
        std::thread::sleep(Duration::from_secs(90));
        for old in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = old.file_name().to_string_lossy().into_owned();
            if version(&name).is_some() && !newer(&name) {
                let _ = fs::remove_dir_all(old.path());
            } else if name.starts_with("started-") && !name.ends_with(CURRENT) {
                let _ = fs::remove_file(old.path());
            }
        }
    });
}
/// Look now, from the settings or from time to time.
pub fn look() {
    if !able() || BUSY.swap(true, Relaxed) {
        return;
    }
    let before = status();
    if before.stage == Stage::Idle {
        report(Status {
            stage: Stage::Loading,
            ..Default::default()
        });
    }
    let found = search().unwrap_or_else(|e| {
        eprintln!("Mise à jour : {e}");
        None
    });
    match found {
        Some(found) => report(found),
        None if status().stage == Stage::Loading => report(Status::default()),
        None => {}
    }
    BUSY.store(false, Relaxed);
}
pub fn look_soon() {
    std::thread::spawn(look);
}
fn search() -> Result<Option<Status>, String> {
    let dir = folder().ok_or("Aucun dossier de préférences")?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let list = dir.join("releases.json");
    fetch(FEED, &list, 4 * 1024 * 1024)?;
    let raw = fs::read(&list).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&list);
    let releases = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    let Some(found) = latest(&releases).filter(|v| newer(v)) else {
        return Ok(None);
    };
    let now = status();
    if now.stage == Stage::Ready && now.version == found {
        return Ok(None);
    }
    let work = dir.join(&found);
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let (json, sig) = (work.join(LIST), work.join("update.json.sig"));
    fetch(&format!("{FILES}/v{found}/{LIST}"), &json, 64 * 1024)?;
    fetch(&format!("{FILES}/v{found}/update.json.sig"), &sig, 1024)?;
    let text = fs::read_to_string(&sig).map_err(|e| e.to_string())?;
    let bytes = fs::read(&json).map_err(|e| e.to_string())?;
    let manifest = check(&bytes, &text, KEY)?;
    if manifest.version != found {
        return Err("La version signée n’est pas celle annoncée".into());
    }
    let Some(package) = manifest.files.get(SYSTEM).cloned() else {
        return Ok(None);
    };
    let mut status = Status {
        stage: Stage::Manual,
        version: found.clone(),
        notes: manifest.notes,
        package: Some(package.clone()),
    };
    if refused(&dir, &found) || installed().is_none() {
        return Ok(Some(status));
    }
    let file = work.join(&package.name);
    if !intact(&file, &package) {
        let part = work.join("part");
        let url = format!("{FILES}/v{found}/{}", package.name);
        fetch(&url, &part, package.size)?;
        if !intact(&part, &package) {
            let _ = fs::remove_file(&part);
            return Err("Le fichier reçu n’est pas celui qui a été signé".into());
        }
        fs::rename(&part, &file).map_err(|e| e.to_string())?;
    }
    if unpack(&work, &file, &found)? {
        status.stage = Stage::Ready;
    }
    Ok(Some(status))
}

// ---- macOS: the whole app is exchanged in one step, the old one is kept aside.
/// The app on disk, when it may be replaced.
#[cfg(target_os = "macos")]
fn installed() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.ancestors().nth(3)?.to_owned();
    // macOS runs an app that was never moved from a read-only copy.
    let moved = !app
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation");
    let place = app.parent()?;
    let own = tempfile::Builder::new()
        .prefix(".uh-essai-")
        .tempfile_in(place)
        .is_ok();
    (moved && own && app.extension().is_some_and(|e| e == "app")).then_some(app)
}
#[cfg(target_os = "macos")]
fn unpack(work: &Path, file: &Path, version: &str) -> Result<bool, String> {
    use std::os::unix::fs::MetadataExt;
    let run = |program: &str, args: &[&std::ffi::OsStr]| {
        let mut c = sys::command(program);
        let out = c.args(args).stdin(Stdio::null()).output();
        out.ok().filter(|o| o.status.success())
    };
    let stage = work.join("app");
    let app = stage.join(APP);
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    run(
        "/usr/bin/ditto",
        &["-x".as_ref(), "-k".as_ref(), file.as_ref(), stage.as_ref()],
    )
    .ok_or("Archive illisible")?;
    run(
        "/usr/bin/codesign",
        &[
            "--verify".as_ref(),
            "--deep".as_ref(),
            "--strict".as_ref(),
            app.as_ref(),
        ],
    )
    .ok_or("App incomplète")?;
    let plist = app.join("Contents/Info.plist");
    for (key, wanted) in [
        ("CFBundleShortVersionString", version),
        ("CFBundleIdentifier", "local.unharnessed.desktop.perso"),
    ] {
        let args = ["-extract", key, "raw", "-o", "-"].map(std::ffi::OsStr::new);
        let args = [&args[..], &[plist.as_ref()]].concat();
        let said = run("/usr/bin/plutil", &args).ok_or("App illisible")?;
        if String::from_utf8_lossy(&said.stdout).trim() != wanted {
            return Err("L’app reçue n’est pas celle attendue".into());
        }
    }
    let _ = fs::remove_file(file);
    // One step is only possible on one volume.
    let device = |p: &Path| p.metadata().map(|m| m.dev()).ok();
    Ok(installed().is_some_and(|here| device(&here) == device(&app)))
}
#[cfg(target_os = "macos")]
fn exchange(a: &Path, b: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let name = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes());
    let (a, b) = (name(a)?, name(b)?);
    // SAFETY: two NUL-terminated paths that outlive the call.
    match unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}
/// Waits for this process to end, opens the app, and puts the old one back when
/// the new one never shows its window.
#[cfg(target_os = "macos")]
const HELPER: &str = r#"
pid=$1 app=$2 old=$3 dir=$4 mark=$5
i=0; while kill -0 "$pid" 2>/dev/null && [ $i -lt 150 ]; do sleep 0.2; i=$((i+1)); done
start() {
  if [ -n "$UH_PERSO_STATE_DIR" ]; then /usr/bin/open --env UH_PERSO_STATE_DIR="$UH_PERSO_STATE_DIR" "$app"
  else /usr/bin/open "$app"; fi
}
start
[ -n "$old" ] || exit 0
i=0; while [ ! -e "$mark" ] && [ $i -lt 90 ]; do sleep 0.5; i=$((i+1)); done
[ -e "$mark" ] && exit 0
/usr/bin/pgrep -f "$app/Contents/MacOS/" >/dev/null && exit 0
mv "$app" "$dir/echec.app" && mv "$old" "$app" && start
"#;
#[cfg(target_os = "macos")]
fn install(work: &Path, _: &Status, reopen: bool) -> Result<(), String> {
    let app = installed().ok_or("L’app ne peut pas être remplacée ici")?;
    let next = work.join("app").join(APP);
    if !next.is_dir() {
        return Err("Mise à jour absente".into());
    }
    exchange(&next, &app).map_err(|e| e.to_string())?;
    if reopen {
        open_later(&app, Some((&next, work)))
    }
    Ok(())
}
#[cfg(target_os = "macos")]
fn open_later(app: &Path, old: Option<(&Path, &Path)>) {
    use std::os::unix::process::CommandExt;
    let version = old.and_then(|(_, work)| work.file_name());
    let version = version.unwrap_or_default().to_string_lossy();
    let mark = folder().unwrap_or_default();
    let mark = mark.join(format!("started-{version}"));
    let _ = fs::remove_file(&mark);
    let empty = Path::new("");
    let (old, work) = old.unwrap_or((empty, empty));
    let _ = sys::command("/bin/sh")
        .args(["-c", HELPER, "uh-update"])
        .arg(std::process::id().to_string())
        .args([app, old, work, &mark])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
}
#[cfg(target_os = "macos")]
fn reopen() {
    if let Some(app) = std::env::current_exe()
        .ok()
        .and_then(|e| e.ancestors().nth(3).map(Path::to_owned))
    {
        open_later(&app, None)
    }
}

// ---- Windows: the installer of the new version does it, once this one is closed.
#[cfg(windows)]
fn installed() -> Option<PathBuf> {
    let app = std::env::current_exe().ok()?.parent()?.to_owned();
    app.join("unins000.exe").is_file().then_some(app)
}
#[cfg(windows)]
fn unpack(_: &Path, _: &Path, _: &str) -> Result<bool, String> {
    Ok(true)
}
#[cfg(windows)]
fn install(work: &Path, status: &Status, reopen: bool) -> Result<(), String> {
    if native::closing_session() {
        return Err("Windows s’arrête".into());
    }
    let package = status.package.as_ref().ok_or("Mise à jour absente")?;
    let file = work.join(&package.name);
    // It has waited on the disk since it was checked.
    if !intact(&file, package) {
        return Err("Mise à jour absente ou modifiée".into());
    }
    let mut setup = sys::command(&file);
    setup.args(["/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE=1"]);
    // 1 opens the app in front. 2 opens it behind what is being used instead, and
    // the installer stays out of the way too.
    setup.args(match reopen {
        true if native::hand_over() => ["/SILENT", "/REOPEN=1"],
        true => ["/VERYSILENT", "/REOPEN=2"],
        false => ["/VERYSILENT", "/REOPEN=0"],
    });
    setup.stdin(Stdio::null()).stdout(Stdio::null());
    setup.spawn().map(drop).map_err(|e| e.to_string())
}
#[cfg(windows)]
fn reopen() {
    if let Ok(app) = std::env::current_exe() {
        let _ = sys::command(app).spawn();
    }
}

/// The very last thing this version does. Nothing here can lose any work: it has
/// been saved, and the agents are over.
pub fn finish() {
    let again = REOPEN.load(Relaxed);
    let status = status();
    let Some(dir) = folder().filter(|_| able() && status.stage == Stage::Ready) else {
        return;
    };
    if !again && !ALLOWED.load(Relaxed) {
        return;
    }
    let done = Applied {
        version: status.version.clone(),
        notes: status.notes.clone(),
    };
    let note = dir.join("applied.json");
    let written = serde_json::to_vec(&done).map(|raw| fs::write(&note, raw));
    if !matches!(written, Ok(Ok(()))) {
        return;
    }
    if let Err(e) = install(&dir.join(&status.version), &status, again) {
        eprintln!("Mise à jour : {e}");
        if again {
            // The note is still there: the app says so when it opens again.
            reopen()
        } else {
            let _ = fs::remove_file(note);
        }
    }
}

impl Desk {
    fn agents_busy(&self) -> bool {
        self.chats
            .iter()
            .any(|c| c.run.start.is_some() || c.queue.automatic())
    }
    /// A click on the button: at once when nothing runs, otherwise after the turn.
    pub fn update_now(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match status().stage {
            Stage::Ready if self.updating => self.updating = false,
            Stage::Ready => {
                self.updating = true;
                self.update_when_idle(w, cx)
            }
            Stage::Manual => cx.open_url(&format!(
                "https://github.com/BySolaire/unharnessed-perso/releases/tag/v{}",
                status().version
            )),
            Stage::Fresh => report(Status::default()),
            _ => {}
        }
        cx.notify()
    }
    pub fn update_when_idle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let wait = self.agents_busy() || self.confirming || self.closing_blocked();
        if !self.updating || wait || self.composing(cx) {
            return;
        }
        self.updating = false;
        // Unsaved files or an open terminal: the usual question comes first, and
        // the update follows whatever is decided there.
        REOPEN.store(true, Relaxed);
        if self.allow_quit(w, cx) {
            cx.quit()
        }
    }
    /// The same button, for the list of commands.
    pub fn update_command(&self) -> Option<String> {
        let s = status();
        match s.stage {
            Stage::Ready => Some(format!("Mettre à jour vers la {}", s.version)),
            Stage::Manual => Some(format!("Télécharger la version {}", s.version)),
            _ => None,
        }
    }
    /// The question was answered with "stay".
    pub fn update_later() {
        REOPEN.store(false, Relaxed)
    }
    fn update_words(&self) -> Option<(String, &'static str, String)> {
        let s = status();
        let news = s.notes.iter().map(|n| format!("• {n}"));
        let news = news.collect::<Vec<_>>().join("\n");
        let (text, icon, first) = match s.stage {
            Stage::Ready if self.updating => (
                "Dès la fin du tour…".into(),
                "refresh6",
                "Clique pour annuler. L’app se rouvrira à la fin.".into(),
            ),
            Stage::Ready => (
                "Mettre à jour".into(),
                "refresh6",
                format!(
                    "Version {} prête. L’app se ferme et se rouvre avec tes onglets et brouillons.",
                    s.version
                ),
            ),
            Stage::Manual => (
                format!("Version {} disponible", s.version),
                "external",
                "À installer depuis la page de téléchargement.".to_owned(),
            ),
            Stage::Fresh => (
                format!("À jour · {}", s.version),
                "check",
                "Mise à jour installée.".to_owned(),
            ),
            _ => return None,
        };
        let tip = if news.is_empty() {
            first
        } else {
            format!("{first}\n\n{news}")
        };
        Some((text, icon, tip))
    }
    /// One quiet line above the foot of the sidebar.
    pub fn update_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (text, icon, tip) = self.update_words()?;
        let fresh = status().stage == Stage::Fresh;
        Some(
            row()
                .id("update")
                .h(px(34.))
                .mx(px(2.))
                .mb(px(4.))
                .px(px(11.))
                .gap(px(9.))
                .flex_shrink_0()
                .rounded(px(10.))
                .cursor_pointer()
                .when(!fresh, |d| {
                    d.bg(rgba(0x86defc1c)).hover(|d| d.bg(rgba(0x86defc30)))
                })
                .when(fresh, |d| d.hover(|d| d.bg(rgba(0xffffff0d))))
                .child(ui::glyph(icon, 15., if fresh { DIM } else { ICE }))
                .child(
                    label(text)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .text_color(rgb(if fresh { DIM } else { ICE })),
                )
                .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(tip.clone())).into())
                .on_click(cx.listener(|s, _, w, cx| s.update_now(w, cx))),
        )
    }
    /// The same, on the rail, when the sidebar is hidden.
    pub fn update_icon(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (_, icon, tip) = self.update_words()?;
        (status().stage != Stage::Fresh).then(|| {
            row()
                .id("update-icon")
                .size(px(35.))
                .justify_center()
                .flex_shrink_0()
                .rounded(px(10.))
                .cursor_pointer()
                .bg(rgba(0x86defc1c))
                .hover(|d| d.bg(rgba(0x86defc30)))
                .child(ui::glyph(icon, 17., ICE))
                .tooltip(move |_, cx| cx.new(|_| navigation::PathTip(tip.clone())).into())
                .on_click(cx.listener(|s, _, w, cx| s.update_now(w, cx)))
        })
    }
}
#[cfg(test)]
mod tests {
    use super::{CURRENT, KEY, PURPOSE, check, digest, latest, newer, refused, version};
    use base64::{Engine, engine::general_purpose::STANDARD as B64};
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::json;
    fn pair(seed: u8) -> (Ed25519KeyPair, String) {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
        let public = B64.encode(pair.public_key().as_ref());
        (pair, public)
    }
    fn signed(pair: &Ed25519KeyPair, body: &[u8]) -> String {
        B64.encode(pair.sign(&[PURPOSE, body].concat()).as_ref())
    }
    fn body(name: &str) -> Vec<u8> {
        let file = json!({"name":name,"size":3,"sha256":"a".repeat(64)});
        json!({"version":"9.1.0","notes":["Été"],"files":{"macos-arm64":file}})
            .to_string()
            .into_bytes()
    }
    #[test]
    fn only_the_right_key_and_the_exact_bytes_pass() {
        let ((ours, public), (theirs, _)) = (pair(1), pair(2));
        let good = body("app.zip");
        let sig = signed(&ours, &good);
        assert_eq!(check(&good, &sig, &public).unwrap().version, "9.1.0");
        assert!(check(&body("autre.zip"), &sig, &public).is_err());
        assert!(check(&good, &signed(&theirs, &good), &public).is_err());
        // Signed by the same key, for something else.
        let raw = B64.encode(ours.sign(&good).as_ref());
        assert!(check(&good, &raw, &public).is_err());
        assert!(check(&good, "", &public).is_err());
        assert!(check(&good, &sig, KEY).is_err());
    }
    #[test]
    fn a_signed_name_can_never_leave_its_folder() {
        let (ours, public) = pair(1);
        for name in ["../a", "a/b", r"a\b", "C:a", ".a", "é"] {
            let b = body(name);
            assert!(check(&b, &signed(&ours, &b), &public).is_err(), "{name}");
        }
    }
    #[test]
    fn versions_only_go_forward() {
        assert!(version("2.10.0") > version("2.9.12"));
        for odd in [
            "",
            "2.1",
            "2.1.0.4",
            "2.1.x",
            "2.1.0-beta",
            "2..0",
            "../1.2.3",
        ] {
            assert_eq!(version(odd), None, "{odd}");
        }
        assert!(!newer(CURRENT) && !newer("0.9.0") && newer("999.0.0"));
    }
    #[test]
    fn the_newest_complete_release_wins_even_as_a_preview() {
        let r = |tag: &str, draft: bool, files: &[&str]| {
            let files: Vec<_> = files.iter().map(|n| json!({"name":n})).collect();
            json!({"tag_name":tag,"draft":draft,"prerelease":true,"assets":files})
        };
        let all = ["update.json", "update.json.sig"];
        let list = json!([
            r("v2.9.0", false, &all),
            r("v2.10.0", false, &all),
            r("v2.11.0", false, &["update.json"]),
            r("v2.12.0", true, &all),
            r("nightly", false, &all)
        ]);
        assert_eq!(latest(&list).as_deref(), Some("2.10.0"));
        assert_eq!(latest(&json!({"message":"rate limit"})), None);
    }
    #[test]
    fn files_are_measured_and_a_refused_version_is_remembered() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a");
        std::fs::write(&f, "abc").unwrap();
        let (size, sum) = digest(&f).unwrap();
        assert_eq!(size, 3);
        assert!(sum.starts_with("ba7816bf8f01cfea"));
        std::fs::write(d.path().join("refused"), "9.1.0").unwrap();
        assert!(refused(d.path(), "9.1.0") && !refused(d.path(), "9.2.0"));
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn both_versions_change_places_in_one_step() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("neuf.app"), d.path().join("vieux.app"));
        for (p, text) in [(&a, "neuf"), (&b, "vieux")] {
            std::fs::create_dir(p).unwrap();
            std::fs::write(p.join("v"), text).unwrap();
        }
        super::exchange(&a, &b).unwrap();
        assert_eq!(std::fs::read_to_string(b.join("v")).unwrap(), "neuf");
        assert_eq!(std::fs::read_to_string(a.join("v")).unwrap(), "vieux");
        assert!(super::exchange(&a, &d.path().join("absent")).is_err());
        assert!(a.is_dir());
    }
}
