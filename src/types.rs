//! Shared types. Fixed contract: see plans/fondly.md.
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Image,
    Video,
    /// A subfolder of the current folder, shown as a tile. `size` is 0 and `mtime` is the
    /// folder's own modification time.
    Folder,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: Arc<Path>,
    pub name: Arc<str>,
    pub kind: Kind,
    /// Seconds since the Unix epoch.
    pub mtime: i64,
    /// Sort date: the date in the filename if it has one, else `mtime`.
    pub taken: i64,
    pub size: u64,
}

/// Longest side of a cached thumbnail, in pixels.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Tier {
    Normal = 128,
    Large = 256,
    XLarge = 512,
    XxLarge = 1024,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Want {
    Thumb(Tier),
    /// Longest side in device pixels, decoded from the original, never written to disk.
    Px(u32),
}

pub type SlotKey = (Arc<Path>, Want);

/// A key that is absent from the map is still loading.
pub enum Slot {
    Ready(rune::Pixels),
    Failed(Arc<str>),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen {
    Grid,
    Viewer,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sort {
    DateDesc,
    NameAsc,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ActualSize,
    /// Move the selection by this many items.
    Move(i32),
    /// Move the selection by this many grid rows.
    Row(i32),
    First,
    Last,
    Select(usize),
    Open,
    Back,
    Parent,
    /// Open the folder visited before this one. Grid only.
    HistoryBack,
    /// Open the folder visited after this one. Grid only.
    HistoryForward,
    Go(PathBuf),
    RotateCw,
    RotateCcw,
    FullScreen,
    Sidebar,
    AskDelete,
    ConfirmDelete,
    CancelDelete,
    SetSort(Sort),
    /// List the folder again, keeping the selection by path.
    Rescan,
    /// Show or hide folder tiles, listing the folder again.
    ToggleFolders,
    /// Select the first name that starts with this text. Grid only.
    Type(String),
}
