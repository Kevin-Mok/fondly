//! What an app asked the picker for: arguments, filters and the answer. Card `pick-core`.
use crate::types::Entry;
use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PickMode {
    Open,
    Save,
    Dir,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Filter {
    pub label: String,
    pub globs: Vec<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Pick {
    pub mode: PickMode,
    pub multiple: bool,
    pub out: PathBuf,
    pub dir: Option<PathBuf>,
    pub name: String,
    pub title: String,
    pub accept: String,
    pub filters: Vec<Filter>,
    /// The chosen entry of `filters`.
    pub filter: Option<usize>,
    /// The file a Save would replace, while the picker asks about it.
    pub overwrite: Option<PathBuf>,
}

/// Reads the arguments after `--pick`: the mode, then the flags.
pub fn parse(args: &[OsString]) -> Result<Pick, String> {
    let _ = args;
    Err("not built yet".to_string())
}

/// Ignores case. Knows `*`, `?` and `[set]`.
pub fn glob_match(glob: &str, name: &str) -> bool {
    let _ = (glob, name);
    false
}

/// Whether the picker lists `entry`.
pub fn shows(pick: &Pick, entry: &Entry) -> bool {
    let _ = (pick, entry);
    true
}

/// Writes the answer to `pick.out`, through a temporary file beside it.
pub fn write_result(pick: &Pick, paths: &[PathBuf]) -> std::io::Result<()> {
    let _ = (pick, paths);
    Err(std::io::Error::other("not built yet"))
}
