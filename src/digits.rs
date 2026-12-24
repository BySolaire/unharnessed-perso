//! Whether the digits of the current keyboard layout need Shift, as on a French
//! AZERTY. The layout itself is read: its name says little ("French - numerical"
//! also types `&` first).
use std::ffi::c_void;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *const c_void;
    fn TISGetInputSourceProperty(source: *const c_void, key: *const c_void) -> *const c_void;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        key: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead: *mut u32,
        max: usize,
        len: *mut usize,
        text: *mut u16,
    ) -> i32;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataGetBytePtr(data: *const c_void) -> *const c_void;
    fn CFRelease(object: *const c_void);
}
/// Virtual key of `1` on every Apple keyboard.
const ONE: u16 = 18;
const SHIFT: u32 = 2;

/// Call from the main thread, like every text input source function.
pub fn shifted() -> bool {
    // SAFETY: the source is owned here and released once; its property is only
    // borrowed while it lives; the buffer length is passed along.
    unsafe {
        let source = TISCopyCurrentKeyboardLayoutInputSource();
        if source.is_null() {
            return false;
        }
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let typed = |modifiers| {
            let (mut dead, mut len, mut text) = (0, 0, [0u16; 4]);
            let layout = CFDataGetBytePtr(data);
            let kind = LMGetKbdType().into();
            let out = text.as_mut_ptr();
            let err = UCKeyTranslate(
                layout, ONE, 0, modifiers, kind, 1, &mut dead, 4, &mut len, out,
            );
            err == 0 && len == 1 && text[0] == u16::from(b'1')
        };
        let shifted = !data.is_null() && !typed(0) && typed(SHIFT);
        CFRelease(source);
        shifted
    }
}
