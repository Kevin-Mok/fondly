//! What the list view shows, and the view choices that outlive a window. Card `list-core`.
use crate::types::{Entry, Sort};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Grid,
    List,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Column {
    Name,
    Ext,
    Modified,
    Created,
    Size,
    Length,
    Items,
}

/// The columns a list starts with, in the order every list draws them.
pub const DEFAULT_COLUMNS: [Column; 5] = [
    Column::Name,
    Column::Ext,
    Column::Modified,
    Column::Created,
    Column::Size,
];

#[derive(Clone, PartialEq, Debug)]
pub struct Prefs {
    pub layout: Layout,
    pub thumbs: bool,
    pub sort: Sort,
    pub columns: Vec<Column>,
}

/// The saved choices, or `default` for whatever is missing or not valid.
pub fn load_prefs(file: &Path, default: Prefs) -> Prefs {
    let _ = file;
    default
}

/// Writes `prefs` as four `key=value` lines, creating the folder when it is missing.
pub fn save_prefs(file: &Path, prefs: &Prefs) -> std::io::Result<()> {
    let _ = (file, prefs);
    Ok(())
}

/// Lowercase extension without the dot: "jpg", "zip". Empty for folders and names without one.
pub fn ext_text(entry: &Entry) -> String {
    let _ = entry;
    String::new()
}

/// Local time, "2026-12-23 15:01".
pub fn date_label(seconds: i64) -> String {
    let _ = seconds;
    String::new()
}
