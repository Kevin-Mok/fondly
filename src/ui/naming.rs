//! The New file and New folder dialog. Card `new-item-ui`.
use crate::naming::Naming;
use crate::state::State;
use rune::{El, el};

/// The dialog and its scrim, over the whole window.
pub fn dialog(s: &State, naming: &Naming) -> El {
    let _ = (s, naming);
    el()
}
