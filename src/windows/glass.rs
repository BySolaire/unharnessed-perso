//! There is no AppKit glass on Windows: the mat style draws every surface, and
//! the menu of a tab is the one of the app.
use super::*;
pub fn sync(_: &Window, _: look::Page, _: bool, _: bool) -> bool {
    false
}
pub fn anchor() -> impl IntoElement {
    div()
}
pub fn popup(_: &Desk, _: usize, _: Point<Pixels>, _: &Window) -> bool {
    false
}
pub fn choice(_: &Window) -> i32 {
    -1
}
