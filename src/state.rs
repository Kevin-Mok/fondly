//! App state and every change to it. Card S4b.
use crate::loader::{BUDGET_BYTES, Job, Loader, offscreen_bytes};
use crate::details::{self, Detail};
use crate::listing::{self, Column, DEFAULT_COLUMNS, Layout, Prefs};
use crate::marquee::Marquee;
use crate::naming::{self, Naming};
use crate::pick::{self, Pick};
use crate::pick_state;
use crate::types::{Action, Entry, Kind, Screen, Slot, SlotKey, Sort, Tier, Want};
use crate::zoom::{DEFAULT_CELL, MIN_CELL, View, actual_size, step, want_for, zoom_at};
use rune::{TextEdit, TrashError, Tx};
use std::collections::{HashMap, HashSet};
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const VIEWER_STEP: f32 = 1.2;
/// The viewer never zooms past this.
const VIEWER_MAX: f32 = 32.0;
/// Most folders the history keeps, oldest dropped first.
const HISTORY_LEN: usize = 100;
/// How long typed letters keep counting, from the last one.
const TYPED_FOR: Duration = Duration::from_secs(1);

/// Actions that end a type-ahead search.
fn clears_typed(action: &Action) -> bool {
    matches!(
        action,
        Action::Select(_)
            | Action::Move(_)
            | Action::Row(_)
            | Action::First
            | Action::Last
            | Action::Open
            | Action::Go(_)
            | Action::Parent
            | Action::Back
            | Action::HistoryBack
            | Action::HistoryForward
            | Action::ToggleFolders
    )
}

/// Actions that drop the marked files.
fn clears_marked(action: &Action) -> bool {
    matches!(
        action,
        Action::Select(_)
            | Action::Move(_)
            | Action::Row(_)
            | Action::First
            | Action::Last
            | Action::Type(_)
            | Action::ClearMarks
    )
}

/// Whether the viewer can show this entry.
fn viewable(entry: &Entry) -> bool {
    matches!(entry.kind, Kind::Image | Kind::Video)
}

/// `$HOME`, read once per call so tests can pass their own.
fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// A directory whose device differs from its parent's, such as `/proc` or a USB mount.
fn is_mount_root(dir: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Some(parent) = dir.parent() else {
        return false;
    };
    match (std::fs::metadata(dir), std::fs::metadata(parent)) {
        (Ok(dir), Ok(parent)) => dir.dev() != parent.dev(),
        _ => false,
    }
}

/// The open tile menu: the entry it is for and the window point it was asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Menu {
    pub at: usize,
    pub x: f32,
    pub y: f32,
}

pub struct State {
    /// The folder given on the command line, if any.
    pub root: Option<PathBuf>,
    pub dir: PathBuf,
    pub subdirs: Vec<PathBuf>,
    /// Folders visited, oldest first. `history_at` is the one shown.
    pub history: Vec<PathBuf>,
    pub history_at: usize,
    pub entries: Vec<Entry>,
    pub bookmarks: Vec<(String, PathBuf)>,
    pub sort: Sort,
    /// Whether folder tiles lead the grid.
    pub show_folders: bool,
    /// Letters typed so far, and when they stop counting.
    pub typed: String,
    pub typed_until: Option<Instant>,
    pub selected: usize,
    pub screen: Screen,
    /// Grid cell side, in points.
    pub cell: f32,
    /// A column count the zoom slider picked, kept across grid width changes until another
    /// zoom control moves the cell size.
    pub snap_cols: Option<usize>,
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
    /// Marked files, in entry order. Folders are never marked.
    pub marked: Vec<Arc<Path>>,
    /// Where a Shift+click range starts.
    pub anchor: usize,
    /// The files the open delete dialog is about.
    pub confirm_delete: Option<Vec<Arc<Path>>>,
    /// The open tile menu: its entry and where it was asked for.
    pub menu: Option<Menu>,
    pub error: Option<String>,
    pub layout: Layout,
    /// Whether list rows show previews.
    pub list_thumbs: bool,
    /// The list's columns. `Name` is always there.
    pub columns: Vec<Column>,
    /// Lengths and item counts read so far for this folder.
    pub details: HashMap<Arc<Path>, Detail>,
    /// Where the open column menu was asked for.
    pub col_menu: Option<[f32; 2]>,
    /// Where view choices are saved. `None` in tests and snapshots.
    pub prefs_file: Option<PathBuf>,
    /// Whether names that start with a dot are listed.
    pub show_hidden: bool,
    /// Whether the user chose `selected`, rather than it being the default for a new folder.
    pub picked: bool,
    /// The drag box, while one is being drawn.
    pub marquee: Option<Marquee>,
    /// The open New file or New folder dialog.
    pub naming: Option<Naming>,
    /// The text in that dialog.
    pub name_edit: TextEdit,
    /// What an app asked for, when this window is its picker.
    pub pick: Option<Pick>,
    /// The file name in a Save picker.
    pub pick_name: TextEdit,
    /// `None` in tests and snapshots.
    pub loader: Option<Loader>,
    /// `None` in tests and snapshots.
    pub details_worker: Option<details::Worker>,
}

impl State {
    /// An empty grid for `dir`. Does not read the disk.
    pub fn new(dir: PathBuf) -> Self {
        let history = vec![dir.clone()];
        State {
            root: None,
            dir,
            subdirs: Vec::new(),
            history,
            history_at: 0,
            entries: Vec::new(),
            bookmarks: Vec::new(),
            sort: Sort::DateDesc,
            show_folders: true,
            typed: String::new(),
            typed_until: None,
            selected: 0,
            screen: Screen::Grid,
            cell: DEFAULT_CELL,
            snap_cols: None,
            cols: 1,
            grid_w: 0.0,
            visible: 0..0,
            win: [0.0, 0.0],
            scale: 1.0,
            view: View::default(),
            actual_pending: false,
            slots: HashMap::new(),
            sidebar: true,
            marked: Vec::new(),
            anchor: 0,
            confirm_delete: None,
            menu: None,
            error: None,
            layout: Layout::Grid,
            list_thumbs: true,
            columns: DEFAULT_COLUMNS.to_vec(),
            details: HashMap::new(),
            col_menu: None,
            prefs_file: None,
            show_hidden: false,
            picked: false,
            marquee: None,
            naming: None,
            name_edit: TextEdit::new(""),
            pick: None,
            pick_name: TextEdit::new(""),
            loader: None,
            details_worker: None,
        }
    }

    /// Asks the loader for what the current screen needs, most urgent first.
    pub fn request(&self) {
        if let Some(loader) = &self.loader {
            loader.replace(self.jobs());
        }
        details::request(self);
    }

    /// The view choices to save and load.
    pub fn prefs(&self) -> Prefs {
        Prefs {
            layout: self.layout,
            thumbs: self.list_thumbs,
            sort: self.sort,
            columns: self.columns.clone(),
        }
    }

    pub fn set_prefs(&mut self, prefs: Prefs) {
        self.layout = prefs.layout;
        self.list_thumbs = prefs.thumbs;
        self.sort = prefs.sort;
        self.columns = prefs.columns;
    }

    fn save_prefs(&mut self) {
        if let Some(file) = &self.prefs_file
            && let Err(error) = listing::save_prefs(file, &self.prefs())
        {
            self.error = Some(format!("couldn't save the view choices: {error}"));
        }
    }

    /// Whether several files may be marked: always, except in a picker that takes one.
    pub fn multi(&self) -> bool {
        self.pick.as_ref().is_none_or(|pick| pick.multiple)
    }

    /// The nearest photo or video from `from` in the direction of `step`, not counting `from`.
    pub fn neighbour(&self, from: usize, step: i32) -> Option<usize> {
        let len = self.entries.len();
        if step >= 0 {
            (from.saturating_add(1)..len).find(|&i| viewable(&self.entries[i]))
        } else {
            (0..from.min(len)).rev().find(|&i| viewable(&self.entries[i]))
        }
    }

    /// True when `dir` may be cached with its subfolders: at or below `root` or a bookmark.
    ///
    /// `$HOME`, `/` and mount roots never qualify, even as the root or a bookmark, and a root
    /// or bookmark at `$HOME` or `/` does not make what is below it deep.
    fn deep(&self, dir: &Path, home: &Path) -> bool {
        if dir == Path::new("/") || dir == home || is_mount_root(dir) {
            return false;
        }
        let contains =
            |anchor: &Path| anchor != Path::new("/") && anchor != home && dir.starts_with(anchor);
        self.root.as_deref().is_some_and(contains)
            || self.bookmarks.iter().any(|(_, folder)| contains(folder))
    }

    fn grid_want(&self) -> Want {
        match self.layout {
            Layout::Grid => want_for(self.cell, self.scale),
            Layout::List => Want::Thumb(Tier::Normal),
        }
    }

    fn jobs(&self) -> Vec<Job> {
        let mut out = Vec::new();
        if self.entries.is_empty() {
            return out;
        }
        let mut seen = HashSet::new();
        let mut push =
            |path: &Arc<Path>, mtime: i64, kind: crate::types::Kind, want: Want| -> bool {
                if kind == Kind::Other {
                    return false;
                }
                let key = (path.clone(), want);
                if self.slots.contains_key(&key) || !seen.insert(key) {
                    return false;
                }
                out.push(Job {
                    path: path.clone(),
                    mtime,
                    kind,
                    want,
                });
                true
            };
        match self.screen {
            Screen::Grid if self.layout == Layout::List && !self.list_thumbs => {}
            Screen::Grid => {
                let want = self.grid_want();
                let len = self.entries.len();
                let start = self.visible.start.min(len);
                let end = self.visible.end.min(len).max(start);
                // Visible, then one screen ahead, then one screen behind, but only while the
                // off-screen tiles already held plus one more stay inside the same budget the
                // loader evicts to: otherwise a queued tile is decoded and immediately dropped.
                let rows = end - start;
                let side = match want {
                    Want::Thumb(tier) => tier as u32,
                    Want::Px(px) => px,
                };
                let tile = u64::from(side) * u64::from(side) * 4;
                let mut held = offscreen_bytes(&self.slots, &self.entries, start..end);
                for e in &self.entries[start..end] {
                    push(&e.path, e.mtime, e.kind, want);
                }
                let mut look_ahead = |e: &Entry| {
                    if held + tile <= BUDGET_BYTES && push(&e.path, e.mtime, e.kind, want) {
                        held += tile;
                    }
                };
                let ahead_end = (end + rows).min(len);
                for e in &self.entries[end..ahead_end] {
                    look_ahead(e);
                }
                let behind_start = start.saturating_sub(rows);
                for e in &self.entries[behind_start..start] {
                    look_ahead(e);
                }
            }
            Screen::Viewer => {
                let len = self.entries.len();
                let current = self.selected.min(len - 1);
                let longest = self.win[0].max(self.win[1]);
                let px = ((longest * self.scale).ceil() as u32).max(1);
                let want = Want::Px(px);
                let e = &self.entries[current];
                push(&e.path, e.mtime, e.kind, want);
                for step in [1, -1] {
                    if let Some(at) = self.neighbour(current, step) {
                        let e = &self.entries[at];
                        push(&e.path, e.mtime, e.kind, want);
                    }
                }
                if self.view.zoom > 1.0 || self.actual_pending {
                    let e = &self.entries[current];
                    push(&e.path, e.mtime, e.kind, Want::Px(8192));
                }
            }
        }
        out
    }

