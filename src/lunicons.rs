//! Lunicons artwork only. Semantic names are local constants, never ACP input.
use super::*;

macro_rules! catalog {
    ($($key:literal = $art:literal $(=> $tone:literal)?),* $(,)?) => {
        pub fn load(key: &str) -> Option<&'static [u8]> {
            Some(match key {
                $( $key => include_bytes!(concat!("../assets/lunicons/",$art,".svg")),
                   $( $tone => include_bytes!(concat!("../assets/lunicons/",$tone,".svg")), )? )*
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

// Name in the app, icon at rest, then its two-tone version once pointed at or
// selected. Plain strokes only change colour: half of a cross would fade away.
catalog! {
    "sidebar" = "sidebar" => "sidebar-two-tone",
    "dock" = "sidebar-right" => "sidebar-right-two-tone",
    "history" = "history" => "history-two-tone",
    "new" = "message-plus" => "message-plus-two-tone",
    "compose" = "edit" => "edit-two-tone",
    "folder" = "folder" => "folder-two-tone",
    "files6" = "files" => "files-two-tone",
    "home" = "home-2" => "home-2-two-tone",
    "thread" = "message-text" => "message-text-two-tone",
    "search" = "search" => "search-two-tone",
    "pin" = "bookmark" => "bookmark-two-tone",
    "archive" = "archive" => "archive-two-tone",
    "rename" = "pencil" => "pencil-two-tone",
    "copy" = "copy" => "copy-two-tone",
    "term" = "terminal" => "terminal-two-tone",
    "branch6" = "branch" => "branch-two-tone",
    "save6" = "save" => "save-two-tone",
    "kernel6" = "cpu-2" => "cpu-2-two-tone",
    "adjust" = "sliders" => "sliders-two-tone",
    "model7" = "cube" => "cube-two-tone",
    "skill7" = "sparkles" => "sparkles-two-tone",
    "accounts" = "user-key" => "user-key-two-tone",
    "layers" = "layers" => "layers-two-tone",
    "image" = "image" => "image-two-tone",
    "clock" = "clock" => "clock-two-tone",
    "split" = "file-search" => "file-search-two-tone",
    "unread" = "message-unread" => "message-unread-two-tone",
    "read" = "message-check" => "message-check-two-tone",
    "later" = "alarm-clock" => "alarm-clock-two-tone",
    "roles" = "users" => "users-two-tone",
    "detach" = "picture-in-picture-2" => "picture-in-picture-2-two-tone",
    "reveal" = "folder-open" => "folder-open-two-tone",
    "trash" = "trash-2" => "trash-2-two-tone",
    "up" = "arrow-up",
    "back" = "arrow-left",
    "jump" = "arrow-down",
    "down" = "chevron-down",
    "right" = "chevron-right",
    "plus" = "plus",
    "close" = "x",
    "hide6" = "minus",
    "more" = "more-horizontal",
    "check" = "check",
    "checks" = "check-double",
    "refresh6" = "refresh",
    "swap" = "arrow-left-right",
    "external" = "external-link-2",
    "expand" = "fullscreen",
    "expand6" = "fullscreen",
    "shrink" = "fullscreen-exit",
    "compact" = "minimize",
    "filter" = "filter-2",
    "queue" = "list-plus",
    "send" = "send",
    "play" = "play",
    "pause" = "pause",
    "mic" = "mic",
    "clip" = "paperclip",
    "at" = "at-sign",
    "hash" = "hashtag",
    "slash" = "slash",
    "command-key" = "command",
    "code6" = "code",
    "terminal" = "terminal-2",
    "python" = "brand-python",
    "diff" = "plus-minus-square",
    "pull" = "pull-request",
    "alert" = "alert-circle",
    "question" = "help-circle",
    "block" = "ban",
    "offline" = "wifi-off",
    "shield" = "shield",
    "shield-off" = "shield-off",
    "key7" = "key",
    "login" = "log-in",
    "logout" = "log-out",
    "monitor" = "monitor",
    "chip" = "ai-chip",
    "world" = "globe",
    "book" = "book-open",
    "bolt" = "flash",
    "goal" = "target-arrow",
    "gauge" = "gauge",
    "star" = "star",
    "star-fill" = "star-solid",
    "effort" = "signal",
    "effort-low" = "signal-low-two-tone",
    "effort-mid" = "signal-medium-two-tone",
    "effort-high" = "signal-high-two-tone",
}

// Group hover uses the entire parent hitbox, including keyboard-selected rows and
// scrolling/clipping. Only the icon inherits the hover color, never sibling text.
pub const GROUP: &str = "icon-control";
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
            assert!(svg.starts_with("<svg ") && svg.contains(r#"viewBox="0 0 24 24""#));
            assert!(!svg.contains("href=") && !svg.contains("<script") && !svg.contains("<image"));
        }
        for key in [
            "mcp",
            "gemini-color",
            "glyph",
            "../../lunicons/home",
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
