//! Small calls to Windows: the taskbar, notifications, preferences, the mouse.
use gpui::{Pixels, Point, Window, point, px};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::{
    Data::Xml::Dom::XmlDocument,
    UI::{
        Notifications::{ToastNotification, ToastNotificationManager},
        ViewManagement::UISettings,
    },
    Win32::{
        Foundation::{CloseHandle, HWND, POINT},
        Graphics::Gdi::ScreenToClient,
        System::{
            Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW},
            Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
        },
        UI::{
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
                SendInput, VIRTUAL_KEY, VK_H, VK_LWIN,
            },
            Shell::SetCurrentProcessExplicitAppUserModelID,
            WindowsAndMessaging::{
                FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GetCursorPos,
                GetSystemMetrics, SM_SHUTTINGDOWN,
            },
        },
    },
    core::{HSTRING, w},
};

const ID: windows::core::PCWSTR = w!("local.unharnessed.desktop.perso");
static WINDOW: AtomicIsize = AtomicIsize::new(0);

fn handle(w: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(w).ok()?.as_raw() {
        RawWindowHandle::Win32(raw) => Some(HWND(raw.hwnd.get() as _)),
        _ => None,
    }
}
/// Called once, when the only window opens.
pub fn opened(w: &Window) {
    if let Some(h) = handle(w) {
        WINDOW.store(h.0 as isize, Ordering::Relaxed);
    }
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(ID) };
    // The installer waits until this name is gone: it lives as long as the process.
    let _ = unsafe { CreateMutexW(None, false, w!("UnharnessedPersoApp")) };
}
/// Whether an installer of this app is at work.
pub fn setup_running() -> bool {
    // SAFETY: a constant name; the handle is closed at once.
    unsafe {
        OpenMutexW(
            SYNCHRONIZATION_SYNCHRONIZE,
            false,
            w!("UnharnessedPersoSetup"),
        )
        .is_ok_and(|h| CloseHandle(h).is_ok())
    }
}
/// Windows is shutting down or signing out: no time to install anything.
pub fn closing_session() -> bool {
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}
/// Flash the taskbar button until the window comes back to the front.
pub fn attention() {
    let window = WINDOW.load(Ordering::Relaxed);
    if window == 0 {
        return;
    }
    let info = FLASHWINFO {
        cbSize: size_of::<FLASHWINFO>() as u32,
        hwnd: HWND(window as _),
        dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
        uCount: 3,
        dwTimeout: 0,
    };
    // SAFETY: a stale window handle only makes the call fail.
    let _ = unsafe { FlashWindowEx(&info) };
}
/// Windows shows a notification only for an app whose name it knows.
pub fn notify(body: &str) -> windows::core::Result<()> {
    let name: Vec<u16> = "Unharnessed Perso\0".encode_utf16().collect();
    // SAFETY: the size is the one of the buffer, in bytes, with its final zero.
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Classes\AppUserModelId\local.unharnessed.desktop.perso"),
            w!("DisplayName"),
            REG_SZ.0,
            Some(name.as_ptr().cast()),
            size_of_val(name.as_slice()) as u32,
        )
        .ok()?;
    }
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>Unharnessed Perso</text><text>{body}</text></binding></visual></toast>"
    )))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    let id = unsafe { ID.to_hstring() };
    ToastNotificationManager::CreateToastNotifierWithId(&id)?.Show(&toast)
}
/// Opaque surfaces, then reduced motion, as set in Windows.
pub fn preferences() -> (bool, bool) {
    let Ok(settings) = UISettings::new() else {
        return (false, false);
    };
    (
        settings.AdvancedEffectsEnabled().is_ok_and(|on| !on),
        settings.AnimationsEnabled().is_ok_and(|on| !on),
    )
}
/// The mouse relative to the window, even when it is outside.
pub fn pointer(w: &Window) -> Option<Point<Pixels>> {
    let mut at = POINT::default();
    // SAFETY: the window is live and the point belongs to this function.
    unsafe {
        GetCursorPos(&mut at).ok()?;
        ScreenToClient(handle(w)?, &mut at).ok().ok()?;
    }
    let scale = w.scale_factor();
    Some(point(px(at.x as f32 / scale), px(at.y as f32 / scale)))
}
/// Windows writes by voice in any text field: Win + H opens it.
pub fn dictate() {
    let key = |key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let down = KEYBD_EVENT_FLAGS(0);
    let keys = [
        key(VK_LWIN, down),
        key(VK_H, down),
        key(VK_H, KEYEVENTF_KEYUP),
        key(VK_LWIN, KEYEVENTF_KEYUP),
    ];
    // SAFETY: four complete keyboard events, each key released.
    unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
}
