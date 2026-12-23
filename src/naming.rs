//! Creating a named file or folder. Card `new-item-core`.
use crate::state::State;
use rune::Tx;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NewKind {
    File,
    Folder,
}

/// The open name dialog. Its text is `State::name_edit`.
#[derive(Clone, PartialEq, Debug)]
pub struct Naming {
    pub kind: NewKind,
    pub error: Option<String>,
}

/// Trims nothing. Rejects "", ".", "..", any '/' or NUL, and names over 255 bytes.
pub fn check_name(name: &str) -> Result<(), String> {
    let _ = name;
    Err("not built yet".to_string())
}

/// Creates `name` in `dir`. Never replaces anything.
pub fn create(dir: &Path, kind: NewKind, name: &str) -> Result<PathBuf, String> {
    let _ = (dir, kind, name);
    Err("not built yet".to_string())
}

/// `Action::AskNew`: opens the dialog with an empty name.
pub fn ask(s: &mut State, kind: NewKind, tx: &mut Tx) {
    let _ = (s, kind, tx);
}

/// `Action::ConfirmNew`: creates the item, lists the folder again and selects it.
pub fn confirm(s: &mut State, tx: &mut Tx) {
    let _ = (s, tx);
}

/// `Action::CancelNew`.
pub fn cancel(s: &mut State) {
    s.naming = None;
}
