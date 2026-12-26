//! Couleurs sRGB de la feuille de style Unharnessed.
pub const BG: u32 = 0x1a1a1b;
pub const RAISED: u32 = 0x222223;
pub const RAISED_2: u32 = 0x2a2a2c;
pub const TEXT: u32 = 0xececee;
pub const ACCENT: u32 = 0x86defc;
pub const ICE: u32 = 0xe4f8ff;
#[allow(dead_code)] // Site tokens kept together even when no provider icon needs them.
pub const AZURE: u32 = 0x3f9fec;
pub const DANGER: u32 = 0xffa3a3;
pub const CLAUDE: u32 = 0xd97757;

// sRGB interpolation for the website's soft and muted text on opaque surfaces.
pub const fn mix(fg: u32, bg: u32, pct: u32) -> u32 {
    const fn channel(a: u32, b: u32, p: u32) -> u32 {
        ((a & 255) * p + (b & 255) * (100 - p) + 50) / 100
    }
    channel(fg >> 16, bg >> 16, pct) << 16
        | channel(fg >> 8, bg >> 8, pct) << 8
        | channel(fg, bg, pct)
}
pub const SOFT: u32 = mix(TEXT, BG, 74);
pub const MUTED: u32 = mix(TEXT, BG, 56);
use super::*;
#[derive(Copy, Clone)]
pub struct Page {
    pub x: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub column: f32,
    pub short: bool,
    pub tray: f32,
    pub foot: f32,
    pub native: bool,
    pub glow: f32,
}
impl Page {
    pub fn new(x: f32, width: f32, window_h: f32, short: bool, glow: f32) -> Self {
        let top = if short { 44. } else { 48. };
        let gutter = home::margin(width);
        Self {
            x,
            top,
            width,
            height: window_h - top - 8.,
            short,
            glow,
            native: false,
            column: (width - 2. * gutter).floor(),
            tray: if short { 79. } else { 83. },
            foot: if short { 16. } else { 24. },
        }
    }
    pub fn gap(self) -> f32 {
        (self.width - self.column) * 0.5
    }
    pub fn wrap(self, body: Div) -> Div {
        col()
            .relative()
            .flex_shrink_0()
            .w(px(self.width))
            .h(px(self.height))
            .rounded(px(16.))
            .overflow_hidden()
            .when(!self.native, |d| d.bg(rgb(BG)))
            .child(body)
    }
    /// Two storeys: what you write, then the settings it is sent with.
    pub fn composer(self, top: Div, strip: Div) -> Div {
        col()
            .relative()
            .flex_shrink_0()
            .mx(px(self.gap()))
            .w(px(self.column))
            .h(px(self.tray))
            .mb(px(self.foot))
            .rounded(px(RADIUS))
            .border_1()
            .border_color(rgba(0xffffff00 | (20. + 18. * self.glow) as u32))
            .bg(rgb(STRIP))
            .shadow_md()
            .child(
                row()
                    .items_end()
                    .flex_1()
                    .min_h_0()
                    .px(px(8.))
                    .rounded_t(px(RADIUS - 1.))
                    .border_b_1()
                    .border_color(rgba(0xffffff0d))
                    .bg(rgb(FIELD))
                    .child(top.flex_1().min_w_0().h_full()),
            )
            .child(
                strip
                    .w_full()
                    .h(px(FOOT))
                    .flex_shrink_0()
                    .px(px(10.))
                    .text_size(px(12.5)),
            )
    }
    /// The text field keeps the same width whatever buttons stand beside it, so
    /// a draft never wraps again when an agent starts or stops.
    pub fn field(self, editor: Entity<editor::TextInput>, ghost: Option<AnyElement>) -> Div {
        let top = (self.line() - editor::LINE) / 2. - 4.;
        div()
            .relative()
            .w(px(self.field_width()))
            .flex_shrink_0()
            .h_full()
            .overflow_hidden()
            .px(px(4.))
            // The face sits low in its line box: centre the letters, not the box.
            .pt(px(top))
            .child(editor)
            // Exactly over the first line of the field, padding included.
            .children(ghost.map(|g| div().absolute().left(px(8.)).top(px(top + 4.)).child(g)))
    }
    pub fn field_width(self) -> f32 {
        self.column - 2. - 16. - 34. - BUTTONS
    }
    /// Height of the upper storey for a single line.
    fn line(self) -> f32 {
        if self.short { 44. } else { 48. }
    }
}
pub const RADIUS: f32 = 16.;
const FOOT: f32 = 33.;
/// Room for three buttons, always reserved.
pub const BUTTONS: f32 = 108.;
const FIELD: u32 = 0x242426;
const STRIP: u32 = 0x1e1e20;
#[cfg(test)]
mod tests {
    use super::Page;
    #[test]
    fn matches_reference_at_both_sizes() {
        for (x, w, h, sm, col, tray, y) in [
            (266., 926., 790., false, 686., 83., 675.),
            (238., 614., 590., true, 564., 79., 487.),
        ] {
            let p = Page::new(x, w, h, sm, 0.);
            assert_eq!(
                (p.column, p.tray, p.top + p.height - p.foot - p.tray),
                (col, tray, y)
            );
        }
    }
}
