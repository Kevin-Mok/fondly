//! Every colour and size in the app. Do not write colour values anywhere else.
use rune::Color;

pub fn bg() -> Color {
    Color::srgb(0x0e0f11)
}
pub fn viewer_bg() -> Color {
    Color::srgb(0x08090a)
}
pub fn surface() -> Color {
    Color::srgb(0x16181b)
}
pub fn raised() -> Color {
    Color::srgb(0x1d2024)
}
pub fn border() -> Color {
    Color::srgb(0x2a2e33)
}
pub fn text() -> Color {
    Color::srgb(0xe6e8eb)
}
pub fn muted() -> Color {
    Color::srgb(0x8b929a)
}
pub fn accent() -> Color {
    Color::srgb(0x4c8dff)
}

pub const TOP_BAR_H: f32 = 44.0;
pub const SIDEBAR_W: f32 = 220.0;
pub const GAP: f32 = 12.0;
pub const RADIUS: f32 = 6.0;
pub const PEEK_W: f32 = 72.0;
pub const STATUS_BAR_H: f32 = 28.0;
/// Filenames are hidden below this cell size.
pub const NAME_MIN_CELL: f32 = 120.0;
