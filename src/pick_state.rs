//! How the window behaves while it is a picker. Card `pick-state`.
use crate::pick::Pick;
use crate::state::State;
use rune::Tx;
use std::path::PathBuf;

/// Turns the window into a picker: sets `State::pick`, and in Save fills `State::pick_name` and
/// selects the name without its extension. Called before the first listing.
pub fn begin(s: &mut State, pick: Pick) {
    s.pick = Some(pick);
}

/// What the accept button would return now. Empty when nothing can be accepted.
pub fn choice(s: &State) -> Vec<PathBuf> {
    let _ = s;
    Vec::new()
}

/// `Action::Open` on the selected entry while picking.
pub fn open(s: &mut State, tx: &mut Tx) {
    let _ = (s, tx);
}

/// `Action::PickAccept`.
pub fn accept(s: &mut State, tx: &mut Tx) {
    let _ = (s, tx);
}

/// `Action::PickCancel`: quits without an answer.
pub fn cancel(s: &mut State, tx: &mut Tx) {
    let _ = s;
    tx.quit();
}

/// `Action::PickOverwrite`: answers with the file `Pick::overwrite` names.
pub fn overwrite(s: &mut State, tx: &mut Tx) {
    let _ = (s, tx);
}

/// `Action::PickKeep`: closes the replace question.
pub fn keep(s: &mut State) {
    if let Some(pick) = &mut s.pick {
        pick.overwrite = None;
    }
}

/// `Action::PickFilter`: lists the folder again with filter `index`.
pub fn filter(s: &mut State, index: usize) {
    let _ = (s, index);
}

/// `Action::PickPreview`: shows the selected photo in the viewer. Uses `State::show_viewer`.
pub fn preview(s: &mut State) {
    let _ = s;
}
