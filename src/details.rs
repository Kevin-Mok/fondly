//! Lengths and item counts for the list, read in the background. Card `list-core`.
use crate::state::State;
use rune::AppHandle;
use std::path::Path;
use std::sync::Arc;

/// One value a row shows. `None` means it could not be read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Detail {
    /// Seconds.
    Length(Option<u32>),
    Items(Option<usize>),
}

/// One value to read. A file has a length and a folder has items, so a path needs only one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Ask {
    Length(Arc<Path>),
    Items(Arc<Path>),
}

/// The background thread. Dropping it ends the thread.
pub struct Worker {}

impl Worker {
    pub fn start(handle: AppHandle<State>) -> Self {
        let _ = handle;
        Worker {}
    }

    /// Replaces the queue. The first ask is the most urgent.
    pub fn replace(&self, asks: Vec<Ask>) {
        let _ = asks;
    }
}

/// Seconds, from `ffprobe`. Ends the process after 5 seconds.
pub fn probe_length(path: &Path) -> Option<u32> {
    let _ = path;
    None
}

/// Entries whose name does not start with a dot.
pub fn count_items(dir: &Path) -> Option<usize> {
    let _ = dir;
    None
}

/// "12:34" or "1:02:03".
pub fn length_label(seconds: u32) -> String {
    let _ = seconds;
    String::new()
}

/// What the visible rows still need. Empty in the grid and while both columns are off.
pub fn wanted(s: &State) -> Vec<Ask> {
    let _ = s;
    Vec::new()
}

/// Gives the worker what `wanted` returns. `State::request` calls this.
pub fn request(s: &State) {
    if let Some(worker) = &s.details_worker {
        worker.replace(wanted(s));
    }
}