    pub fn apply(&mut self, action: Action, tx: &mut Tx) {
        if self.confirm_delete.is_some()
            && !matches!(
                action,
                Action::ConfirmDelete | Action::CancelDelete | Action::Rescan
            )
        {
            return;
        }
        if self.naming.is_some()
            && !matches!(
                action,
                Action::ConfirmNew | Action::CancelNew | Action::Rescan
            )
        {
            return;
        }
        if self.pick.as_ref().is_some_and(|pick| pick.overwrite.is_some())
            && !matches!(
                action,
                Action::PickOverwrite | Action::PickKeep | Action::Rescan
            )
        {
            return;
        }
        if clears_typed(&action) {
            self.typed.clear();
            self.typed_until = None;
        }
        if clears_marked(&action) {
            self.marked.clear();
            // Only a plain click, below, chooses a file for the next Ctrl+click.
            self.picked = false;
        }
        if !matches!(action, Action::OpenMenu(..)) {
            self.menu = None;
        }
        if !matches!(action, Action::OpenColumnMenu(_)) {
            self.col_menu = None;
        }
        match action {
            Action::Type(text) => self.type_text(&text, tx),
            Action::ZoomIn => self.zoom(true, tx),
            Action::ZoomOut => self.zoom(false, tx),
            Action::ZoomReset => {
                match self.screen {
                    Screen::Grid => {
                        self.cell = DEFAULT_CELL;
                        self.snap_cols = None;
                        self.keep_selection_in_view(tx);
                    }
                    Screen::Viewer => {
                        self.view = View {
                            quarter_turns: self.view.quarter_turns,
                            ..View::default()
                        }
                    }
                }
                self.request();
            }
            Action::ActualSize => self.actual_size(),
            Action::Move(by) => self.move_by(by, tx),
            Action::Row(rows) => {
                let cols = match self.layout {
                    Layout::Grid => self.cols as i32,
                    Layout::List => 1,
                };
                self.move_by(rows.saturating_mul(cols), tx)
            }
            Action::First => self.select(0, tx),
            Action::Last => self.select(self.entries.len().saturating_sub(1), tx),
            Action::Select(i) => {
                self.select(i, tx);
                self.anchor = self.selected;
                self.picked = true;
            }
            Action::Open if self.pick.is_some() => pick_state::open(self, tx),
            Action::Open => self.open(tx),
            Action::Back => self.back(tx),
            Action::Parent => {
                if let Some(parent) = self.dir.parent().map(Path::to_path_buf) {
                    self.go(parent);
                    let index = self.selected;
                    self.select(index, tx);
                }
            }
            Action::HistoryBack => self.history_back(tx),
            Action::HistoryForward => self.history_forward(),
            Action::Go(dir) => self.go(dir),
            Action::RotateCw => {
                if self.screen == Screen::Viewer {
                    self.view.quarter_turns = (self.view.quarter_turns + 1) % 4;
                }
            }
            Action::RotateCcw => {
                if self.screen == Screen::Viewer {
                    self.view.quarter_turns = (self.view.quarter_turns + 3) % 4;
                }
            }
            Action::FullScreen => tx.toggle_full_screen(),
            Action::Sidebar => self.sidebar = !self.sidebar,
            // An app asked for a file: this is no place to delete one.
            Action::AskDelete if self.pick.is_some() => {}
            Action::AskDelete => {
                if self.screen == Screen::Viewer {
                    if let Some(e) = self.entries.get(self.selected)
                        && e.kind != Kind::Folder
                    {
                        self.confirm_delete = Some(vec![e.path.clone()]);
                    }
                } else if !self.marked.is_empty() {
                    self.confirm_delete = Some(self.marked.clone());
                } else if let Some(e) = self.entries.get(self.selected)
                    && e.kind != Kind::Folder
                {
                    self.confirm_delete = Some(vec![e.path.clone()]);
                }
            }
            Action::ConfirmDelete => self.confirm_delete(tx),
            Action::CancelDelete => self.confirm_delete = None,
            Action::ToggleMark(i) | Action::ToggleCheck(i) | Action::MarkTo(i) if !self.multi() => {
                self.select(i, tx)
            }
            Action::ToggleMark(i) => {
                self.mark_picked(i);
                self.picked = false;
                self.toggle_mark(i, tx);
            }
            Action::ToggleCheck(i) => {
                self.picked = false;
                self.toggle_mark(i, tx);
            }
            Action::MarkTo(i) => self.mark_to(i, tx),
            Action::MarkAll if !self.multi() => {}
            Action::MarkAll => self.mark_all(),
            // The clear above did it.
            Action::ClearMarks => {}
            Action::OpenMenu(i, [x, y]) => {
                self.menu = None;
                if self.screen == Screen::Grid && i < self.entries.len() {
                    self.select(i, tx);
                    self.menu = Some(Menu { at: i, x, y });
                }
            }
            // The clear above is the close.
            Action::CloseMenu => {}
            Action::SetSort(sort) => self.set_sort(sort),
            Action::Rescan => self.rescan(),
            Action::ToggleFolders => {
                self.show_folders = !self.show_folders;
                self.relist(self.sort);
            }
            Action::ToggleHidden => {
                self.show_hidden = !self.show_hidden;
                self.relist(self.sort);
            }
            Action::SetLayout(layout) => {
                self.layout = layout;
                self.save_prefs();
                self.request();
                self.keep_selection_in_view(tx);
            }
            Action::ToggleThumbs => {
                self.list_thumbs = !self.list_thumbs;
                self.save_prefs();
                self.request();
            }
            Action::ToggleColumn(Column::Name) => {}
            Action::ToggleColumn(column) => {
                if let Some(at) = self.columns.iter().position(|shown| *shown == column) {
                    self.columns.remove(at);
                } else {
                    self.columns.push(column);
                }
                self.save_prefs();
                self.request();
            }
            Action::OpenColumnMenu(at) => self.col_menu = Some(at),
            Action::AskNew(kind) => {
                if self.screen == Screen::Grid {
                    naming::ask(self, kind, tx);
                }
            }
            Action::ConfirmNew => naming::confirm(self, tx),
            Action::CancelNew => naming::cancel(self),
            Action::PickAccept => pick_state::accept(self, tx),
            Action::PickCancel => pick_state::cancel(self, tx),
            Action::PickOverwrite => pick_state::overwrite(self, tx),
            Action::PickKeep => pick_state::keep(self),
            Action::PickFilter(index) => pick_state::filter(self, index),
            Action::PickPreview => pick_state::preview(self),
        }
    }

    /// Ctrl+click on a second file marks the one clicked before it too, as file managers do. The
    /// tile a folder opens on was never clicked, so it is not added.
    fn mark_picked(&mut self, next: usize) {
        if !self.marked.is_empty() || !self.picked || next == self.selected {
            return;
        }
        if let Some(e) = self.entries.get(self.selected)
            && e.kind != Kind::Folder
        {
            self.marked.push(e.path.clone());
        }
    }

    /// Appends typed letters and selects the first name that starts with them.
    ///
    /// A buffer whose window expired starts a new search. The scan starts at the selected
    /// entry, wraps to the start, and leaves the selection alone when nothing matches.
    fn type_text(&mut self, text: &str, tx: &mut Tx) {
        let now = Instant::now();
        if self.typed_until.is_none_or(|until| now >= until) {
            self.typed.clear();
        }
        self.typed.push_str(text);
        self.typed_until = Some(now + TYPED_FOR);
        let needle = self.typed.to_lowercase();
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        let start = self.selected.min(len - 1);
        let found = (start..len)
            .chain(0..start)
            .find(|&i| self.entries[i].name.to_lowercase().starts_with(&needle));
        if let Some(index) = found {
            self.select(index, tx);
        }
    }

    /// Marks or unmarks tile `index` and makes it the anchor. A folder is only selected.
    fn toggle_mark(&mut self, index: usize, tx: &mut Tx) {
        self.select(index, tx);
        self.anchor = self.selected;
        let Some(e) = self.entries.get(self.selected) else {
            return;
        };
        if e.kind == Kind::Folder {
            return;
        }
        let path = e.path.clone();
        if let Some(at) = self.marked.iter().position(|marked| *marked == path) {
            self.marked.remove(at);
        } else {
            self.marked.push(path);
            self.sync_marks();
        }
    }

    /// Marks every file from the anchor to `index`, then selects `index`.
    fn mark_to(&mut self, index: usize, tx: &mut Tx) {
        let Some(last) = self.entries.len().checked_sub(1) else {
            return;
        };
        let index = index.min(last);
        let anchor = self.anchor.min(last);
        for e in &self.entries[anchor.min(index)..=anchor.max(index)] {
            if e.kind != Kind::Folder
                && !self.marked.iter().any(|marked| marked == &e.path)
            {
                self.marked.push(e.path.clone());
            }
        }
        self.sync_marks();
        self.select(index, tx);
    }

    fn mark_all(&mut self) {
        self.marked = self
            .entries
            .iter()
            .filter(|e| e.kind != Kind::Folder)
            .map(|e| e.path.clone())
            .collect();
    }

    /// Keeps marks for listed files only, in entry order.
    pub(crate) fn sync_marks(&mut self) {
        self.marked = self
            .entries
            .iter()
            .filter(|e| {
                e.kind != Kind::Folder
                    && self.marked.iter().any(|marked| marked == &e.path)
            })
            .map(|e| e.path.clone())
            .collect();
        self.anchor = self.anchor.min(self.entries.len().saturating_sub(1));
    }

    fn zoom(&mut self, up: bool, tx: &mut Tx) {
        match self.screen {
            Screen::Grid => {
                let max = self.grid_w.max(MIN_CELL);
                self.cell = step(self.cell, up, max);
                self.snap_cols = None;
                self.keep_selection_in_view(tx);
            }
            Screen::Viewer => {
                let step = if up { VIEWER_STEP } else { 1.0 / VIEWER_STEP };
                let zoom = (self.view.zoom * step).clamp(1.0, VIEWER_MAX);
                // Zoom about the window centre at the factor the clamp allows.
                let factor = zoom / self.view.zoom;
                if let Some(img) = self.image_size() {
                    let centre = [self.win[0] / 2.0, self.win[1] / 2.0];
                    let next = zoom_at(self.view, factor, centre, self.win, img);
                    self.view = if next.zoom < 1.0 {
                        View {
                            quarter_turns: self.view.quarter_turns,
                            ..View::default()
                        }
                    } else {
                        next
                    };
                } else {
                    self.view.zoom = zoom;
                    if zoom == 1.0 {
                        self.view.pan = [0.0, 0.0];
                    } else {
                        self.view.pan = [self.view.pan[0] * factor, self.view.pan[1] * factor];
                    }
                }
            }
        }
        self.request();
    }

    /// Scrolls the grid to the selected tile, with the key `Back` reveals.
    fn keep_selection_in_view(&self, tx: &mut Tx) {
        if let Some(e) = self.entries.get(self.selected) {
            tx.scroll_into_view(e.path.to_string_lossy().into_owned());
        }
    }

    /// The largest loaded image size for the selected photo, for zooming about the centre.
    fn image_size(&self) -> Option<[f32; 2]> {
        let path = &self.entries.get(self.selected)?.path;
        let mut best: Option<(u32, [f32; 2])> = None;
        for ((p, _), slot) in &self.slots {
            if p != path {
                continue;
            }
            if let Slot::Ready(pixels) = slot {
                let (w, h) = pixels.size();
                if w == 0 || h == 0 {
                    continue;
                }
                let longest = w.max(h);
                if best.is_none_or(|(side, _)| longest > side) {
                    best = Some((longest, [w as f32, h as f32]));
                }
            }
        }
        best.map(|(_, size)| size)
    }

    fn full_size(&self) -> Option<[f32; 2]> {
        let e = self.entries.get(self.selected)?;
        match self.slots.get(&(e.path.clone(), Want::Px(8192)))? {
            Slot::Ready(pixels) => {
                let (w, h) = pixels.size();
                (w > 0 && h > 0).then_some([w as f32, h as f32])
            }
            Slot::Failed(_) => None,
        }
    }

    fn actual_size(&mut self) {
        if self.screen != Screen::Viewer {
            return;
        }
        if let Some(img) = self.full_size() {
            self.view = actual_size(self.view, self.win, img, self.scale);
            self.actual_pending = false;
        } else {
            self.actual_pending = true;
        }
        self.request();
    }

