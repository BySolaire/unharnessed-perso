//! zsh in a pseudoterminal.
use super::{Action, Size};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    path::PathBuf,
    process::Command,
    sync::mpsc::{Receiver, SyncSender, TryRecvError},
};
fn raw(size: Size) -> libc::winsize {
    libc::winsize {
        ws_row: size.1,
        ws_col: size.0,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}
pub fn shell(
    root: PathBuf,
    size: Size,
    input: Receiver<Action>,
    out: &SyncSender<Vec<u8>>,
) -> io::Result<()> {
    let (mut a, mut b) = (-1, -1);
    let mut ws = raw(size);
    // SAFETY: openpty writes two distinct owned descriptors and reads the winsize.
    if unsafe {
        libc::openpty(
            &mut a,
            &mut b,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut ws,
        )
    } == -1
    {
        return Err(io::Error::last_os_error());
    }
    let (mut master, slave) = unsafe { (File::from_raw_fd(a), File::from_raw_fd(b)) };
    for fd in [a, b] {
        if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    if unsafe { libc::fcntl(a, libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut cmd = Command::new("/bin/zsh");
    cmd.args(["-il"])
        .current_dir(root)
        .env("TERM", "xterm-256color")
        .env("COLORTERM", "truecolor")
        .env("TERM_PROGRAM", "Unharnessed Perso")
        .stdin(slave.try_clone()?)
        .stdout(slave.try_clone()?)
        .stderr(slave);
    // Executed between fork and exec: only async-signal-safe syscalls.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    drop(cmd);
    let result = (|| -> io::Result<()> {
        let mut buf = [0; 8192];
        let mut bytes = vec![];
        let mut pos = 0;
        loop {
            if pos == bytes.len() {
                match input.try_recv() {
                    Ok(Action::Size(sz)) => {
                        let ws = raw(sz);
                        unsafe {
                            libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ as _, &ws);
                        }
                    }
                    Ok(Action::Text(t)) => {
                        bytes = t.into_bytes();
                        pos = 0
                    }
                    Err(TryRecvError::Disconnected) => break,
                    Err(_) => (),
                }
            }
            if pos < bytes.len() {
                match master.write(&bytes[pos..]) {
                    Ok(n) => pos += n,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => (),
                    Err(e) => return Err(e),
                }
            }
            match master.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if out.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if child.try_wait()?.is_some() {
                        break;
                    }
                    let mut poll = libc::pollfd {
                        fd: a,
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    unsafe {
                        libc::poll(&mut poll, 1, 10);
                    }
                }
                Err(e) if e.raw_os_error() == Some(libc::EIO) => break,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    })();
    drop(master);
    if child.try_wait()?.is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}
