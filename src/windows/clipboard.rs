//! Files and images from the Windows clipboard.
use super::{Content, HEAVY};
use image::{DynamicImage, ImageFormat, codecs::bmp::BmpDecoder};
use std::{io::Cursor, path::PathBuf};
use windows::{
    Win32::{
        Foundation::HGLOBAL,
        System::{
            DataExchange::{
                CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
                RegisterClipboardFormatW,
            },
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT},
        },
        UI::Shell::{DragQueryFileW, HDROP},
    },
    core::{PCWSTR, w},
};

struct Open;
impl Open {
    /// Another program may hold the clipboard for a moment.
    fn new() -> Option<Self> {
        for _ in 0..5 {
            // SAFETY: closed exactly once, when this value is dropped.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Self);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    }
    fn has(&self, format: u32) -> bool {
        unsafe { IsClipboardFormatAvailable(format) }.is_ok()
    }
    fn bytes(&self, format: u32) -> Option<Vec<u8>> {
        if format == 0 || !self.has(format) {
            return None;
        }
        // SAFETY: the clipboard is open and owns the block, which stays locked
        // while exactly its own size is copied.
        unsafe {
            let block = HGLOBAL(GetClipboardData(format).ok()?.0);
            let from = GlobalLock(block) as *const u8;
            if from.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(from, GlobalSize(block)).to_vec();
            let _ = GlobalUnlock(block);
            Some(bytes)
        }
    }
    fn files(&self) -> Vec<PathBuf> {
        let format = u32::from(CF_HDROP.0);
        if !self.has(format) {
            return vec![];
        }
        // SAFETY: the clipboard is open and keeps this list; each buffer has the
        // length that was asked for, and its final zero.
        unsafe {
            let Ok(list) = GetClipboardData(format) else {
                return vec![];
            };
            let list = HDROP(list.0);
            (0..DragQueryFileW(list, u32::MAX, None))
                .filter_map(|i| {
                    let mut name = vec![0; DragQueryFileW(list, i, None) as usize + 1];
                    let n = DragQueryFileW(list, i, Some(&mut name)) as usize;
                    use std::os::windows::ffi::OsStringExt;
                    (n > 0).then(|| std::ffi::OsString::from_wide(&name[..n]).into())
                })
                .collect()
        }
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}
fn named(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}
fn encode(image: &DynamicImage, format: ImageFormat) -> Option<Vec<u8>> {
    let mut out = Cursor::new(vec![]);
    if format == ImageFormat::Jpeg {
        // JPEG has no transparency.
        DynamicImage::from(image.to_rgb8()).write_to(&mut out, format)
    } else {
        image.write_to(&mut out, format)
    }
    .ok()?;
    Some(out.into_inner())
}
fn light(png: Vec<u8>) -> Content {
    if png.len() > HEAVY
        && let Ok(image) = image::load_from_memory(&png)
        && let Some(small) = encode(&image, ImageFormat::Jpeg)
        && small.len() < png.len()
    {
        return Content::Image(small, "jpg");
    }
    Content::Image(png, "png")
}
/// Screenshots and older programs publish a bitmap without its file header.
fn bitmap(raw: Vec<u8>) -> Option<Vec<u8>> {
    let decoder = BmpDecoder::new_without_file_header(Cursor::new(raw)).ok()?;
    encode(&DynamicImage::from_decoder(decoder).ok()?, ImageFormat::Png)
}
/// Same order as on macOS: files, then text, which the editor pastes itself.
pub fn read() -> Option<Content> {
    let board = Open::new()?;
    let files: Vec<_> = board.files().into_iter().filter(|p| p.is_file()).collect();
    if !files.is_empty() {
        return Some(Content::Files(files));
    }
    if board.has(CF_UNICODETEXT.0.into()) {
        return None;
    }
    let png = board.bytes(named(w!("PNG")));
    if let Some(png) = png.filter(|b| b.starts_with(b"\x89PNG")) {
        return Some(light(png));
    }
    let jpeg = board.bytes(named(w!("JFIF")));
    if let Some(jpeg) = jpeg.filter(|b| b.starts_with(b"\xff\xd8")) {
        return Some(Content::Image(jpeg, "jpg"));
    }
    let raw = board.bytes(CF_DIB.0.into())?;
    drop(board);
    Some(light(bitmap(raw)?))
}
#[cfg(test)]
mod tests {
    use super::bitmap;
    #[test]
    fn a_bare_bitmap_becomes_a_png() {
        // One blue pixel: a BITMAPINFOHEADER, then BGR and its padding.
        let mut raw = vec![40, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 24, 0];
        raw.resize(40, 0);
        raw.extend([255, 0, 0, 0]);
        let png = bitmap(raw).unwrap();
        let image = image::load_from_memory(&png).unwrap().to_rgb8();
        assert_eq!(image.get_pixel(0, 0).0, [0, 0, 255]);
    }
}