    /// A loader delivery for `key` arrived. Applies a pending ActualSize request.
    ///
    /// The loader must call this after inserting `key` into `State::slots`.
    pub fn note_slot(&mut self, key: &SlotKey) {
        if !self.actual_pending || self.screen != Screen::Viewer || key.1 != Want::Px(8192) {
            return;
        }
        let Some(e) = self.entries.get(self.selected) else {
            return;
        };
        if e.path != key.0 {
            return;
        }
        if matches!(self.slots.get(key), Some(Slot::Failed(_))) {
            // Waiting forever would leave 100% stuck off.
            self.actual_pending = false;
            return;
        }
        if let Some(img) = self.full_size() {
            self.view = actual_size(self.view, self.win, img, self.scale);
            self.actual_pending = false;
            self.request();
        }
    }

    fn move_by(&mut self, by: i32, tx: &mut Tx) {
        let before = self.selected;
        if self.screen == Screen::Viewer {
            for _ in 0..by.unsigned_abs() {
                match self.neighbour(self.selected, by.signum()) {
                    Some(next) => self.selected = next,
                    None => break,
                }
            }
        } else {
            let last = self.entries.len().saturating_sub(1);
            self.selected = if by >= 0 {
                self.selected.saturating_add(by as usize).min(last)
            } else {
                self.selected
                    .saturating_sub(by.unsigned_abs() as usize)
                    .min(last)
            };
        }
        self.after_navigation(before, tx);
    }

    /// Selects entry `index`, or in the viewer the photo or video nearest to it.
    pub(crate) fn select(&mut self, index: usize, tx: &mut Tx) {
        let before = self.selected;
        self.selected = index.min(self.entries.len().saturating_sub(1));
        self.settle_viewer();
        self.after_navigation(before, tx);
    }

    /// Moves the viewer off an entry it cannot show, to the next one it can or else the one before.
    fn settle_viewer(&mut self) {
        if self.screen == Screen::Viewer
            && let Some(e) = self.entries.get(self.selected)
            && !viewable(e)
            && let Some(at) = self
                .neighbour(self.selected, 1)
                .or_else(|| self.neighbour(self.selected, -1))
        {
            self.selected = at;
        }
    }

    fn after_navigation(&mut self, before: usize, tx: &mut Tx) {
        if self.screen == Screen::Viewer {
            self.actual_pending = false;
            self.view = View::default();
            self.prune_px();
        }
        self.request();
        // Keep the selected tile on screen, with the same key `Back` reveals.
        if self.screen == Screen::Grid
            && self.selected != before
            && let Some(e) = self.entries.get(self.selected)
        {
            tx.scroll_into_view(e.path.to_string_lossy().into_owned());
        }
    }

    /// Keeps `Px` slots only for the current photo and its neighbours.
    fn prune_px(&mut self) {
        let keep: Vec<Arc<Path>> = [
            Some(self.selected),
            self.neighbour(self.selected, -1),
            self.neighbour(self.selected, 1),
        ]
        .into_iter()
        .flatten()
        .filter_map(|at| self.entries.get(at).map(|e| e.path.clone()))
        .collect();
        self.slots.retain(|(path, want), _| {
            !matches!(want, Want::Px(_)) || keep.iter().any(|kept| kept == path)
        });
    }

    fn drop_px(&mut self) {
        self.slots
            .retain(|(_, want), _| !matches!(want, Want::Px(_)));
    }

    /// Shows the selected photo in the viewer.
    pub(crate) fn show_viewer(&mut self) {
        self.screen = Screen::Viewer;
        self.actual_pending = false;
        self.view = View::default();
        self.request();
    }

    fn open(&mut self, tx: &mut Tx) {
        let Some(e) = self.entries.get(self.selected) else {
            return;
        };
        let kind = e.kind;
        let path = e.path.clone();
        match kind {
            Kind::Image => self.show_viewer(),
            Kind::Video | Kind::Other => {
                if let Err(error) = tx.open_path(path.as_ref()) {
                    self.error = Some(format!("couldn't open {}: {error}", path.display()));
                }
            }
            Kind::Folder => self.go(path.to_path_buf()),
        }
    }

    fn back(&mut self, tx: &mut Tx) {
        if self.screen != Screen::Viewer {
            return;
        }
        self.screen = Screen::Grid;
        self.actual_pending = false;
        self.drop_px();
        self.request();
        if let Some(e) = self.entries.get(self.selected) {
            tx.scroll_into_view(e.path.to_string_lossy().into_owned());
        }
    }

    /// Opens `dir` and records it in `history`, dropping the entries ahead of `history_at`.
    pub(crate) fn go(&mut self, dir: PathBuf) {
        if !self.load(dir.clone()) {
            return;
        }
        self.push_history(dir);
    }

    /// Drops every entry after `history_at`, then pushes `dir` unless it is the last entry.
    fn push_history(&mut self, dir: PathBuf) {
        self.history.truncate(self.history_at + 1);
        if self.history.last() != Some(&dir) {
            self.history.push(dir);
        }
        if self.history.len() > HISTORY_LEN {
            let drop = self.history.len() - HISTORY_LEN;
            self.history.drain(..drop);
        }
        self.history_at = self.history.len() - 1;
    }

    /// Lists `dir` and shows it in the grid. Returns true when the folder was listed.
    fn load(&mut self, dir: PathBuf) -> bool {
        match self.list(&dir, self.sort) {
            Ok((subdirs, entries)) => {
                self.dir = dir;
                self.subdirs = subdirs;
                self.entries = entries;
                self.screen = Screen::Grid;
                self.selected = 0;
                self.slots.clear();
                self.actual_pending = false;
                self.marked.clear();
                self.marquee = None;
                self.details.clear();
                self.picked = false;
                self.anchor = 0;
                self.confirm_delete = None;
                self.error = None;
                let home = home_dir();
                let deep = self.deep(&self.dir, &home);
                if let Some(loader) = &self.loader {
                    loader.fill(self.dir.clone(), deep);
                }
                self.request();
                true
            }
            Err(error) => {
                self.error = Some(format!("{}: {error}", dir.display()));
                false
            }
        }
    }

    /// Opens the folder before `history_at` and selects the one it left.
    fn history_back(&mut self, tx: &mut Tx) {
        if self.screen != Screen::Grid || self.history_at == 0 {
            return;
        }
        let from = self.dir.clone();
        let at = self.history_at;
        self.history_at -= 1;
        let target = self.history[self.history_at].clone();
        if self.load(target) {
            if let Some(index) = self.entries.iter().position(|e| e.path.as_ref() == from) {
                self.select(index, tx);
            }
        } else {
            self.history_at = at;
        }
    }

    /// Opens the folder after `history_at`.
    fn history_forward(&mut self) {
        if self.screen != Screen::Grid || self.history_at + 1 >= self.history.len() {
            return;
        }
        let at = self.history_at;
        self.history_at += 1;
        let target = self.history[self.history_at].clone();
        if !self.load(target) {
            self.history_at = at;
        }
    }

    fn set_sort(&mut self, sort: Sort) {
        if sort == self.sort {
            return;
        }
        if self.relist(sort) {
            self.sort = sort;
            self.save_prefs();
        }
    }

    /// Lists `self.dir` again with `sort`, keeping the selection by path and asking the loader.
    ///
    /// Returns true when the listing worked.
    pub(crate) fn relist(&mut self, sort: Sort) -> bool {
        let selected = self.entries.get(self.selected).map(|e| e.path.clone());
        let anchor = self.entries.get(self.anchor).map(|e| e.path.clone());
        match self.list(&self.dir, sort) {
            Ok((subdirs, entries)) => {
                self.subdirs = subdirs;
                self.entries = entries;
                self.selected = selected
                    .and_then(|path| self.entries.iter().position(|e| e.path == path))
                    .unwrap_or(self.selected)
                    .min(self.entries.len().saturating_sub(1));
                if let Some(path) = anchor {
                    self.anchor = self
                        .entries
                        .iter()
                        .position(|e| e.path == path)
                        .unwrap_or(self.anchor);
                }
                self.sync_marks();
                self.request();
                true
            }
            Err(error) => {
                self.error = Some(format!("{}: {error}", self.dir.display()));
                false
            }
        }
    }

    /// Lists `dir` for the grid: the folder paths for `subdirs` and what `show_folders` shows.
    fn list(&self, dir: &Path, sort: Sort) -> io::Result<(Vec<PathBuf>, Vec<Entry>)> {
        let (folders, mut files) = crate::fsmodel::list_with(dir, sort, self.show_hidden)?;
        if let Some(pick) = &self.pick {
            files.retain(|e| pick::shows(pick, e));
        }
        let subdirs = folders.iter().map(|e| e.path.to_path_buf()).collect();
        Ok((
            subdirs,
            crate::fsmodel::shown_entries(self.show_folders, folders, files),
        ))
    }

    fn rescan(&mut self) {
        let selected = self.entries.get(self.selected).map(|e| e.path.clone());
        let anchor = self.entries.get(self.anchor).map(|e| e.path.clone());
        let old: HashMap<Arc<Path>, i64> = self
            .entries
            .iter()
            .map(|e| (e.path.clone(), e.mtime))
            .collect();
        match self.list(&self.dir, self.sort) {
            Ok((subdirs, entries)) => {
                self.subdirs = subdirs;
                self.entries = entries;
                let new: HashMap<Arc<Path>, i64> = self
                    .entries
                    .iter()
                    .map(|e| (e.path.clone(), e.mtime))
                    .collect();
                self.selected = selected
                    .and_then(|path| self.entries.iter().position(|e| e.path == path))
                    .unwrap_or(self.selected)
                    .min(self.entries.len().saturating_sub(1));
                self.slots
                    .retain(|(path, _), _| match (old.get(path), new.get(path)) {
                        (Some(before), Some(now)) => before == now,
                        _ => false,
                    });
                if let Some(path) = anchor {
                    self.anchor = self
                        .entries
                        .iter()
                        .position(|e| e.path == path)
                        .unwrap_or(self.anchor);
                }
                self.sync_marks();
                if let Some(confirm) = self.confirm_delete.as_mut() {
                    confirm.retain(|path| new.contains_key(path));
                    if confirm.is_empty() {
                        self.confirm_delete = None;
                    }
                }
                self.error = None;
                self.request();
            }
            Err(error) => {
                self.error = Some(format!("{}: {error}", self.dir.display()));
            }
        }
    }

    fn confirm_delete(&mut self, tx: &mut Tx) {
        let Some(paths) = self.confirm_delete.take() else {
            return;
        };
        let shown = match paths.len() {
            1 => paths[0].display().to_string(),
            count => format!("{count} files"),
        };
        let queued = paths.clone();
        if let Err(error) = tx.trash_paths(queued, move |state: &mut State, result, _| {
            state.trash_result(&paths, result)
        }) {
            self.error = Some(format!("couldn't move {shown} to Trash: {error}"));
        }
    }

