//! Shared types. Fixed contract: see plans/fondly.md.
use crate::listing::{Column, Layout};
use crate::naming::NewKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Image,
    Video,
    /// A subfolder of the current folder, shown as a tile. `size` is 0 and `mtime` is the
    /// folder's own modification time.
    Folder,
    /// Any other file. It has no preview and the viewer passes over it.
    Other,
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
    /// Seconds since the Unix epoch, where the file system records it.
    pub created: Option<i64>,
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
    DateAsc,
    NameAsc,
    NameDesc,
    SizeDesc,
    SizeAsc,
    TypeAsc,
    TypeDesc,
    /// By `mtime`, not the date in the name.
    ModifiedDesc,
    ModifiedAsc,
    CreatedDesc,
    CreatedAsc,
    /// By extension alone, not photos first.
    ExtAsc,
    ExtDesc,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortKey {
    Date,
    Name,
    Size,
    Type,
    Modified,
    Created,
    Ext,
}

/// The key this sort orders by.
pub fn key(sort: Sort) -> SortKey {
    match sort {
        Sort::DateDesc | Sort::DateAsc => SortKey::Date,
        Sort::NameAsc | Sort::NameDesc => SortKey::Name,
        Sort::SizeDesc | Sort::SizeAsc => SortKey::Size,
        Sort::TypeAsc | Sort::TypeDesc => SortKey::Type,
        Sort::ModifiedDesc | Sort::ModifiedAsc => SortKey::Modified,
        Sort::CreatedDesc | Sort::CreatedAsc => SortKey::Created,
        Sort::ExtAsc | Sort::ExtDesc => SortKey::Ext,
    }
}

/// True when this sort runs backwards for its key.
pub fn descending(sort: Sort) -> bool {
    matches!(
        sort,
        Sort::DateDesc
            | Sort::NameDesc
            | Sort::SizeDesc
            | Sort::TypeDesc
            | Sort::ModifiedDesc
            | Sort::CreatedDesc
            | Sort::ExtDesc
    )
}

/// The same key in the other direction.
pub fn flipped(sort: Sort) -> Sort {
    match sort {
        Sort::DateDesc => Sort::DateAsc,
        Sort::DateAsc => Sort::DateDesc,
        Sort::NameAsc => Sort::NameDesc,
        Sort::NameDesc => Sort::NameAsc,
        Sort::SizeDesc => Sort::SizeAsc,
        Sort::SizeAsc => Sort::SizeDesc,
        Sort::TypeAsc => Sort::TypeDesc,
        Sort::TypeDesc => Sort::TypeAsc,
        Sort::ModifiedDesc => Sort::ModifiedAsc,
        Sort::ModifiedAsc => Sort::ModifiedDesc,
        Sort::CreatedDesc => Sort::CreatedAsc,
        Sort::CreatedAsc => Sort::CreatedDesc,
        Sort::ExtAsc => Sort::ExtDesc,
        Sort::ExtDesc => Sort::ExtAsc,
    }
}

/// The sort a key starts on: newest, A to Z, largest, images first.
pub fn default_for(key: SortKey) -> Sort {
    match key {
        SortKey::Date => Sort::DateDesc,
        SortKey::Name => Sort::NameAsc,
        SortKey::Size => Sort::SizeDesc,
        SortKey::Type => Sort::TypeAsc,
        SortKey::Modified => Sort::ModifiedDesc,
        SortKey::Created => Sort::CreatedDesc,
        SortKey::Ext => Sort::ExtAsc,
    }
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
    /// Mark or unmark tile `i`, which becomes the anchor. Grid only.
    ToggleMark(usize),
    /// Mark every file from the anchor to tile `i`. Grid only.
    MarkTo(usize),
    /// Mark every file in the folder. Grid only.
    MarkAll,
    /// Open the tile menu at a point in window points. Grid only.
    OpenMenu(usize, [f32; 2]),
    CloseMenu,
    /// Mark or unmark file `i` alone, as its checkbox does. Grid only.
    ToggleCheck(usize),
    /// Drop every mark. Grid only.
    ClearMarks,
    SetLayout(Layout),
    /// Show or hide previews in the list.
    ToggleThumbs,
    /// Show or hide a list column.
    ToggleColumn(Column),
    /// Open the list header's menu at a point in window points.
    OpenColumnMenu([f32; 2]),
    /// Ask for a name for a new file or folder. Grid only.
    AskNew(NewKind),
    ConfirmNew,
    CancelNew,
    /// Show or hide names that start with a dot.
    ToggleHidden,
    /// Picker: answer the app with the current choice.
    PickAccept,
    /// Picker: close without an answer.
    PickCancel,
    /// Picker: replace the file it asked about.
    PickOverwrite,
    /// Picker: go back from the replace question.
    PickKeep,
    PickFilter(usize),
    /// Picker: look at the selected photo in the viewer.
    PickPreview,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_by_flipped_reverses_every_key() {
        for k in [SortKey::Date, SortKey::Name, SortKey::Size, SortKey::Type] {
            let start = default_for(k);
            let there = flipped(start);
            assert_eq!(key(there), k, "{k:?} flip changed the key");
            assert_ne!(
                descending(there),
                descending(start),
                "{k:?} flip kept the direction"
            );
            assert_eq!(flipped(there), start, "{k:?} flip is not its own inverse");
        }
        // The sort a key starts on: newest, A to Z, largest, images first.
        assert!(descending(default_for(SortKey::Date)), "Date starts newest");
        assert!(!descending(default_for(SortKey::Name)), "Name starts A to Z");
        assert!(descending(default_for(SortKey::Size)), "Size starts largest");
        assert!(!descending(default_for(SortKey::Type)), "Type starts images first");
    }
}
