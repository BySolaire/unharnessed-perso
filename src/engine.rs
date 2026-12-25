//! The CLI shipped inside the app, with `uv`, so that nothing else has to be
//! installed. It prepares its own Python once, while the app is already usable.
use super::*;
use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

/// `engine/` holds `cli/` and `uv/`, as unpacked from their own releases.
fn folder() -> Option<&'static Path> {
    static DIR: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
        let app = std::env::current_exe().ok()?;
        let app = app.parent()?;
        let dir = if sys::WINDOWS {
            app.join("engine")
        } else {
            app.parent()?.join("Resources").join("engine")
        };
        dir.join("cli").join(sys::CLI).is_file().then_some(dir)
    });
    DIR.as_deref()
}
pub fn cli() -> Option<PathBuf> {
    folder().map(|d| d.join("cli").join(sys::CLI))
}
/// Searched last: the user's own `uv` keeps its place.
pub fn tools() -> Option<PathBuf> {
    folder().map(|d| d.join("uv"))
}
/// Whether the CLI in use is the one of the app.
pub fn used() -> bool {
    cli().is_some_and(|c| setup::binary() == Some(c))
}
/// A CLI rebuilds the Python environment of any other version, even while that
/// one is running. This one has its own; accounts and sessions stay shared.
pub fn isolate(command: &mut Command, binary: &Path) {
    if cli().is_none_or(|c| c != binary) {
        return;
    }
    command.env_remove("UNHARNESSED_PACKAGE_DIR");
    if std::env::var_os("UNHARNESSED_KERNEL_VENV").is_none()
        && let Some(home) = sys::home()
    {
        let own = home.join(".unharnessed").join("perso").join("kernel-venv");
        command.env("UNHARNESSED_KERNEL_VENV", own);
    }
    // Python writes what it compiles next to its sources. Those of the CLI are in
    // the app: on macOS a single new file there breaks its signature.
    if std::env::var_os("PYTHONPYCACHEPREFIX").is_none()
        && let Some(home) = sys::home()
    {
        let cache = home.join(".unharnessed").join("perso").join("pycache");
        command.env("PYTHONPYCACHEPREFIX", cache);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Idle,
    /// Only once the CLI says that there is something to build.
    Building,
    Ready,
    Failed(String),
}
static STATE: Mutex<State> = Mutex::new(State::Idle);
static BUSY: AtomicBool = AtomicBool::new(false);
static NEWS: AtomicBool = AtomicBool::new(false);
pub fn state() -> State {
    STATE.lock().map(|s| s.clone()).unwrap_or_default()
}
/// The state has just changed: what shows it can be drawn again.
pub fn changed() -> bool {
    NEWS.swap(false, Relaxed)
}
fn report(state: State) {
    if let Ok(mut now) = STATE.lock()
        && *now != state
    {
        *now = state;
        NEWS.store(true, Relaxed);
    }
}
/// Ask the CLI to check its Python, and to build it when needed. An agent that
/// starts meanwhile waits for the same build.
pub fn prepare() {
    if !used() || BUSY.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        report(match build() {
            Ok(()) => State::Ready,
            Err(e) => State::Failed(e),
        });
        BUSY.store(false, Relaxed);
    });
}
fn build() -> Result<(), String> {
    let binary = cli().ok_or("Moteur introuvable")?;
    let mut command = sys::command(&binary);
    isolate(&mut command, &binary);
    let mut child = command
        .arg("--unharnessed-bootstrap")
        .env("PATH", cli::search_path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut said = String::new();
    for line in BufReader::new(child.stderr.take().ok_or("Sortie absente")?).lines() {
        let Ok(line) = line else { break };
        if line.contains("setting up") {
            report(State::Building);
        }
        said.push_str(&line);
        said.push('\n');
    }
    if child.wait().is_ok_and(|s| s.success()) {
        return Ok(());
    }
    eprintln!("Préparation de Python : {said}");
    Err(reason(&said).into())
}
fn reason(said: &str) -> &'static str {
    // The CLI ends every failure with the same advice, which speaks of a network.
    let said = said.split("First-time setup").next().unwrap_or(said);
    let low = said.to_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| low.contains(w));
    if any(&["no space left", "not enough space", "os error 112"]) {
        "Espace disque insuffisant."
    } else if any(&["dns", "connect", "network", "timed out", "sending request"]) {
        "Connexion à Internet nécessaire la première fois."
    } else {
        "Python n’a pas pu être préparé."
    }
}
/// One short line for the places that show it. Nothing when all is well.
pub fn notice() -> Option<(String, bool)> {
    match state() {
        State::Building => Some(("Préparation de Python · une seule fois".into(), false)),
        State::Failed(why) => Some((why, true)),
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::{cli, isolate, reason};
    use std::{path::Path, process::Command};
    #[test]
    fn a_cli_of_the_user_is_left_alone() {
        assert_eq!(cli(), None);
        let mut c = Command::new("x");
        isolate(&mut c, Path::new("/ailleurs/unharnessed"));
        assert_eq!(c.get_envs().count(), 0);
    }
    #[test]
    fn failures_say_what_to_do() {
        let e = "error: Failed to fetch: https://pypi.org/simple\n error sending request";
        assert!(reason(e).contains("Internet"));
        assert!(reason("No space left on device (os error 28)").contains("disque"));
        assert!(reason("panic\nFirst-time setup needs internet, network").contains("Python"));
    }
}
