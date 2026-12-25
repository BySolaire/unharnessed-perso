//! Images and files from the macOS clipboard. GPUI only reads text when a text
//! type is present and does not expose Finder files, so read the pasteboard here.
#[cfg(windows)]
#[path = "windows/clipboard.rs"]
mod native;
use crate::sys::Careful;
#[cfg(windows)]
pub use native::read;
#[cfg(target_os = "macos")]
use objc2::{AnyThread, rc::Retained};
#[cfg(target_os = "macos")]
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSPasteboard, NSPasteboardTypeFileURL,
    NSPasteboardTypePNG, NSPasteboardTypeString, NSPasteboardTypeTIFF,
};
#[cfg(target_os = "macos")]
use objc2_foundation::{NSData, NSDictionary, NSString, NSURL};
use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Providers refuse large images. Re-encode above this size.
const HEAVY: usize = 3 * 1024 * 1024 + 512 * 1024;
const KEEP: Duration = Duration::from_secs(7 * 24 * 3600);

pub enum Content {
    Files(Vec<PathBuf>),
    Image(Vec<u8>, &'static str),
}

/// Files first, then an image. Text wins over an image: spreadsheets and word
/// processors publish a picture next to the text the user wants to paste.
#[cfg(target_os = "macos")]
pub fn read() -> Option<Content> {
    read_from(&NSPasteboard::generalPasteboard())
}
#[cfg(target_os = "macos")]
fn read_from(board: &NSPasteboard) -> Option<Content> {
    // SAFETY: AppKit's own immutable type constants.
    let (url, text, png, tiff) = unsafe {
        (
            NSPasteboardTypeFileURL,
            NSPasteboardTypeString,
            NSPasteboardTypePNG,
            NSPasteboardTypeTIFF,
        )
    };
    let files: Vec<PathBuf> = board
        .pasteboardItems()
        .into_iter()
        .flat_map(|items| items.to_vec())
        .filter_map(|item| item.stringForType(url))
        .filter_map(|s| NSURL::URLWithString(&s)?.path())
        .map(|p| PathBuf::from(p.to_string()))
        .filter(|p| p.is_file())
        .collect();
    if !files.is_empty() {
        return Some(Content::Files(files));
    }
    if board.stringForType(text).is_some_and(|s| s.length() > 0) {
        return None;
    }
    if let Some(data) = board.dataForType(png) {
        return light(data, true);
    }
    if let Some(data) = board.dataForType(&NSString::from_str("public.jpeg")) {
        return Some(Content::Image(data.to_vec(), "jpg"));
    }
    light(board.dataForType(tiff)?, false)
}

#[cfg(target_os = "macos")]
fn encode(data: &NSData, kind: NSBitmapImageFileType) -> Option<Vec<u8>> {
    let rep: Retained<NSBitmapImageRep> =
        NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), data)?;
    // SAFETY: an empty property dictionary has no value of a wrong type.
    unsafe { rep.representationUsingType_properties(kind, &NSDictionary::new()) }
        .map(|d| d.to_vec())
}
#[cfg(target_os = "macos")]
fn light(data: Retained<NSData>, png: bool) -> Option<Content> {
    let bytes = if png {
        data.to_vec()
    } else {
        encode(&data, NSBitmapImageFileType::PNG)?
    };
    if bytes.len() > HEAVY
        && let Some(small) = encode(&data, NSBitmapImageFileType::JPEG)
        && small.len() < bytes.len()
    {
        return Some(Content::Image(small, "jpg"));
    }
    Some(Content::Image(bytes, "png"))
}

pub fn store(dir: &Path, bytes: &[u8], ext: &str) -> io::Result<PathBuf> {
    let dir = dir.join("pasted");
    fs::create_dir_all(&dir)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let path = dir.join(format!("Image collée {stamp}.{ext}"));
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .private()
        .open(&path)?
        .write_all(bytes)?;
    Ok(path)
}

/// Pasted images are only needed until they are sent.
pub fn prune(dir: &Path) {
    for file in fs::read_dir(dir.join("pasted"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let old = file
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > KEEP));
        if old && file.file_type().is_ok_and(|t| t.is_file()) {
            let _ = fs::remove_file(file.path());
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    // 2 x 1 PNG: one red and one blue pixel.
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR4nGP4zwAE/wEHAAH/4iOeWQAAAABJRU5ErkJggg==";
    #[cfg(target_os = "macos")]
    /// A private pasteboard: the user's own clipboard is never touched.
    #[test]
    fn images_files_and_text_have_a_fixed_priority() {
        use base64::Engine;
        let png = base64::engine::general_purpose::STANDARD
            .decode(PNG)
            .unwrap();
        let data = NSData::with_bytes(&png);
        let tiff = encode(&data, NSBitmapImageFileType::TIFF).unwrap();
        let board = NSPasteboard::pasteboardWithUniqueName();
        // SAFETY: AppKit's own immutable type constants.
        let (p, t, s, u) = unsafe {
            (
                NSPasteboardTypePNG,
                NSPasteboardTypeTIFF,
                NSPasteboardTypeString,
                NSPasteboardTypeFileURL,
            )
        };
        board.clearContents();
        assert!(read_from(&board).is_none());
        assert!(board.setData_forType(Some(&data), p));
        assert!(matches!(read_from(&board), Some(Content::Image(b, "png")) if b == png));
        // Some apps only publish TIFF: it becomes a PNG every provider accepts.
        board.clearContents();
        board.setData_forType(Some(&NSData::with_bytes(&tiff)), t);
        assert!(
            matches!(read_from(&board), Some(Content::Image(b, "png")) if b.starts_with(b"\x89PNG"))
        );
        board.setString_forType(&NSString::from_str("tableur"), s);
        assert!(read_from(&board).is_none());
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("été 1.txt");
        fs::write(&file, "x").unwrap();
        let url = NSURL::fileURLWithPath(&NSString::from_str(file.to_str().unwrap()));
        board.setString_forType(&url.absoluteString().unwrap(), u);
        // AppKit may return the accents in decomposed form.
        assert!(
            matches!(read_from(&board), Some(Content::Files(f)) if f.len() == 1 && fs::read(&f[0]).unwrap() == b"x")
        );
        board.clearContents();
    }
    #[test]
    fn pasted_images_are_private_and_never_overwritten() {
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = store(dir.path(), b"abc", "png").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"abc");
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        prune(dir.path());
        assert!(path.is_file());
    }
}
