//! Whether the digits of the current keyboard layout need Shift, as on a French
//! AZERTY, and what their keys type without it.
use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MapVirtualKeyW, VkKeyScanW};

pub fn shifted() -> bool {
    // SAFETY: no pointer is involved. The high byte holds the modifiers, 1 is Shift.
    let key = unsafe { VkKeyScanW(u16::from(b'1')) };
    key != -1 && key >> 8 == 1
}
/// The characters of the keys 1 to 9 when digits need Shift: `&`, `é`, `"`…
/// `Ctrl` with the key alone must reach the tab, as it does on a QWERTY.
pub fn plain() -> Vec<(usize, char)> {
    if !shifted() {
        return vec![];
    }
    (1..=9usize)
        .filter_map(|n| {
            // SAFETY: no pointer is involved. The high word flags dead keys.
            let typed = unsafe { MapVirtualKeyW(0x30 + n as u32, MAPVK_VK_TO_CHAR) };
            let c = char::from_u32(typed & 0xffff)?;
            (typed >> 16 == 0 && !c.is_control() && !c.is_ascii_digit()).then_some((n, c))
        })
        .collect()
}
