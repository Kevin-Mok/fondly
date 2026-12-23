//! The picker's bottom bar and its replace question. Card `pick-ui`.
use crate::pick::Pick;
use crate::state::State;
use rune::{El, el};
use std::path::Path;

/// The bar under the entries: name field, filter, Cancel and the accept button.
pub fn view(s: &State, pick: &Pick) -> El {
    let _ = (s, pick);
    el()
}

/// "Replace NAME?", over the whole window.
pub fn overwrite_dialog(path: &Path) -> El {
    let _ = path;
    el()
}
