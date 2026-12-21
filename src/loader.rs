//! Background reading, decoding and caching. Card S4.
use crate::state::State;
use crate::types::{Kind, Want};
use rune::AppHandle;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug)]
pub struct Job {
    pub path: Arc<Path>,
    pub mtime: i64,
    pub kind: Kind,
    pub want: Want,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Outcome {
    Made,
    Cached,
    /// A 0-byte file.
    Empty,
    NoPreview(String),
}

/// Caches every photo and video in `dir`, and in its subfolders if `max_folders` allows more than one.
/// Calls `on_file` after each file and stops when it returns false.
pub fn cache_tree(
    _root: &Path,
    _dir: &Path,
    _max_folders: usize,
    _on_file: &(dyn Fn(&Path, Outcome) -> bool + Sync),
) {
    todo!("S4")
}

pub struct Loader {}

impl Loader {
    pub fn start(_handle: AppHandle<State>) -> Self {
        todo!("S4")
    }

    /// Replaces the queue. The first job is the most urgent.
    pub fn replace(&self, _jobs: Vec<Job>) {
        todo!("S4")
    }

    /// Caches `dir`, and its subfolders if `deep`, in the background. A new call replaces the old one.
    pub fn fill(&self, _dir: PathBuf, _deep: bool) {
        todo!("S4")
    }
}
