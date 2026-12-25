//! PowerShell in a Windows pseudoconsole (ConPTY), through alacritty.
use super::{Action, Size};
use crate::sys;
use alacritty_terminal::{
    event::{OnResize, WindowSize},
    tty::{self, EventedPty, EventedReadWrite, Options, Shell},
};
use std::{
    io::{self, Read, Write},
    path::PathBuf,
    sync::mpsc::{Receiver, SyncSender, TryRecvError},
    time::{Duration, Instant},
};

fn window(size: Size) -> WindowSize {
    WindowSize {
        num_cols: size.0,
        num_lines: size.1,
        cell_width: 1,
        cell_height: 1,
    }
}
/// PowerShell 7 when it is installed, otherwise the one of Windows.
fn program() -> String {
    let path = sys::search("pwsh.exe").unwrap_or_else(|| {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
    });
    // alacritty builds one command line and does not quote the program.
    format!("\"{}\"", path.display())
}
pub fn shell(
    root: PathBuf,
    size: Size,
    input: Receiver<Action>,
    out: &SyncSender<Vec<u8>>,
) -> io::Result<()> {
    let env = [
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        ("TERM_PROGRAM", "Unharnessed Perso"),
    ];
    let options = Options {
        shell: Some(Shell::new(program(), vec!["-NoLogo".into()])),
        working_directory: Some(root),
        drain_on_exit: true,
        env: env.map(|(k, v)| (k.into(), v.into())).into(),
        escape_args: true,
    };
    // Dropped at the end of this function: it closes the console and its shell.
    let mut pty = tty::new(&options, window(size), 0)?;
    let mut buf = [0; 8192];
    let mut bytes = vec![];
    let mut pos = 0;
    let mut ended: Option<Instant> = None;
    loop {
        let mut idle = true;
        if pos == bytes.len() {
            match input.try_recv() {
                Ok(Action::Size(size)) => pty.on_resize(window(size)),
                Ok(Action::Text(t)) => {
                    bytes = t.into_bytes();
                    pos = 0;
                }
                Err(TryRecvError::Disconnected) => return Ok(()),
                Err(TryRecvError::Empty) => (),
            }
        }
        // Zero means "not now" for both ends of these pipes, never an end.
        if pos < bytes.len() {
            let n = pty.writer().write(&bytes[pos..])?;
            pos += n;
            idle &= n == 0;
        }
        let n = pty.reader().read(&mut buf)?;
        if n > 0 {
            if out.send(buf[..n].to_vec()).is_err() {
                return Ok(());
            }
            idle = false;
        }
        if ended.is_none() && pty.next_child_event().is_some() {
            ended = Some(Instant::now());
        }
        // The last lines may still be on their way when the shell has ended.
        if idle && ended.is_some_and(|t| t.elapsed() > Duration::from_millis(200)) {
            return Ok(());
        }
        if idle {
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, sync_channel};
    #[test]
    fn a_command_runs_in_the_project_and_the_shell_ends() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("repere.txt"), "x").unwrap();
        let (tx, rx) = channel();
        let (out, seen) = sync_channel(4096);
        let root = dir.path().to_owned();
        let run = std::thread::spawn(move || shell(root, Size(100, 30), rx, &out));
        tx.send(Action::Size(Size(110, 32))).unwrap();
        tx.send(Action::Text("(Get-ChildItem).Name; exit\r".into()))
            .unwrap();
        let (mut text, start) = (vec![], Instant::now());
        while start.elapsed() < Duration::from_secs(60) {
            match seen.recv_timeout(Duration::from_secs(1)) {
                Ok(bytes) => {
                    // ConPTY asks where the cursor is before it goes on.
                    if bytes.windows(4).any(|b| b == b"\x1b[6n") {
                        tx.send(Action::Text("\x1b[1;1R".into())).unwrap();
                    }
                    text.extend(bytes)
                }
                Err(_) if run.is_finished() => break,
                Err(_) => (),
            }
        }
        let text = String::from_utf8_lossy(&text);
        assert!(text.contains("repere.txt"), "{text}");
        assert!(run.is_finished(), "{text}");
        run.join().unwrap().unwrap();
    }
}
