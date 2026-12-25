//! The Unharnessed process behind every agent. No other command is ever used.
use crate::{
    access::Access,
    agent::{Input, Saved},
    sys,
};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{LazyLock, mpsc::Sender},
    thread,
};

/// How to start one agent. Empty values keep the defaults of the CLI.
#[derive(Clone, Debug, Default)]
pub struct Launch {
    /// `["provider","model"]`, as listed by the CLI.
    pub model: String,
    pub effort: String,
    pub instructions: String,
    pub resume: Option<Saved>,
    pub access: Access,
}
impl Launch {
    /// Flags rather than settings: a role must not change the user's defaults.
    pub fn arguments(&self) -> Vec<String> {
        let mut args = vec!["--mode".to_owned(), "acp".into()];
        if let Ok([provider, model]) = serde_json::from_str::<[String; 2]>(&self.model) {
            args.extend(["--provider".into(), provider, "--model".into(), model]);
        }
        if !self.effort.is_empty() {
            args.extend(["--thinking".into(), self.effort.clone()]);
        }
        let instructions = format!("{}{}", self.instructions, self.access.brief());
        if !instructions.is_empty() {
            args.extend(["--append-system-prompt".into(), instructions]);
        }
        args
    }
}

/// One child process with line-delimited JSON on both sides.
pub struct Link {
    child: Child,
    pipe: ChildStdin,
}
impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
/// On Windows an app already gets the whole PATH of the user.
#[cfg(windows)]
static SHELL_PATH: LazyLock<Option<String>> = LazyLock::new(|| None);
/// An app opened from the Finder gets a minimal PATH, without the user's tools
/// such as `cargo` or `node`. Ask their login shell once.
#[cfg(unix)]
static SHELL_PATH: LazyLock<Option<String>> = LazyLock::new(|| {
    const MARK: &str = "__uh_path__";
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let (tx, rx) = std::sync::mpsc::channel();
    let mut child = Command::new(shell)
        .args(["-ilc", &format!("printf '{MARK}%s{MARK}' \"$PATH\"")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    thread::spawn(move || {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut out, &mut text);
        let _ = tx.send(text);
    });
    // A startup file that waits for input must not block every agent.
    let text = rx.recv_timeout(std::time::Duration::from_secs(4)).ok();
    let _ = child.kill();
    let _ = child.wait();
    text?
        .split(MARK)
        .nth(1)
        .filter(|p| p.contains('/'))
        .map(str::to_owned)
});
/// Called at launch so that the first agent does not wait for the shell.
pub fn warm_up() {
    thread::spawn(|| LazyLock::force(&SHELL_PATH).is_some());
}
pub fn search_path() -> std::ffi::OsString {
    let own = std::env::var_os("PATH").unwrap_or_default();
    let shell = SHELL_PATH.as_deref().unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let paths = sys::tools()
        .into_iter()
        .chain(std::env::split_paths(shell))
        .chain(std::env::split_paths(&own))
        .chain(crate::engine::tools())
        .filter(|p| !p.as_os_str().is_empty() && seen.insert(p.clone()));
    // Only a folder with a separator in its name cannot be joined.
    std::env::join_paths(paths).unwrap_or(own)
}
impl Link {
    pub fn open(mut command: Command, dir: &Path, reader: Sender<Input>) -> std::io::Result<Self> {
        let mut child = command
            .env("PATH", search_path())
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let out = child.stdout.take().unwrap();
        let pipe = child.stdin.take().unwrap();
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str(&line)
                    && reader.send(Input::Packet(v)).is_err()
                {
                    return;
                }
            }
            let _ = reader.send(Input::Closed);
        });
        Ok(Self { child, pipe })
    }
    pub fn write(&mut self, v: Value) -> std::io::Result<()> {
        writeln!(self.pipe, "{v}")
    }
}
#[cfg(test)]
mod tests {
    use super::Launch;
    #[test]
    fn only_known_values_become_flags() {
        assert_eq!(Launch::default().arguments(), ["--mode", "acp"]);
        let l = Launch {
            model: r#"["openai-codex","gpt-6"]"#.into(),
            effort: "low".into(),
            ..Default::default()
        };
        assert_eq!(
            l.arguments()[2..],
            [
                "--provider",
                "openai-codex",
                "--model",
                "gpt-6",
                "--thinking",
                "low"
            ]
        );
        let odd = Launch {
            model: "gpt".into(),
            ..Default::default()
        };
        assert_eq!(odd.arguments().len(), 2);
    }
}
