//! App state and every change to it. Card S4b.
use crate::loader::Loader;
use crate::types::{Action, Entry, Screen, Slot, SlotKey, Sort};
use crate::zoom::{DEFAULT_CELL, View};
use rune::Tx;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct State {
    /// The folder given on the command line, if any.
    pub root: Option<PathBuf>,
    pub dir: PathBuf,
    pub subdirs: Vec<PathBuf>,
    pub entries: Vec<Entry>,
    pub bookmarks: Vec<(String, PathBuf)>,
    pub sort: Sort,
    pub selected: usize,
    pub screen: Screen,
    /// Grid cell side, in points.
    pub cell: f32,
    /// Columns in the last grid layout. `Action::Row` moves by this many items.
    pub cols: usize,
    /// Grid width, in points.
    pub grid_w: f32,
    /// Entries on screen in the grid.
    pub visible: Range<usize>,
    /// Window size, in points.
    pub win: [f32; 2],
    /// Device pixels per point.
    pub scale: f32,
    pub view: View,
    /// 100% was asked for before the full-size photo arrived.
    pub actual_pending: bool,
    pub slots: HashMap<SlotKey, Slot>,
    pub sidebar: bool,
    /// The file the open delete dialog is about.
    pub confirm_delete: Option<Arc<Path>>,
    pub error: Option<String>,
    /// `None` in tests and snapshots.
    pub loader: Option<Loader>,
}

impl State {
    /// An empty grid for `dir`. Does not read the disk.
    pub fn new(dir: PathBuf) -> Self {
        State {
            root: None,
            dir,
            subdirs: Vec::new(),
            entries: Vec::new(),
            bookmarks: Vec::new(),
            sort: Sort::DateDesc,
            selected: 0,
            screen: Screen::Grid,
            cell: DEFAULT_CELL,
            cols: 1,
            grid_w: 0.0,
            visible: 0..0,
            win: [0.0, 0.0],
            scale: 1.0,
            view: View::default(),
            actual_pending: false,
            slots: HashMap::new(),
            sidebar: true,
            confirm_delete: None,
            error: None,
            loader: None,
        }
    }

    /// Asks the loader for what the current screen needs, most urgent first.
    pub fn request(&self) {
        todo!("S4b")
    }

    pub fn apply(&mut self, _action: Action, _tx: &mut Tx) {
        todo!("S4b")
    }
}
