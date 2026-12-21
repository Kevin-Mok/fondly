//! Folder listing and bookmarks. Card S1.
use crate::types::{Entry, Sort};
use std::io;
use std::path::{Path, PathBuf};

/// Subfolders and media files directly inside `dir`.
pub fn list(_dir: &Path, _sort: Sort) -> io::Result<(Vec<PathBuf>, Vec<Entry>)> {
    todo!("S1")
}

/// Label and folder for each usable line of a GTK bookmarks file.
pub fn bookmarks(_file: &Path) -> Vec<(String, PathBuf)> {
    todo!("S1")
}
