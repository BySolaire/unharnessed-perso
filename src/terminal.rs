//! One interactive PTY per conversation, started only on explicit request.
use super::*;
use alacritty_terminal::{
    Term,
    event::{Event as Signal, EventListener},
    grid::{Dimensions, Scroll},
    term::{TermMode, cell::Flags, test::TermSize},
    vte::ansi::{Color, CursorShape, Processor},
};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    process::Command,
    sync::mpsc::{SyncSender, TryRecvError, sync_channel},
};
#[derive(Clone, Copy, PartialEq)]
struct Size(u16, u16);
impl Size {
    fn raw(self) -> libc::winsize {
        libc::winsize {
            ws_row: self.1,
            ws_col: self.0,
            ws_xpixel: 0,
            ws_ypixel: 0,
        }
    }
    fn dims(self) -> TermSize {
        TermSize::new(self.0 as usize, self.1 as usize)
    }
}
enum Action {
    Text(String),
    Size(Size),
}
struct Sink(SyncSender<Action>);
impl EventListener for Sink {
    fn send_event(&self, e: Signal) {
        if let Signal::PtyWrite(s) = e {
            let _ = self.0.try_send(Action::Text(s));
        }
    }
}
fn shell(
    root: PathBuf,
    size: Size,
    input: Receiver<Action>,
    out: &SyncSender<Vec<u8>>,
) -> io::Result<()> {
    let (mut a, mut b) = (-1, -1);
    let mut ws = size.raw();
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
                        let ws = sz.raw();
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
pub struct Terminal {
    grid: Term<Sink>,
    parser: Processor,
    rx: Receiver<Vec<u8>>,
    tx: SyncSender<Action>,
    pub focus: FocusHandle,
    ended: bool,
    wheel: f32,
    full: bool,
}
impl Terminal {
    pub fn running(&self) -> bool {
        !self.ended
    }
    pub fn start(root: PathBuf, cx: &mut App) -> Entity<Self> {
        let (tx, rx) = sync_channel(256);
        let (output, events) = sync_channel(24);
        let dim = Size(60, 12);
        std::thread::spawn(move || {
            if let Err(e) = shell(root, dim, rx, &output) {
                let _ = output.send(format!("\r\n{e}\r\n").into_bytes());
            }
        });
        cx.new(|cx| Self {
            grid: Term::new(Default::default(), &dim.dims(), Sink(tx.clone())),
            parser: Processor::new(),
            rx: events,
            tx,
            focus: cx.focus_handle(),
            ended: false,
            wheel: 0.,
            full: false,
        })
    }
    pub fn poll(&mut self, cx: &mut Context<Self>) -> bool {
        if self.ended {
            return false;
        }
        let mut changed = false;
        for _ in 0..8 {
            match self.rx.try_recv() {
                Ok(data) => {
                    self.parser.advance(&mut self.grid, &data);
                    changed = true
                }
                Err(TryRecvError::Disconnected) => {
                    self.ended = true;
                    changed = true;
                    break;
                }
                Err(_) => break,
            }
        }
        if changed {
            cx.notify()
        }
        changed
    }
    pub fn key(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let k = key.key.as_str();
        let m = key.modifiers;
        if (m.platform && k != "v") || (m.control && k == "`") {
            return false;
        }
        if self.ended {
            return true;
        }
        let text = if m.platform {
            let Some(s) = cx.read_from_clipboard().and_then(|i| i.text()) else {
                return true;
            };
            if s.len() > 65536 {
                self.full = true;
                cx.notify();
                return true;
            }
            let s = s.replace(['\x1b', '\0'], "");
            if self.grid.mode().contains(TermMode::BRACKETED_PASTE) {
                format!("\x1b[200~{s}\x1b[201~")
            } else {
                s.replace(['\n', '\r'], " ")
            }
        } else if m.control && k.len() == 1 && k.is_ascii() {
            ((k.as_bytes()[0] & 31) as char).to_string()
        } else {
            match k {
                "enter" => "\r".into(),
                "backspace" => "\x7f".into(),
                "tab" => "\t".into(),
                "space" => " ".into(),
                "escape" => "\x1b".into(),
                "delete" => "\x1b[3~".into(),
                "pageup" => "\x1b[5~".into(),
                "pagedown" => "\x1b[6~".into(),
                "up" | "down" | "left" | "right" | "home" | "end" => format!(
                    "\x1b{}{}",
                    if self.grid.mode().contains(TermMode::APP_CURSOR) {
                        "O"
                    } else {
                        "["
                    },
                    match k {
                        "up" => "A",
                        "down" => "B",
                        "right" => "C",
                        "left" => "D",
                        "home" => "H",
                        _ => "F",
                    }
                ),
                _ => key.key_char.clone().unwrap_or_default(),
            }
        };
        self.grid.scroll_display(Scroll::Bottom);
        self.full = self.tx.try_send(Action::Text(text)).is_err();
        cx.notify();
        true
    }
    fn draw(&mut self, b: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        let font = font("Menlo");
        let run = TextRun {
            font,
            len: 1,
            color: rgb(0xdcdce1).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let cw = w
            .text_system()
            .shape_line("M".into(), px(12.), &[run.clone()], None)
            .width;
        let ch = px(18.);
        let dim = Size(
            (f32::from(b.size.width) / f32::from(cw)).clamp(10., 512.) as u16,
            (f32::from(b.size.height) / 18.).clamp(2., 128.) as u16,
        );
        if (self.grid.columns(), self.grid.screen_lines()) != (dim.0 as usize, dim.1 as usize) {
            self.grid.resize(dim.dims());
            let _ = self.tx.try_send(Action::Size(dim));
        }
        let data = self.grid.renderable_content();
        let focused = self.focus.is_focused(w);
        let cursor = data.cursor;
        let offset = data.display_offset as i32;
        w.paint_layer(b, |w| {
            for item in data.display_iter {
                let p = item.point;
                let cell = item.cell;
                let origin =
                    b.origin + point(cw * p.column.0 as f32, ch * (p.line.0 + offset) as f32);
                let mut fg = ink(cell.fg, 0xdedee3);
                let mut bg = ink(cell.bg, 0x0d1116);
                if cell.flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg)
                }
                if bg != 0x0d1116 {
                    w.paint_quad(fill(Bounds::new(origin, size(cw, ch)), rgb(bg)))
                }
                if cell.c != ' '
                    && !cell
                        .flags
                        .intersects(Flags::HIDDEN | Flags::WIDE_CHAR_SPACER)
                {
                    let mut s = cell.c.to_string();
                    if let Some(extra) = cell.zerowidth() {
                        s.extend(extra.iter().take(8));
                    }
                    let len = s.len();
                    let line = w.text_system().shape_line(
                        s.into(),
                        px(12.),
                        &[TextRun {
                            len,
                            color: rgb(fg).into(),
                            ..run.clone()
                        }],
                        None,
                    );
                    let _ = line.paint(origin, ch, w, cx);
                }
                if p == cursor.point
                    && cursor.shape != CursorShape::Hidden
                    && focused
                    && !self.ended
                {
                    w.paint_quad(fill(Bounds::new(origin, size(px(2.), ch)), rgb(ICE)))
                }
            }
        });
    }
    fn copy_screen(&self, cx: &mut App) {
        let mut s = String::new();
        let mut line = String::new();
        for cell in self.grid.renderable_content().display_iter {
            if cell.point.column.0 == 0 && !line.is_empty() {
                s.push_str(line.trim_end());
                s.push('\n');
                line.clear()
            }
            if !cell
                .flags
                .intersects(Flags::HIDDEN | Flags::WIDE_CHAR_SPACER)
            {
                line.push(cell.c)
            }
        }
        s.push_str(line.trim_end());
        cx.write_to_clipboard(ClipboardItem::new_string(s.trim_end().to_string()))
    }
}
fn ink(color: Color, default: u32) -> u32 {
    let i = match color {
        Color::Spec(c) => return ((c.r as u32) << 16) | ((c.g as u32) << 8) | c.b as u32,
        Color::Named(n) => n as u32,
        Color::Indexed(i) => i as u32,
    };
    match i {
        0..=15 => [
            0x0e1115, 0xf09a99, 0x90dcb9, 0xecc087, 0x94baff, 0xd5a9ef, ICE, 0xdddddf, 0x8c8c95,
            0xffacab, 0xa0eac9, 0xffd69a, 0xb2caff, 0xe2befa, 0xa3e7ff, 0xffffff,
        ][i as usize],
        16..=231 => {
            let v = i - 16;
            let ch = |n: u32| if n == 0 { 0 } else { 55 + 40 * n };
            ch(v / 36) * 65536 + ch(v / 6 % 6) * 256 + ch(v % 6)
        }
        232..=255 => (8 + (i - 232) * 10) * 0x10101,
        _ => default,
    }
}
impl Render for Terminal {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ent = cx.entity();
        let focused = self.focus.is_focused(w);
        col()
            .size_full()
            .overflow_hidden()
            .bg(rgb(0x0d1116))
            .rounded_lg()
            .track_focus(&self.focus)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    w.focus(&s.focus);
                    cx.notify()
                }),
            )
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                s.wheel += f32::from(e.delta.pixel_delta(px(18.)).y);
                let lines = (s.wheel / 18.) as i32;
                s.wheel -= lines as f32 * 18.;
                s.grid.scroll_display(Scroll::Delta(lines));
                cx.stop_propagation();
                cx.notify()
            }))
            .child(
                row()
                    .px_2()
                    .gap_1()
                    .h(px(32.))
                    .flex_shrink_0()
                    .bg(rgb(0x192028))
                    .child(ui::icon("term", 15.))
                    .child(
                        label(if self.ended {
                            "Session terminée"
                        } else if self.full {
                            "Saisie trop longue"
                        } else {
                            "zsh"
                        })
                        .text_color(rgb(if focused { ICE } else { 0xbababd }))
                        .flex_1(),
                    )
                    .child(
                        ui::action("copy", "Copier l’écran")
                            .on_click(cx.listener(|s, _, _, cx| s.copy_screen(cx))),
                    )
                    .child(
                        ui::action("expand6", "Agrandir ou réduire")
                            .on_click(|_, w, cx| w.dispatch_action(Box::new(ZoomTerm), cx)),
                    )
                    .child(
                        ui::action("hide6", "Masquer le terminal")
                            .on_click(|_, w, cx| w.dispatch_action(Box::new(ToggleTerm), cx)),
                    ),
            )
            .child(
                div().p_2().flex_1().min_h_0().overflow_hidden().child(
                    canvas(
                        |_, _, _| (),
                        move |b, _, w, cx| ent.update(cx, |v, cx| v.draw(b, w, cx)),
                    )
                    .size_full(),
                ),
            )
    }
}
impl Desk {
    pub fn terminal_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Context<Self>) {
        if self.tour.is_some() || self.settings.is_some() || self.overlay.is_some() {
            return;
        }
        let Some(c) = self.chats.get_mut(self.index) else {
            return;
        };
        if c.browsing || !c.show_dock || !c.dock.term_open {
            return;
        }
        let Some(t) = &c.dock.terminal else { return };
        if t.read(cx).focus.is_focused(w) && t.update(cx, |v, cx| v.key(k, cx)) {
            cx.stop_propagation();
            w.prevent_default()
        }
    }
    pub fn toggle_term(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.chats.get_mut(self.index) else {
            return;
        };
        if c.browsing || c.dormant || self.overlay.is_some() {
            return;
        }
        let show = !c.show_dock || !c.dock.term_open;
        if show {
            if !c.show_dock {
                c.reload()
            }
            c.show_dock = true;
            c.dock.choosing = false;
            c.dock.wide = true;
            if c.dock.terminal.as_ref().is_none_or(|t| t.read(cx).ended) {
                c.dock.terminal = Some(Terminal::start(c.path.clone(), cx))
            }
            w.focus(&c.dock.terminal.as_ref().unwrap().read(cx).focus)
        } else {
            w.focus(&c.editor.focus_handle(cx));
            c.dock.zoom = false
        }
        c.dock.term_open = show;
        cx.notify()
    }
}
