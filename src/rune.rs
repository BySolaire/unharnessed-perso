//! Rune artwork only. Semantic names are local constants, never ACP input.
use super::*;

macro_rules! catalog {
    ($($key:literal $(=> $tone:literal)?),* $(,)?) => {
        pub fn load(key: &str) -> Option<&'static [u8]> {
            Some(match key {
                $( $key => include_bytes!(concat!("../assets/rune/",$key,".svg")),
                   $( $tone => include_bytes!(concat!("../assets/rune/",$tone,".svg")), )? )*
                _ => return None,
            })
        }
        fn tone(key: &'static str) -> &'static str {
            match key {
                $($( $key => $tone, )?)*
                _ => key,
            }
        }
        #[cfg(test)] const KEYS: &[&str] = &[$($key, $($tone,)?)*];
    }
}

catalog! {
    "sidebar" => "duo-sidebar",
    "dock" => "duo-dock",
    "history" => "duo-history",
    "new" => "duo-new",
    "folder" => "duo-folder",
    "home" => "duo-home",
    "up" => "duo-up",
    "plus" => "duo-plus",
    "copy" => "duo-copy",
    "down",
    "thread" => "duo-thread",
    "search" => "duo-search",
    "pin" => "duo-pin",
    "archive" => "duo-archive",
    "right",
    "rename" => "duo-rename",
    "check",
    "alert",
    "terminal",
    "close" => "duo-close",
    "term" => "duo-term",
    "hide6",
    "branch6" => "duo-branch6",
    "code6",
    "refresh6" => "duo-refresh6",
    "save6" => "duo-save6",
    "files6" => "duo-files6",
    "kernel6" => "duo-kernel6",
    "adjust" => "duo-adjust",
    "model7" => "duo-model7",
    "skill7" => "duo-skill7",
    "accounts" => "duo-accounts",
    "clip",
    "clock",
    "image",
    "monitor",
    "world",
    "swap",
    "layers",
    "shield",
    "back" => "duo-back",
    "jump",
    "logout",
    "login",
    "bolt",
    "book",
    "play",
    "pause",
    "external",
    "send",
    "stop",
    "fill-send",
    "fill-open",
    "fill-stop",
    "pixel-history",
    "pixel-search",
    "pixel-archive",
    "pixel-folder",
    "glass-history",
}

// Group hover uses the entire parent hitbox, including keyboard-selected rows and
// scrolling/clipping. Only the icon inherits the hover color, never sibling text.
pub const GROUP: &str = "rune-control";
pub fn control(key: &'static str, size: f32, ink: u32, selected: bool) -> Div {
    let target = tone(key);
    div()
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(ink))
        .group_hover(GROUP, |d| d.text_color(rgb(ICE)))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, cx| {
                    let ice: Hsla = rgb(ICE).into();
                    let active = selected || w.text_style().color == ice;
                    let t = w.with_global_id(key.into(), |id, w| {
                        w.with_element_state(id, |prev: Option<motion::Slide<150>>, w| {
                            let mut slide = prev.unwrap_or_default();
                            (slide.sample(active, w), slide)
                        })
                    });
                    let mut paint = |name: &'static str, color: Hsla| {
                        let _ = w.paint_svg(
                            bounds,
                            name.into(),
                            TransformationMatrix::unit(),
                            color,
                            cx,
                        );
                    };
                    if key == target {
                        let color = rgb(ink).blend(Rgba { a: t, ..rgb(ICE) });
                        paint(key, color.into());
                    } else {
                        let base: Hsla = rgb(ink).into();
                        if t < 1. {
                            paint(key, base.opacity(1. - t));
                        }
                        if t > 0. {
                            paint(target, ice.opacity(t));
                        }
                    }
                },
            )
            .size_full(),
        )
}

// Preserve internal color contrast; a GPUI svg() would only keep the alpha mask.
pub fn illustration(key: &'static str, fallback: &'static str, size: f32, ink: u32) -> Img {
    img(ImageSource::Resource(Resource::Embedded(key.into())))
        .size(px(size))
        .flex_shrink_0()
        .with_loading(move || ui::glyph(fallback, size, ink).into_any_element())
        .with_fallback(move || ui::glyph(fallback, size, ink).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::{KEYS, load, tone};
    #[test]
    fn assets_are_local_and_distinct() {
        let mut names = std::collections::HashSet::new();
        for &name in KEYS {
            assert!(names.insert(name));
            assert!(
                crate::icons::load(name).is_none(),
                "{name} overlaps brands or files"
            );
            let svg = std::str::from_utf8(load(name).unwrap()).unwrap();
            assert!(
                svg.starts_with("<svg ") && svg.contains("viewBox=") && svg.contains("Apache-2.0")
            );
            assert!(!svg.contains("href=") && !svg.contains("<script") && !svg.contains("<image"));
        }
        for key in [
            "mcp",
            "gemini-color",
            "glyph",
            "python",
            "../../rune/home",
            "https://foo",
        ] {
            assert!(load(key).is_none());
            assert_eq!(tone(key), key);
        }
    }
    #[test]
    fn paired_states_have_identical_metrics() {
        for key in [
            "home", "search", "folder", "thread", "branch6", "term", "sidebar", "dock", "adjust",
            "skill7", "files6", "kernel6", "accounts", "model7",
        ] {
            assert_ne!(key, tone(key));
            for k in [key, tone(key)] {
                let svg = std::str::from_utf8(load(k).unwrap()).unwrap();
                assert!(svg.contains(r#"viewBox="0 0 24 24""#), "{k}");
            }
        }
    }
}
