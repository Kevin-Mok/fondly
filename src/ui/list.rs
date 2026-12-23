//! The list view: a header that sorts, over one row per entry. Card `list-ui`.
use crate::state::State;
use rune::{El, el};

/// The header and the scrolling rows. `grid_w` is the width the entries get.
pub fn view(s: &State, grid_w: f32) -> El {
    let _ = (s, grid_w);
    el()
}

/// The menu a right-click on the header opens, at `State::col_menu`.
pub fn column_menu(s: &State) -> Option<El> {
    let _ = s;
    None
}