    fn trash_result(&mut self, paths: &[Arc<Path>], result: Result<(), TrashError>) {
        match result {
            Ok(()) => {
                let mut indices = Vec::new();
                for path in paths {
                    if let Some(index) = self.entries.iter().position(|e| &e.path == path) {
                        self.slots.retain(|(slot, _), _| slot != path);
                        indices.push(index);
                    }
                }
                indices.sort_unstable();
                let removed = indices.len();
                for index in indices.iter().rev() {
                    self.entries.remove(*index);
                }
                if removed > 0 {
                    let after = indices[removed - 1] + 1 - removed;
                    self.selected = after.min(self.entries.len().saturating_sub(1));
                    self.settle_viewer();
                    self.sync_marks();
                    self.request();
                }
            }
            Err(error) => {
                self.error = Some(match paths {
                    [one] => format!("couldn't move {} to Trash: {error}", one.display()),
                    many => format!("couldn't move {} files to Trash: {error}", many.len()),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::{Delivery, deliver};
    use crate::types::{Tier, Want};
    use rune::{Pixels, TrashError};
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, UNIX_EPOCH};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let mut p = std::env::temp_dir();
            p.push(format!("fondly-s4b-{}-{}-{}", std::process::id(), tag, n));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).expect("create temp dir");
            TempDir(p)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn file(&self, name: &str, secs: u64) -> PathBuf {
            let p = self.0.join(name);
            fs::write(&p, vec![0u8; 3]).expect("write temp file");
            set_mtime(&p, secs);
            p
        }

        fn dir(&self, name: &str) -> PathBuf {
            let p = self.0.join(name);
            fs::create_dir_all(&p).expect("create temp dir");
            p
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn set_mtime(path: &Path, secs: u64) {
        let f = fs::OpenOptions::new()
            .write(true)
            .open(path)
            .expect("open temp file");
        let t = UNIX_EPOCH + Duration::from_secs(secs);
        f.set_times(fs::FileTimes::new().set_modified(t))
            .expect("set mtime");
    }

    fn load(s: &mut State, dir: &Path) {
        let mut tx = Tx::default();
        s.apply(Action::Go(dir.to_path_buf()), &mut tx);
    }

    fn names(s: &State) -> Vec<&str> {
        s.entries.iter().map(|e| &*e.name).collect()
    }

    fn marked_names(s: &State) -> Vec<&str> {
        s.marked
            .iter()
            .map(|p| p.file_name().and_then(|n| n.to_str()).unwrap_or_default())
            .collect()
    }

    fn path_named(s: &State, name: &str) -> Arc<Path> {
        s.entries
            .iter()
            .find(|e| &*e.name == name)
            .unwrap_or_else(|| panic!("no entry {name}"))
            .path
            .clone()
    }

    fn full_key(s: &State) -> SlotKey {
        let e = &s.entries[s.selected];
        (e.path.clone(), Want::Px(8192))
    }

    fn ready(w: u32, h: u32) -> Slot {
        Slot::Ready(Pixels::from_rgba(
            w,
            h,
            vec![255u8; (w as usize) * (h as usize) * 4],
        ))
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.001
    }

    #[test]
    fn go_lists_folder_and_selects_the_first_item() {
        let tmp = TempDir::new("go");
        for (i, n) in ["a.jpg", "b.jpg", "c.jpg"].iter().enumerate() {
            tmp.file(n, 1_700_000_100 + i as u64);
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        assert_eq!(names(&s), ["a.jpg", "b.jpg", "c.jpg"]);
        assert_eq!(s.selected, 0);
        assert!(s.error.is_none());
    }

    #[test]
    fn go_failure_keeps_the_folder_and_sets_an_error() {
        let tmp = TempDir::new("go-bad");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = State::new(tmp.path().to_path_buf());
        load(&mut s, tmp.path());
        let entries: Vec<String> = names(&s).into_iter().map(String::from).collect();
        let missing = tmp.path().join("missing");
        let mut tx = Tx::default();
        s.apply(Action::Go(missing.clone()), &mut tx);
        assert_eq!(s.dir, tmp.path());
        assert_eq!(names(&s), entries);
        let error = s.error.as_deref().expect("error set");
        assert!(error.contains("missing"), "{error}");
        assert_eq!(s.slots.len(), 0);
    }

    #[test]
    fn deep_only_at_or_below_root_or_a_bookmark() {
        let tmp = TempDir::new("deep");
        let root = tmp.dir("root");
        let other = tmp.dir("other");
        let under = tmp.dir("root/inner");
        let home = Path::new("/h/example");
        let mut s = State::new(root.clone());
        s.root = Some(root.clone());
        s.bookmarks = vec![("other".into(), other.clone())];
        assert!(s.deep(&root, home));
        assert!(s.deep(&under, home));
        assert!(!s.deep(tmp.path(), home));
        assert!(s.deep(&other, home));
        let inside = other.join("inside");
        assert!(s.deep(&inside, home));
    }

    #[test]
    fn deep_is_false_at_home_slash_and_mount_roots() {
        let home = Path::new("/h/example");
        let photos = home.join("photos");
        let mut s = State::new(home.to_path_buf());
        s.root = Some(home.to_path_buf());
        assert!(!s.deep(home, home), "HOME is never deep, even as the root");
        assert!(
            !s.deep(&photos, home),
            "a root at HOME does not make below deep"
        );
        s.root = None;
        s.bookmarks = vec![("home".into(), home.to_path_buf())];
        assert!(
            !s.deep(home, home),
            "HOME is never deep, even as a bookmark"
        );
        assert!(
            !s.deep(&photos, home),
            "a bookmark at HOME does not make below deep"
        );

        let root_dir = Path::new("/");
        let mut s = State::new(root_dir.to_path_buf());
        s.root = Some(root_dir.to_path_buf());
        assert!(!s.deep(root_dir, home), "/ is never deep, even as the root");
        assert!(
            !s.deep(Path::new("/tmp"), home),
            "a root at / does not make below deep"
        );
        s.root = None;
        s.bookmarks = vec![("root".into(), root_dir.to_path_buf())];
        assert!(
            !s.deep(Path::new("/tmp"), home),
            "a bookmark at / does not make below deep"
        );

        let mount = Path::new("/proc");
        let below = mount.join("sys");
        let mut s = State::new(mount.to_path_buf());
        s.root = Some(mount.to_path_buf());
        assert!(
            !s.deep(mount, home),
            "a mount root is not deep, even as the root"
        );
        assert!(
            s.deep(&below, home),
            "below a mount root that is the root stays deep"
        );
        s.root = None;
        s.bookmarks = vec![("mount".into(), mount.to_path_buf())];
        assert!(
            !s.deep(mount, home),
            "a mount root is not deep, even as a bookmark"
        );
        assert!(
            s.deep(&below, home),
            "below a mount root that is a bookmark stays deep"
        );
    }

    #[test]
    fn parent_goes_up_and_clamps_the_selection() {
        let tmp = TempDir::new("parent");
        let inner = tmp.dir("inner");
        for (i, n) in ["a.jpg", "b.jpg", "c.jpg"].iter().enumerate() {
            tmp.file(n, 1_700_000_100 + i as u64);
            fs::write(inner.join(n), vec![0u8; 3]).expect("write");
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, &inner);
        s.selected = 2;
        let mut tx = Tx::default();
        s.apply(Action::Parent, &mut tx);
        assert_eq!(s.dir, tmp.path());
        assert!(s.selected < s.entries.len().max(1));
    }

    #[test]
    fn move_and_row_clamp_and_never_wrap() {
        let tmp = TempDir::new("move");
        for (i, n) in ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg"]
            .iter()
            .enumerate()
        {
            tmp.file(n, 1_700_000_100 + i as u64);
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        let mut tx = Tx::default();
        s.apply(Action::Move(-1), &mut tx);
        assert_eq!(s.selected, 0);
        s.apply(Action::Move(1), &mut tx);
        assert_eq!(s.selected, 1);
        s.apply(Action::Move(100), &mut tx);
        assert_eq!(s.selected, 4);
        s.apply(Action::Move(-100), &mut tx);
        assert_eq!(s.selected, 0);
        s.cols = 2;
        s.apply(Action::Row(-1), &mut tx);
        assert_eq!(s.selected, 0);
        s.apply(Action::Row(1), &mut tx);
        assert_eq!(s.selected, 2);
        s.apply(Action::Row(1), &mut tx);
        assert_eq!(s.selected, 4);
    }

    #[test]
    fn first_last_and_select_clamp() {
        let tmp = TempDir::new("first-last");
        for (i, n) in ["a.jpg", "b.jpg", "c.jpg"].iter().enumerate() {
            tmp.file(n, 1_700_000_100 + i as u64);
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        let mut tx = Tx::default();
        s.apply(Action::Last, &mut tx);
        assert_eq!(s.selected, 2);
        s.apply(Action::First, &mut tx);
        assert_eq!(s.selected, 0);
        s.apply(Action::Select(99), &mut tx);
        assert_eq!(s.selected, 2);
        s.apply(Action::Select(0), &mut tx);
        assert_eq!(s.selected, 0);
    }

    #[test]
    fn grid_navigation_scrolls_the_selected_tile_into_view() {
        let tmp = TempDir::new("scroll");
        for (i, n) in ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg"]
            .iter()
            .enumerate()
        {
            tmp.file(n, 1_700_000_100 + i as u64);
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.cols = 2;
        for action in [
            Action::Move(1),
            Action::Row(1),
            Action::First,
            Action::Last,
            Action::Select(2),
        ] {
            let mut tx = Tx::default();
            s.apply(action, &mut tx);
            let key = s.entries[s.selected].path.to_string_lossy().into_owned();
            let reveal = tx
                .cold()
                .and_then(|cold| cold.scroll_to.last())
                .expect("scrolls the selected tile");
            assert_eq!(reveal.key, key, "same key Back uses");
        }
    }

    #[test]
    fn viewer_moves_reset_the_view_and_drop_far_px_slots() {
        let tmp = TempDir::new("viewer-move");
        for (i, n) in ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg"]
            .iter()
            .enumerate()
        {
            tmp.file(n, 1_700_000_100 + i as u64);
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.screen = Screen::Viewer;
        s.selected = 2;
        s.view = View {
            zoom: 2.0,
            pan: [10.0, 10.0],
            quarter_turns: 1,
        };
        for i in 0..5 {
            let path = s.entries[i].path.clone();
            s.slots
                .insert((path, Want::Px(2000)), Slot::Failed("slot".into()));
        }
        let thumb = (s.entries[0].path.clone(), Want::Thumb(Tier::Large));
        s.slots.insert(thumb.clone(), Slot::Failed("thumb".into()));
        let mut tx = Tx::default();
        s.apply(Action::Move(1), &mut tx);
        assert_eq!(s.selected, 3);
        assert_eq!(s.view, View::default());
        assert!(s.slots.contains_key(&thumb), "thumb slots stay");
        for i in [0, 1] {
            let path = s.entries[i].path.clone();
            assert!(!s.slots.contains_key(&(path, Want::Px(2000))));
        }
        for i in 2..5 {
            let path = s.entries[i].path.clone();
            assert!(s.slots.contains_key(&(path, Want::Px(2000))));
        }
    }

    #[test]
    fn grid_zoom_steps_and_clamps_then_resets() {
        let mut s = State::new(PathBuf::from("/tmp"));
        s.grid_w = 1_000.0;
        s.cell = DEFAULT_CELL;
        let mut tx = Tx::default();
        s.apply(Action::ZoomIn, &mut tx);
        assert!(approx(s.cell, 240.0), "{}", s.cell);
        s.apply(Action::ZoomOut, &mut tx);
        assert!(approx(s.cell, 200.0), "{}", s.cell);
        for _ in 0..20 {
            s.apply(Action::ZoomIn, &mut tx);
        }
        assert!(s.cell <= 1_000.0);
        s.apply(Action::ZoomReset, &mut tx);
        assert_eq!(s.cell, DEFAULT_CELL);
    }

    #[test]
    fn grid_zoom_keeps_the_selected_tile_in_view() {
        let tmp = TempDir::new("zoom-scroll");
        for (i, n) in ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg"]
            .iter()
            .enumerate()
        {
            tmp.file(n, 1_700_000_100 + i as u64);
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.grid_w = 1_000.0;
        s.selected = 3;
        let key = s.entries[3].path.to_string_lossy().into_owned();
        for action in [Action::ZoomIn, Action::ZoomOut, Action::ZoomReset] {
            let mut tx = Tx::default();
            s.apply(action, &mut tx);
            let reveal = tx
                .cold()
                .and_then(|cold| cold.scroll_to.last())
                .expect("zooming scrolls the selected tile into view");
            assert_eq!(reveal.key, key, "same key Back uses");
        }
    }

    #[test]
    fn viewer_zoom_in_out_and_reset() {
        let tmp = TempDir::new("viewer-zoom");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = State::new(tmp.path().to_path_buf());
        load(&mut s, tmp.path());
        s.scale = 1.0;
        s.win = [500.0, 400.0];
        s.screen = Screen::Viewer;
        let path = s.entries[0].path.clone();
        s.slots.insert((path, Want::Px(1000)), ready(1000, 800));
        let mut tx = Tx::default();
        s.apply(Action::ZoomIn, &mut tx);
        assert!(s.view.zoom > 1.0, "{}", s.view.zoom);
        s.apply(Action::ZoomOut, &mut tx);
        assert!(approx(s.view.zoom, 1.0), "{}", s.view.zoom);
        s.apply(Action::ZoomOut, &mut tx);
        assert!(approx(s.view.zoom, 1.0), "{}", s.view.zoom);
        s.apply(Action::ZoomIn, &mut tx);
        s.apply(Action::ZoomReset, &mut tx);
        assert!(approx(s.view.zoom, 1.0), "{}", s.view.zoom);
        assert_eq!(s.view.pan, [0.0, 0.0]);
    }

    #[test]
    fn actual_size_uses_the_full_size_slot() {
        let tmp = TempDir::new("actual");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = State::new(tmp.path().to_path_buf());
        load(&mut s, tmp.path());
        s.screen = Screen::Viewer;
        s.scale = 2.0;
        s.win = [500.0, 300.0];
        let key = full_key(&s);
        s.slots.insert(key, ready(1000, 800));
        let mut tx = Tx::default();
        s.apply(Action::ActualSize, &mut tx);
        assert!(!s.actual_pending);
        assert_eq!(s.view.pan, [0.0, 0.0]);
        let fit = (500.0f32 / 1000.0).min(300.0 / 800.0);
        assert!(approx(s.view.zoom * fit * 2.0, 1.0), "{}", s.view.zoom);
    }

    #[test]
    fn actual_size_waits_for_the_full_size_photo() {
        let tmp = TempDir::new("actual-pending");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = State::new(tmp.path().to_path_buf());
        load(&mut s, tmp.path());
        s.screen = Screen::Viewer;
        s.scale = 2.0;
        s.win = [500.0, 300.0];
        let mut tx = Tx::default();
        s.apply(Action::ActualSize, &mut tx);
        assert!(s.actual_pending, "waits for the original");
        assert!(approx(s.view.zoom, 1.0));
        let key = full_key(&s);
        s.slots.insert(key.clone(), ready(1000, 800));
        s.note_slot(&key);
        assert!(!s.actual_pending);
        let fit = (500.0f32 / 1000.0).min(300.0 / 800.0);
        assert!(approx(s.view.zoom * fit * 2.0, 1.0));
    }

    #[test]
    fn a_failed_original_clears_actual_pending() {
        let tmp = TempDir::new("actual-failed");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = State::new(tmp.path().to_path_buf());
        load(&mut s, tmp.path());
        s.screen = Screen::Viewer;
        s.scale = 2.0;
        s.win = [500.0, 300.0];
        let mut tx = Tx::default();
        s.apply(Action::ActualSize, &mut tx);
        assert!(s.actual_pending, "waits for the original");
        let key = full_key(&s);
        s.slots.insert(key.clone(), Slot::Failed("broken".into()));
        s.note_slot(&key);
        assert!(!s.actual_pending, "a failure ends the wait");
    }

    #[test]
    fn viewer_zoom_stops_at_thirty_two_when_the_size_is_known() {
        let tmp = TempDir::new("viewer-max");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = State::new(tmp.path().to_path_buf());
        load(&mut s, tmp.path());
        s.screen = Screen::Viewer;
        s.scale = 1.0;
        s.win = [500.0, 400.0];
        let path = s.entries[0].path.clone();
        s.slots.insert((path, Want::Px(1000)), ready(1000, 800));
        let mut tx = Tx::default();
        for _ in 0..60 {
            s.apply(Action::ZoomIn, &mut tx);
        }
        assert!(s.view.zoom <= 32.001, "{}", s.view.zoom);
        assert!(s.view.zoom > 31.0, "{}", s.view.zoom);
    }

    #[test]
    fn open_enters_the_viewer_for_images_and_opens_videos_externally() {
        let tmp = TempDir::new("open");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.mp4", 1_700_000_101);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        let mut tx = Tx::default();
        s.apply(Action::Open, &mut tx);
        assert_eq!(s.screen, Screen::Viewer);
        assert_eq!(s.view, View::default());
        assert!(tx.cold().is_none(), "no external open for an image");
        s.apply(Action::Back, &mut tx);
        s.apply(Action::Move(1), &mut tx);
        assert_eq!(s.entries[s.selected].kind, Kind::Video);
        let mut tx = Tx::default();
        s.apply(Action::Open, &mut tx);
        assert_eq!(s.screen, Screen::Grid, "videos stay in the grid");
        assert!(tx.cold().is_some(), "the video was opened externally");
    }

    #[test]
    fn list_folder_open_enters_the_folder() {
        let tmp = TempDir::new("open-folder");
        let album = tmp.dir("album");
        fs::write(album.join("a.jpg"), vec![0u8; 3]).expect("write");
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        assert_eq!(names(&s), ["album"], "{:?}", names(&s));
        assert_eq!(s.entries[0].kind, Kind::Folder);
        s.selected = 0;
        let mut tx = Tx::default();
        s.apply(Action::Open, &mut tx);
        assert_eq!(s.dir, album);
        assert_eq!(s.screen, Screen::Grid, "a folder opens into the grid");
        assert_eq!(names(&s), ["a.jpg"]);
    }

    #[test]
    fn list_folder_toggle_hides_folders_and_keeps_the_selection() {
        let tmp = TempDir::new("toggle-off");
        let album = tmp.dir("album");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.jpg", 1_700_000_101);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        assert_eq!(names(&s), ["album", "a.jpg", "b.jpg"]);
        assert!(s.show_folders);
        s.selected = 2;
        let b = path_named(&s, "b.jpg");
        let mut tx = Tx::default();
        s.apply(Action::ToggleFolders, &mut tx);
        assert!(!s.show_folders);
        assert_eq!(names(&s), ["a.jpg", "b.jpg"]);
        assert_eq!(s.entries[s.selected].path, b, "selection kept by path");
        assert_eq!(s.subdirs, [album], "the sidebar still lists the folder");
    }

    #[test]
    fn list_folder_toggle_back_restores_them() {
        let tmp = TempDir::new("toggle-on");
        tmp.dir("album");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.jpg", 1_700_000_101);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.selected = 1;
        let a = path_named(&s, "a.jpg");
        let mut tx = Tx::default();
        s.apply(Action::ToggleFolders, &mut tx);
        s.apply(Action::ToggleFolders, &mut tx);
        assert!(s.show_folders);
        assert_eq!(names(&s), ["album", "a.jpg", "b.jpg"]);
        assert_eq!(s.entries[s.selected].path, a, "selection kept by path");
        assert_eq!(s.entries[0].kind, Kind::Folder);
    }

    #[test]
    fn list_folder_viewer_never_lands_on_a_folder() {
        let tmp = TempDir::new("viewer-folder");
        let album = tmp.dir("album");
        fs::write(album.join("inside.jpg"), vec![0u8; 3]).expect("write");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.jpg", 1_700_000_101);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        assert_eq!(names(&s), ["album", "a.jpg", "b.jpg"]);
        s.selected = 1;
        let mut tx = Tx::default();
        s.apply(Action::Open, &mut tx);
        assert_eq!(s.screen, Screen::Viewer);
        s.apply(Action::Move(-1), &mut tx);
        assert_eq!(s.selected, 1, "Move(-1) stops at the first file");
        s.apply(Action::Move(-100), &mut tx);
        assert_eq!(s.selected, 1, "Move(-100) stops at the first file");
        s.apply(Action::First, &mut tx);
        assert_eq!(s.selected, 1, "First goes to the first file in the viewer");
        assert_eq!(s.entries[s.selected].kind, Kind::Image);
    }

    #[test]
    fn list_folder_delete_ignores_a_folder() {
        let tmp = TempDir::new("delete-folder");
        let album = tmp.dir("album");
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        assert_eq!(names(&s), ["album"]);
        s.selected = 0;
        let mut tx = Tx::default();
        s.apply(Action::AskDelete, &mut tx);
        assert!(s.confirm_delete.is_none(), "a folder is never trashed");
        s.apply(Action::ConfirmDelete, &mut tx);
        assert!(tx.cold().is_none(), "no trash request");
        assert!(album.is_dir(), "the folder is still there");
    }

    #[test]
    fn list_folder_rescan_keeps_folders_first() {
        let tmp = TempDir::new("rescan-folders");
        tmp.dir("album");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.jpg", 1_700_000_101);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        assert_eq!(names(&s), ["album", "a.jpg", "b.jpg"]);
        fs::remove_file(tmp.path().join("a.jpg")).expect("remove");
        let mut tx = Tx::default();
        s.apply(Action::Rescan, &mut tx);
        assert_eq!(names(&s), ["album", "b.jpg"]);
        assert_eq!(s.entries[0].kind, Kind::Folder);
        assert_eq!(s.entries[s.selected].path, path_named(&s, "album"));
    }

    #[test]
    fn list_folder_sort_keeps_folders_first() {
        let tmp = TempDir::new("sort-folders");
        tmp.dir("album");
        tmp.file("a_20230101_000000.jpg", 1_700_000_100);
        tmp.file("b_20240101_000000.jpg", 1_700_000_101);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        assert_eq!(
            names(&s),
            ["album", "a_20230101_000000.jpg", "b_20240101_000000.jpg"]
        );
        let mut tx = Tx::default();
        s.apply(Action::SetSort(Sort::DateDesc), &mut tx);
        assert_eq!(
            names(&s),
            ["album", "b_20240101_000000.jpg", "a_20230101_000000.jpg"]
        );
        assert_eq!(s.entries[0].kind, Kind::Folder);
    }

    #[test]
    fn back_returns_to_the_grid_and_keeps_only_thumb_slots() {
        let tmp = TempDir::new("back");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = State::new(tmp.path().to_path_buf());
        load(&mut s, tmp.path());
        s.screen = Screen::Viewer;
        let path = s.entries[0].path.clone();
        s.slots
            .insert((path.clone(), Want::Px(2000)), Slot::Failed("px".into()));
        s.slots.insert(
            (path, Want::Thumb(Tier::Large)),
            Slot::Failed("thumb".into()),
        );
        let mut tx = Tx::default();
        s.apply(Action::Back, &mut tx);
        assert_eq!(s.screen, Screen::Grid);
        assert_eq!(s.slots.len(), 1);
        assert!(tx.cold().is_some(), "scrolls to the selected tile");
    }

    #[test]
    fn set_sort_keeps_the_same_file_selected() {
        let tmp = TempDir::new("sort");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.jpg", 1_700_000_101);
        tmp.file("c.jpg", 1_700_000_102);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.selected = 1;
        let selected = s.entries[1].path.clone();
        let mut tx = Tx::default();
        s.apply(Action::SetSort(Sort::DateDesc), &mut tx);
        assert_eq!(s.sort, Sort::DateDesc);
        assert_eq!(s.entries[s.selected].path, selected);
        assert_eq!(&*s.entries[s.selected].name, "b.jpg");
    }

    #[test]
    fn sort_by_keeps_the_selected_file_by_path() {
        use crate::types::{default_for, SortKey};

        let tmp = TempDir::new("sort-by-selected");
        let a = tmp.path().join("a.jpg");
        fs::write(&a, vec![0u8; 30]).expect("write a");
        set_mtime(&a, 1_700_000_100);
        let b = tmp.path().join("b.mp4");
        fs::write(&b, vec![0u8; 10]).expect("write b");
        set_mtime(&b, 1_700_000_300);
        let c = tmp.path().join("c.png");
        fs::write(&c, vec![0u8; 20]).expect("write c");
        set_mtime(&c, 1_700_000_200);

        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        assert_eq!(names(&s), ["a.jpg", "b.mp4", "c.png"]);
        s.selected = 1;
        let selected = s.entries[1].path.clone();

        let mut moved = false;
        for k in [SortKey::Date, SortKey::Name, SortKey::Size, SortKey::Type] {
            let sort = default_for(k);
            let mut tx = Tx::default();
            s.apply(Action::SetSort(sort), &mut tx);
            assert_eq!(s.sort, sort, "{k:?} sort not applied");
            assert_eq!(s.entries.len(), 3, "{k:?} sort changed the listing");
            assert_eq!(
                s.entries[s.selected].path, selected,
                "{k:?} sort lost the selected file"
            );
            assert_eq!(&*s.entries[s.selected].name, "b.mp4");
            moved |= s.selected != 1;
        }
        assert!(moved, "no sort moved the selected file, so the test proves nothing");
    }

    #[test]
    fn ask_delete_needs_a_selected_file() {
        let tmp = TempDir::new("ask-empty");
        let mut s = State::new(tmp.path().to_path_buf());
        load(&mut s, tmp.path());
        let mut tx = Tx::default();
        s.apply(Action::AskDelete, &mut tx);
        assert!(s.confirm_delete.is_none());
    }

    #[test]
    fn ask_delete_stores_the_selected_path() {
        let tmp = TempDir::new("ask");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.jpg", 1_700_000_101);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.selected = 1;
        let mut tx = Tx::default();
        s.apply(Action::AskDelete, &mut tx);
        assert_eq!(s.confirm_delete, Some(vec![s.entries[1].path.clone()]));
    }

    #[test]
    fn the_dialog_ignores_everything_but_confirm_cancel_and_rescan() {
        let tmp = TempDir::new("dialog");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.jpg", 1_700_000_101);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.selected = 1;
        let mut tx = Tx::default();
        s.apply(Action::AskDelete, &mut tx);
        let confirm = s.confirm_delete.clone().expect("dialog");
        let dir = s.dir.clone();
        let cell = s.cell;
        let sidebar = s.sidebar;
        s.apply(Action::Move(-1), &mut tx);
        s.apply(Action::Go(tmp.dir("other")), &mut tx);
        s.apply(Action::Sidebar, &mut tx);
        s.apply(Action::ZoomIn, &mut tx);
        s.apply(Action::FullScreen, &mut tx);
        assert_eq!(s.selected, 1);
        assert_eq!(s.dir, dir);
        assert_eq!(s.cell, cell);
        assert_eq!(s.sidebar, sidebar);
        assert_eq!(s.confirm_delete, Some(confirm));
        s.apply(Action::CancelDelete, &mut tx);
        assert!(s.confirm_delete.is_none());
    }

    #[test]
    fn confirm_delete_uses_the_stored_path_after_a_reorder() {
        let tmp = TempDir::new("confirm");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.jpg", 1_700_000_101);
        tmp.file("c.jpg", 1_700_000_102);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.selected = 1;
        let mut tx = Tx::default();
        s.apply(Action::AskDelete, &mut tx);
        let b = path_named(&s, "b.jpg");
        assert_eq!(s.confirm_delete, Some(vec![b.clone()]));
        tmp.file("0.jpg", 1_700_000_099);
        s.apply(Action::Rescan, &mut tx);
        assert_eq!(&*s.entries[s.selected].name, "b.jpg");
        s.apply(Action::ConfirmDelete, &mut tx);
        assert!(s.confirm_delete.is_none());
        assert!(s.entries.iter().any(|e| e.path == b), "async trash");
        assert!(tx.cold().is_some(), "trash request queued");
        s.trash_result(std::slice::from_ref(&b), Ok(()));
        assert_eq!(names(&s), ["0.jpg", "a.jpg", "c.jpg"]);
        assert_eq!(&*s.entries[s.selected].name, "c.jpg");
    }

    #[test]
    fn confirm_delete_failure_keeps_the_file_and_sets_an_error() {
        let tmp = TempDir::new("confirm-fail");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.jpg", 1_700_000_101);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.selected = 1;
        let mut tx = Tx::default();
        s.apply(Action::AskDelete, &mut tx);
        let b = path_named(&s, "b.jpg");
        s.apply(Action::ConfirmDelete, &mut tx);
        s.trash_result(
            std::slice::from_ref(&b),
            Err(TrashError::Failed("locked".into())),
        );
        assert_eq!(names(&s), ["a.jpg", "b.jpg"]);
        let error = s.error.as_deref().expect("error");
        assert!(error.contains("locked"), "{error}");
    }

    /// The card's own tests, under a `marked` module so `cargo test marked` runs them all.
    mod marked {
        use super::*;

        #[test]
        fn a_ctrl_click_adds_to_the_marked_files() {
            let tmp = TempDir::new("mark-toggle");
            tmp.dir("album");
            tmp.file("a.jpg", 1_700_000_100);
            tmp.file("b.jpg", 1_700_000_101);
            tmp.file("c.jpg", 1_700_000_102);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, tmp.path());
            assert_eq!(names(&s), ["album", "a.jpg", "b.jpg", "c.jpg"]);
            let mut tx = Tx::default();
            s.apply(Action::ToggleMark(1), &mut tx);
            assert_eq!(s.selected, 1);
            assert_eq!(s.anchor, 1, "the clicked tile is the new anchor");
            assert_eq!(marked_names(&s), ["a.jpg"]);
            s.apply(Action::ToggleMark(3), &mut tx);
            assert_eq!(
                marked_names(&s),
                ["a.jpg", "c.jpg"],
                "entry order, not click order"
            );
            assert_eq!(s.anchor, 3);
            s.apply(Action::ToggleMark(1), &mut tx);
            assert_eq!(marked_names(&s), ["c.jpg"], "a second click unmarks");
            s.apply(Action::ToggleMark(0), &mut tx);
            assert_eq!(s.selected, 0);
            assert_eq!(marked_names(&s), ["c.jpg"], "a folder is only selected");
            assert_eq!(s.anchor, 0);
        }

        #[test]
        fn a_shift_click_marks_the_range_from_the_anchor() {
            let tmp = TempDir::new("mark-range");
            tmp.dir("album");
            tmp.file("a.jpg", 1_700_000_100);
            tmp.file("b.jpg", 1_700_000_101);
            tmp.file("c.jpg", 1_700_000_102);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, tmp.path());
            let mut tx = Tx::default();
            s.apply(Action::ToggleMark(1), &mut tx);
            s.apply(Action::MarkTo(3), &mut tx);
            assert_eq!(marked_names(&s), ["a.jpg", "b.jpg", "c.jpg"]);
            assert_eq!(s.selected, 3);
            assert_eq!(s.anchor, 1, "the range still grows from the first click");

            let back = TempDir::new("mark-range-back");
            back.dir("album");
            back.file("a.jpg", 1_700_000_100);
            back.file("b.jpg", 1_700_000_101);
            back.file("c.jpg", 1_700_000_102);
            let mut s = State::new(back.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, back.path());
            s.apply(Action::ToggleMark(2), &mut tx);
            s.apply(Action::MarkTo(0), &mut tx);
            assert_eq!(marked_names(&s), ["a.jpg", "b.jpg"]);
            assert_eq!(s.selected, 0);
        }

        #[test]
        fn mark_all_marks_every_file_and_no_folder() {
            let tmp = TempDir::new("mark-all");
            tmp.dir("album");
            tmp.file("a.jpg", 1_700_000_100);
            tmp.file("b.jpg", 1_700_000_101);
            tmp.file("c.mov", 1_700_000_102);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, tmp.path());
            let mut tx = Tx::default();
            s.apply(Action::MarkAll, &mut tx);
            assert_eq!(marked_names(&s), ["a.jpg", "b.jpg", "c.mov"]);
            assert_eq!(s.marked.len(), 3, "the folder is never marked");
        }

        #[test]
        fn arrows_clear_the_marked_files() {
            let tmp = TempDir::new("mark-clear");
            tmp.dir("album");
            tmp.file("a.jpg", 1_700_000_100);
            tmp.file("b.jpg", 1_700_000_101);
            tmp.file("c.jpg", 1_700_000_102);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, tmp.path());
            let mut tx = Tx::default();
            let mark_two = |s: &mut State, tx: &mut Tx| {
                s.apply(Action::ToggleMark(1), tx);
                s.apply(Action::ToggleMark(2), tx);
            };
            for action in [
                Action::Select(0),
                Action::Move(1),
                Action::Row(1),
                Action::First,
                Action::Last,
                Action::Type("a".into()),
            ] {
                mark_two(&mut s, &mut tx);
                assert_eq!(s.marked.len(), 2, "two marked files before {action:?}");
                s.apply(action.clone(), &mut tx);
                assert!(s.marked.is_empty(), "{action:?} clears the marks");
            }
        }

        #[test]
        fn ask_delete_targets_the_marked_files() {
            let tmp = TempDir::new("mark-ask");
            tmp.file("a.jpg", 1_700_000_100);
            tmp.file("b.jpg", 1_700_000_101);
            tmp.file("c.jpg", 1_700_000_102);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, tmp.path());
            let mut tx = Tx::default();
            s.apply(Action::ToggleMark(0), &mut tx);
            s.apply(Action::ToggleMark(1), &mut tx);
            s.apply(Action::ToggleMark(2), &mut tx);
            s.apply(Action::ToggleMark(2), &mut tx);
            assert_eq!(s.selected, 2, "the unmarked tile is selected");
            s.apply(Action::AskDelete, &mut tx);
            let a = path_named(&s, "a.jpg");
            let b = path_named(&s, "b.jpg");
            assert_eq!(
                s.confirm_delete,
                Some(vec![a, b]),
                "the dialog lists the marked files, not the selected one"
            );
        }

        #[test]
        fn confirm_delete_trashes_the_marked_files_in_one_request() {
            let tmp = TempDir::new("mark-confirm");
            tmp.file("a.jpg", 1_700_000_100);
            tmp.file("b.jpg", 1_700_000_101);
            tmp.file("c.jpg", 1_700_000_102);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, tmp.path());
            let mut tx = Tx::default();
            s.apply(Action::ToggleMark(0), &mut tx);
            s.apply(Action::ToggleMark(1), &mut tx);
            s.apply(Action::AskDelete, &mut tx);
            let a = path_named(&s, "a.jpg");
            let b = path_named(&s, "b.jpg");
            s.apply(Action::ConfirmDelete, &mut tx);
            assert!(s.confirm_delete.is_none());
            assert_eq!(names(&s), ["a.jpg", "b.jpg", "c.jpg"], "async trash");
            assert!(tx.cold().is_some(), "trash request queued");
            s.trash_result(&[a, b], Ok(()));
            assert_eq!(names(&s), ["c.jpg"]);
            assert_eq!(s.selected, 0, "the entry after the last one removed");
            assert!(s.marked.is_empty(), "trashed files are no longer marked");
        }

        #[test]
        fn rescan_keeps_marked_files_that_are_still_listed() {
            let tmp = TempDir::new("mark-rescan");
            let a = tmp.file("a.jpg", 1_700_000_100);
            let c = tmp.file("c.jpg", 1_700_000_102);
            tmp.file("b.jpg", 1_700_000_101);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, tmp.path());
            let mut tx = Tx::default();
            s.apply(Action::ToggleMark(0), &mut tx);
            s.apply(Action::ToggleMark(2), &mut tx);
            s.apply(Action::AskDelete, &mut tx);
            assert_eq!(marked_names(&s), ["a.jpg", "c.jpg"]);
            fs::remove_file(&c).expect("remove");
            s.apply(Action::Rescan, &mut tx);
            assert_eq!(names(&s), ["a.jpg", "b.jpg"]);
            assert_eq!(marked_names(&s), ["a.jpg"], "the listed mark survives");
            assert_eq!(
                s.confirm_delete,
                Some(vec![path_named(&s, "a.jpg")]),
                "the dialog keeps the listed file"
            );
            fs::remove_file(&a).expect("remove");
            s.apply(Action::Rescan, &mut tx);
            assert!(s.confirm_delete.is_none(), "no listed file is left");
            assert!(s.marked.is_empty());
        }

        #[test]
        fn the_viewer_ignores_marked_files() {
            let tmp = TempDir::new("mark-viewer");
            tmp.file("a.jpg", 1_700_000_100);
            tmp.file("b.jpg", 1_700_000_101);
            tmp.file("c.jpg", 1_700_000_102);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, tmp.path());
            let mut tx = Tx::default();
            s.apply(Action::ToggleMark(0), &mut tx);
            s.apply(Action::ToggleMark(2), &mut tx);
            assert_eq!(marked_names(&s), ["a.jpg", "c.jpg"]);
            s.apply(Action::Open, &mut tx);
            assert_eq!(s.screen, Screen::Viewer);
            s.apply(Action::AskDelete, &mut tx);
            let c = path_named(&s, "c.jpg");
            assert_eq!(
                s.confirm_delete,
                Some(vec![c]),
                "the viewer asks about its own photo only"
            );
        }
    }

    /// The card's own tests, under a `menu` module so `cargo test menu` runs them all.
    mod menu {
        use super::*;

        #[test]
        fn open_menu_targets_that_tile_and_selects_it() {
            let tmp = TempDir::new("menu-open");
            tmp.dir("album");
            tmp.file("a.jpg", 1_700_000_100);
            tmp.file("b.jpg", 1_700_000_101);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, tmp.path());
            let mut tx = Tx::default();
            s.apply(Action::OpenMenu(2, [120.5, 40.0]), &mut tx);
            assert_eq!(s.selected, 2, "the menu's tile is selected");
            assert_eq!(
                s.menu,
                Some(Menu {
                    at: 2,
                    x: 120.5,
                    y: 40.0
                })
            );
        }

        #[test]
        fn any_other_action_closes_the_menu() {
            let tmp = TempDir::new("menu-other");
            tmp.file("a.jpg", 1_700_000_100);
            tmp.file("b.jpg", 1_700_000_101);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, tmp.path());
            let mut tx = Tx::default();
            s.apply(Action::OpenMenu(1, [10.0, 20.0]), &mut tx);
            assert!(s.menu.is_some());
            s.apply(Action::Select(0), &mut tx);
            assert!(s.menu.is_none(), "Select closed the menu");
            s.apply(Action::OpenMenu(1, [10.0, 20.0]), &mut tx);
            assert!(s.menu.is_some());
            s.apply(Action::Move(1), &mut tx);
            assert!(s.menu.is_none(), "Move closed the menu");
        }

        #[test]
        fn close_menu_closes_it() {
            let tmp = TempDir::new("menu-close");
            tmp.file("a.jpg", 1_700_000_100);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, tmp.path());
            let mut tx = Tx::default();
            s.apply(Action::OpenMenu(0, [10.0, 20.0]), &mut tx);
            assert!(s.menu.is_some());
            s.apply(Action::CloseMenu, &mut tx);
            assert!(s.menu.is_none());
            assert_eq!(s.selected, 0, "closing the menu keeps the selection");
        }

