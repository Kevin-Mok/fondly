//! The drag box's surface and the checkboxes. Card `multi-select`.
use crate::marquee::Geo;
use crate::state::State;
use crate::ui::theme;
use rune::{El, col};

/// Empty room on each side of the entries, so a full grid still has a place to start a box.
pub const MARGIN: f32 = 24.0;

/// Puts `content` (the virtual grid or list) on the surface a drag box starts from. It pads the
/// content by `MARGIN` at the sides and `theme::GAP` above and below.
pub fn wrap(s: &State, content: El, geo: Geo) -> El {
    let _ = (s, geo);
    col().w_full().px(MARGIN).py(theme::GAP).child(content)
}

/// The checkbox for entry `i`, placed by the caller. `None` for a folder and in a picker that
/// takes one file. The tile or row around it is a `hover_group`.
pub fn checkbox(s: &State, i: usize) -> Option<El> {
    let _ = (s, i);
    None
}