        #[test]
        fn the_menu_is_grid_only() {
            let tmp = TempDir::new("menu-viewer");
            tmp.file("a.jpg", 1_700_000_100);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            load(&mut s, tmp.path());
            let mut tx = Tx::default();
            s.apply(Action::Open, &mut tx);
            assert_eq!(s.screen, Screen::Viewer);
            s.apply(Action::OpenMenu(0, [10.0, 20.0]), &mut tx);
            assert!(s.menu.is_none(), "the viewer opens no tile menu");
        }
    }

    #[test]
    fn rescan_keeps_the_selection_by_path() {
        let tmp = TempDir::new("rescan");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.jpg", 1_700_000_101);
        tmp.file("c.jpg", 1_700_000_102);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.selected = 1;
        let b = path_named(&s, "b.jpg");
        fs::remove_file(tmp.path().join("a.jpg")).expect("remove");
        let mut tx = Tx::default();
        s.apply(Action::Rescan, &mut tx);
        assert_eq!(names(&s), ["b.jpg", "c.jpg"]);
        assert_eq!(s.entries[s.selected].path, b);
    }

    #[test]
    fn rescan_drops_slots_of_files_whose_mtime_changed() {
        let tmp = TempDir::new("rescan-slots");
        let a = tmp.file("a.jpg", 1_700_000_100);
        let b = tmp.file("b.jpg", 1_700_000_101);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        let ka = (Arc::from(a.as_path()), Want::Thumb(Tier::Large));
        let kb = (Arc::from(b.as_path()), Want::Thumb(Tier::Large));
        s.slots.insert(ka.clone(), Slot::Failed("a".into()));
        s.slots.insert(kb.clone(), Slot::Failed("b".into()));
        set_mtime(&b, 1_700_000_200);
        let mut tx = Tx::default();
        s.apply(Action::Rescan, &mut tx);
        assert!(s.slots.contains_key(&ka));
        assert!(!s.slots.contains_key(&kb));
    }

    #[test]
    fn rescan_clears_the_dialog_when_its_file_is_gone() {
        let tmp = TempDir::new("rescan-dialog");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.jpg", 1_700_000_101);
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.selected = 0;
        let mut tx = Tx::default();
        s.apply(Action::AskDelete, &mut tx);
        assert!(s.confirm_delete.is_some());
        fs::remove_file(tmp.path().join("a.jpg")).expect("remove");
        s.apply(Action::Rescan, &mut tx);
        assert!(s.confirm_delete.is_none());
        assert_eq!(names(&s), ["b.jpg"]);
    }

    #[test]
    fn request_asks_visible_then_ahead_then_behind() {
        let tmp = TempDir::new("jobs-grid");
        for i in 0..20 {
            tmp.file(&format!("{i}.jpg"), 1_700_000_100 + i);
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.scale = 1.0;
        s.visible = 8..11;
        let jobs = s.jobs();
        let order: Vec<String> = jobs
            .iter()
            .map(|j| j.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        let want = [
            "8.jpg", "9.jpg", "10.jpg", "11.jpg", "12.jpg", "13.jpg", "5.jpg", "6.jpg", "7.jpg",
        ];
        assert_eq!(order, want, "one screen each way, nothing farther");
        assert_eq!(jobs.len(), 9);
        assert!(jobs.iter().all(|j| j.want == Want::Thumb(Tier::Large)));
    }

    #[test]
    fn request_skips_jobs_whose_exact_slot_exists() {
        let tmp = TempDir::new("jobs-skip");
        for i in 0..3 {
            tmp.file(&format!("{i}.jpg"), 1_700_000_100 + i);
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.visible = 0..2;
        let key = (s.entries[0].path.clone(), Want::Thumb(Tier::Large));
        s.slots.insert(key, Slot::Failed("done".into()));
        let jobs = s.jobs();
        assert_eq!(jobs.len(), 2);
        assert!(!jobs.iter().any(|j| j.path == s.entries[0].path));
    }

    #[test]
    fn request_viewer_asks_current_next_previous_and_the_original_when_zoomed() {
        let tmp = TempDir::new("jobs-viewer");
        for i in 0..5 {
            tmp.file(&format!("{i}.jpg"), 1_700_000_100 + i);
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.screen = Screen::Viewer;
        s.selected = 2;
        s.win = [1000.0, 800.0];
        s.scale = 2.0;
        let jobs = s.jobs();
        assert_eq!(jobs.len(), 3);
        assert_eq!(jobs[0].path, s.entries[2].path);
        assert_eq!(jobs[1].path, s.entries[3].path);
        assert_eq!(jobs[2].path, s.entries[1].path);
        assert!(jobs.iter().all(|j| j.want == Want::Px(2000)));
        s.view = View {
            zoom: 2.0,
            ..Default::default()
        };
        let jobs = s.jobs();
        assert_eq!(jobs.len(), 4);
        assert_eq!(jobs[3].path, s.entries[2].path);
        assert_eq!(jobs[3].want, Want::Px(8192));
    }

    #[test]
    fn request_after_a_zoom_step_asks_for_a_sharper_thumb() {
        let tmp = TempDir::new("jobs-zoom");
        for i in 0..3 {
            tmp.file(&format!("{i}.jpg"), 1_700_000_100 + i);
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.scale = 1.0;
        s.grid_w = 1_000.0;
        s.visible = 0..1;
        let before = s.jobs()[0].want;
        assert_eq!(before, Want::Thumb(Tier::Large));
        let mut tx = Tx::default();
        s.apply(Action::ZoomIn, &mut tx);
        s.apply(Action::ZoomIn, &mut tx);
        assert!(approx(s.cell, 288.0), "{}", s.cell);
        let after = s.jobs()[0].want;
        assert_eq!(after, Want::Thumb(Tier::XLarge));
    }

    #[test]
    fn sidebar_and_full_screen_toggle() {
        let mut s = State::new(PathBuf::from("/tmp"));
        let mut tx = Tx::default();
        s.apply(Action::Sidebar, &mut tx);
        assert!(!s.sidebar);
        s.apply(Action::Sidebar, &mut tx);
        assert!(s.sidebar);
        s.apply(Action::FullScreen, &mut tx);
        assert!(tx.cold().is_some());
    }

    #[test]
    fn four_rotations_return_the_original_view() {
        let tmp = TempDir::new("rotate");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = State::new(tmp.path().to_path_buf());
        load(&mut s, tmp.path());
        s.screen = Screen::Viewer;
        s.view = View {
            zoom: 1.5,
            pan: [5.0, 6.0],
            quarter_turns: 0,
        };
        let start = s.view;
        let mut tx = Tx::default();
        for _ in 0..4 {
            s.apply(Action::RotateCw, &mut tx);
        }
        assert_eq!(s.view, start);
        s.apply(Action::RotateCcw, &mut tx);
        assert_eq!(s.view.quarter_turns, 3);
    }

    #[test]
    fn grid_loading_stops_ahead_while_off_screen_bytes_are_over_budget() {
        let tmp = TempDir::new("budget-full");
        for i in 0..20 {
            tmp.file(&format!("{i:02}.jpg"), 1_700_000_100 + i);
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.visible = 8..11;
        // Fourteen 1000x800 tiles are 44.8 MB, well over the 32 MB off-screen cap.
        for i in [0, 1, 2, 3, 4, 5, 6, 7, 14, 15, 16, 17, 18, 19] {
            s.slots.insert(
                (s.entries[i].path.clone(), Want::Thumb(Tier::Large)),
                ready(1000, 800),
            );
        }
        let jobs = s.jobs();
        let names: Vec<String> = jobs
            .iter()
            .map(|j| j.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            ["08.jpg", "09.jpg", "10.jpg"],
            "over-budget off-screen tiles were requested"
        );
    }

    #[test]
    fn second_request_does_not_re_ask_for_tiles_evicted_by_the_budget() {
        let tmp = TempDir::new("budget-evict");
        for i in 0..140 {
            tmp.file(&format!("{i:03}.jpg"), 1_700_000_100 + i);
        }
        let mut s = State::new(tmp.path().to_path_buf());
        s.sort = Sort::NameAsc;
        load(&mut s, tmp.path());
        s.visible = 60..63;
        // Every off-screen entry holds a 256 px tile: 137 * 256 KB is over 32 MB.
        for i in (0..60).chain(63..140) {
            s.slots.insert(
                (s.entries[i].path.clone(), Want::Thumb(Tier::Large)),
                ready(256, 256),
            );
        }
        // Any delivery runs the same eviction pass as a ready one.
        let path = s.entries[0].path.clone();
        deliver(
            &mut s,
            Delivery::Failed(path, Want::Thumb(Tier::Large), Arc::from("gone")),
        );
        assert!(s.slots.len() < 138, "nothing was evicted");
        let jobs = s.jobs();
        let names: Vec<String> = jobs
            .iter()
            .map(|j| j.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            ["060.jpg", "061.jpg", "062.jpg"],
            "evicted tiles were requested again"
        );
    }

    /// The card's own tests, under a `typing` module so `cargo test typing` runs them all.
    mod typing {
        use super::*;
        use std::time::Instant;

        fn type_text(s: &mut State, text: &str, tx: &mut Tx) {
            s.apply(Action::Type(text.to_string()), tx);
        }

        #[test]
        fn typing_selects_the_first_name_that_starts_with_it() {
            let tmp = TempDir::new("typing-first");
            for (i, name) in ["apple.jpg", "apricot.jpg", "banana.jpg"].iter().enumerate() {
                tmp.file(name, 1_700_000_100 + i as u64);
            }
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            load(&mut s, tmp.path());
            type_text(&mut s, "b", &mut tx);
            assert_eq!(s.typed, "b");
            assert!(s.typed_until.is_some());
            assert_eq!(&*s.entries[s.selected].name, "banana.jpg");
        }

        #[test]
        fn typing_more_letters_narrows_the_match() {
            let tmp = TempDir::new("typing-narrow");
            for (i, name) in ["alpha.jpg", "beta.jpg", "bravo.jpg"].iter().enumerate() {
                tmp.file(name, 1_700_000_100 + i as u64);
            }
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            load(&mut s, tmp.path());
            type_text(&mut s, "b", &mut tx);
            assert_eq!(&*s.entries[s.selected].name, "beta.jpg");
            type_text(&mut s, "r", &mut tx);
            assert_eq!(s.typed, "br");
            assert_eq!(&*s.entries[s.selected].name, "bravo.jpg");
        }

        #[test]
        fn typing_wraps_back_to_the_start() {
            let tmp = TempDir::new("typing-wrap");
            for (i, name) in ["apple.jpg", "apricot.jpg", "banana.jpg"].iter().enumerate() {
                tmp.file(name, 1_700_000_100 + i as u64);
            }
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            load(&mut s, tmp.path());
            s.selected = 2;
            type_text(&mut s, "a", &mut tx);
            assert_eq!(s.selected, 0, "the search wrapped to the start");
            assert_eq!(&*s.entries[s.selected].name, "apple.jpg");
        }

        #[test]
        fn typing_after_a_pause_starts_a_new_search() {
            let tmp = TempDir::new("typing-pause");
            tmp.file("apple.jpg", 1_700_000_100);
            tmp.file("banana.jpg", 1_700_000_101);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            load(&mut s, tmp.path());
            type_text(&mut s, "b", &mut tx);
            assert_eq!(&*s.entries[s.selected].name, "banana.jpg");
            s.typed_until = Some(Instant::now() - Duration::from_secs(1));
            type_text(&mut s, "a", &mut tx);
            assert_eq!(s.typed, "a", "the expired buffer was dropped");
            assert_eq!(&*s.entries[s.selected].name, "apple.jpg");
        }

        #[test]
        fn typing_is_cleared_by_navigation() {
            let tmp = TempDir::new("typing-clear");
            tmp.file("apple.jpg", 1_700_000_100);
            tmp.file("banana.jpg", 1_700_000_101);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            load(&mut s, tmp.path());
            type_text(&mut s, "b", &mut tx);
            assert_eq!(s.typed, "b");
            s.apply(Action::Move(1), &mut tx);
            assert!(s.typed.is_empty(), "an arrow clears the buffer");
            assert_eq!(s.typed_until, None);
            type_text(&mut s, "a", &mut tx);
            assert_eq!(s.typed, "a");
            s.apply(Action::First, &mut tx);
            assert!(s.typed.is_empty(), "First clears the buffer too");
            assert_eq!(s.typed_until, None);
        }
    }

    /// The card's own tests, under a `history` module so `cargo test history` runs them all.
    mod history {
        use super::*;

        fn back(s: &mut State, tx: &mut Tx) {
            s.apply(Action::HistoryBack, tx);
        }

        fn go(s: &mut State, dir: &Path, tx: &mut Tx) {
            s.apply(Action::Go(dir.to_path_buf()), tx);
        }

        #[test]
        fn going_pushes_history_and_drops_the_forward_entries() {
            let tmp = TempDir::new("hist-push");
            let a = tmp.dir("a");
            let b = tmp.dir("b");
            let c = tmp.dir("c");
            fs::write(a.join("x.jpg"), [0u8; 3]).expect("write");
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            go(&mut s, &a, &mut tx);
            go(&mut s, &b, &mut tx);
            back(&mut s, &mut tx);
            assert_eq!(s.history, [tmp.path().to_path_buf(), a.clone(), b]);
            assert_eq!(s.history_at, 1);
            go(&mut s, &c, &mut tx);
            assert_eq!(
                s.history,
                [tmp.path().to_path_buf(), a, c.clone()],
                "the forward entries are dropped"
            );
            assert_eq!(s.history_at, 2);
            go(&mut s, &c, &mut tx);
            assert_eq!(s.history.len(), 3, "the same folder is not pushed twice");
            assert_eq!(s.history_at, 2);
        }

        #[test]
        fn back_selects_the_folder_it_came_from() {
            let tmp = TempDir::new("hist-back");
            let beta = tmp.dir("beta");
            tmp.dir("alpha");
            fs::write(beta.join("b1.jpg"), [0u8; 3]).expect("write");
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            go(&mut s, &beta, &mut tx);
            assert_eq!(s.dir, beta);
            back(&mut s, &mut tx);
            assert_eq!(s.dir, tmp.path(), "Back showed the parent folder");
            assert_eq!(s.screen, Screen::Grid);
            assert_eq!(s.history_at, 0);
            assert_eq!(
                &*s.entries[s.selected].path,
                beta.as_path(),
                "the folder it left is selected"
            );
        }

        #[test]
        fn forward_returns_and_selects_the_first_item() {
            let tmp = TempDir::new("hist-forward");
            let beta = tmp.dir("beta");
            tmp.dir("alpha");
            for (i, name) in ["b1.jpg", "b2.jpg"].iter().enumerate() {
                fs::write(beta.join(name), [0u8; 3]).expect("write");
                set_mtime(&beta.join(name), 1_700_000_100 + i as u64);
            }
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            go(&mut s, &beta, &mut tx);
            back(&mut s, &mut tx);
            s.apply(Action::HistoryForward, &mut tx);
            assert_eq!(s.dir, beta, "Forward showed the folder again");
            assert_eq!(s.history_at, 1);
            assert_eq!(s.selected, 0);
            assert_eq!(&*s.entries[0].name, "b1.jpg");
        }

        #[test]
        fn history_stops_at_both_ends() {
            let tmp = TempDir::new("hist-ends");
            let a = tmp.dir("a");
            fs::write(a.join("x.jpg"), [0u8; 3]).expect("write");
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            back(&mut s, &mut tx);
            assert_eq!(s.history_at, 0, "nothing to go back to at the start");
            assert_eq!(s.dir, tmp.path());
            go(&mut s, &a, &mut tx);
            back(&mut s, &mut tx);
            assert_eq!(s.dir, tmp.path());
            back(&mut s, &mut tx);
            assert_eq!(s.dir, tmp.path(), "Back stops at the oldest folder");
            assert_eq!(s.history_at, 0);
            s.apply(Action::HistoryForward, &mut tx);
            assert_eq!(s.dir, a);
            s.apply(Action::HistoryForward, &mut tx);
            assert_eq!(s.dir, a, "Forward stops at the newest folder");
            assert_eq!(s.history_at, 1);
        }

        #[test]
        fn a_failed_listing_does_not_move_history() {
            let tmp = TempDir::new("hist-fail");
            let a = tmp.dir("a");
            let b = tmp.dir("b");
            fs::write(a.join("x.jpg"), [0u8; 3]).expect("write");
            fs::write(b.join("y.jpg"), [0u8; 3]).expect("write");
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            go(&mut s, &a, &mut tx);
            go(&mut s, &b, &mut tx);
            fs::remove_dir_all(&a).expect("remove the folder the history points at");
            back(&mut s, &mut tx);
            assert_eq!(s.dir, b, "the folder stays when the older one is gone");
            assert_eq!(s.history_at, 2, "history did not move");
            assert!(s.error.is_some(), "the failure is reported");
            go(&mut s, &tmp.path().join("missing"), &mut tx);
            assert_eq!(
                s.history,
                [tmp.path().to_path_buf(), a, b],
                "a failed go is not pushed"
            );
            assert_eq!(s.history_at, 2);
        }

        #[test]
        fn history_is_capped_at_100() {
            let tmp = TempDir::new("hist-cap");
            let dirs: Vec<PathBuf> = (0..110)
                .map(|i| tmp.dir(&format!("d{i:03}")))
                .collect();
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            for dir in &dirs {
                go(&mut s, dir, &mut tx);
            }
            assert_eq!(s.history.len(), 100);
            assert_eq!(s.history_at, 99);
            assert_eq!(s.history[0], dirs[10], "the oldest folders fall off");
            assert_eq!(s.history.last(), dirs.last());
        }
    }

    /// Rules the file picker cards share.
    mod shared {
        use super::*;

        fn entry(name: &str, kind: Kind) -> Entry {
            Entry {
                path: Arc::from(Path::new("/t").join(name)),
                name: Arc::from(name),
                kind,
                mtime: 0,
                taken: 0,
                size: 1,
                created: None,
            }
        }

        fn mixed() -> State {
            let mut s = State::new(PathBuf::from("/t"));
            s.entries = vec![
                entry("album", Kind::Folder),
                entry("a.zip", Kind::Other),
                entry("b.jpg", Kind::Image),
                entry("c.md", Kind::Other),
                entry("d.jpg", Kind::Image),
                entry("e.txt", Kind::Other),
            ];
            s.visible = 0..6;
            s
        }

        #[test]
        fn viewer_skips_other_files() {
            let mut s = mixed();
            let mut tx = Tx::default();
            s.selected = 2;
            s.screen = Screen::Viewer;
            s.apply(Action::Move(1), &mut tx);
            assert_eq!(s.selected, 4);
            s.apply(Action::Move(1), &mut tx);
            assert_eq!(s.selected, 4, "nothing to show after the last photo");
            s.apply(Action::First, &mut tx);
            assert_eq!(s.selected, 2);
            s.apply(Action::Last, &mut tx);
            assert_eq!(s.selected, 4);
        }

        #[test]
        fn other_files_ask_for_no_preview() {
            let jobs = mixed().jobs();
            assert_eq!(jobs.len(), 3, "a folder and two photos");
            assert!(jobs.iter().all(|job| job.kind != Kind::Other));
        }

        #[test]
        fn a_plain_list_asks_for_no_previews() {
            let mut s = mixed();
            s.layout = Layout::List;
            assert_eq!(s.jobs().len(), 3);
            s.list_thumbs = false;
            assert!(s.jobs().is_empty());
        }

        #[test]
        fn click_then_ctrl_click_marks_both() {
            let mut s = mixed();
            let mut tx = Tx::default();
            s.apply(Action::Select(1), &mut tx);
            s.apply(Action::ToggleMark(3), &mut tx);
            assert_eq!(marked_names(&s), ["a.zip", "c.md"]);
        }

        #[test]
        fn an_unmarked_file_stays_unmarked() {
            let mut s = mixed();
            let mut tx = Tx::default();
            s.apply(Action::Select(1), &mut tx);
            s.apply(Action::ToggleMark(1), &mut tx);
            s.apply(Action::ToggleMark(1), &mut tx);
            assert!(s.marked.is_empty());
            s.apply(Action::ToggleMark(3), &mut tx);
            assert_eq!(marked_names(&s), ["c.md"]);
        }

        #[test]
        fn the_default_selection_is_not_added() {
            let mut s = mixed();
            let mut tx = Tx::default();
            s.selected = 1;
            s.apply(Action::ToggleMark(3), &mut tx);
            assert_eq!(marked_names(&s), ["c.md"]);
        }
    }
}
