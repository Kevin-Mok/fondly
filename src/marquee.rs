//! The drag box that marks files. Card `multi-select`.
use crate::state::State;
use rune::Tx;
use std::path::Path;
use std::sync::Arc;

/// How the entries are laid out, in content points: before scrolling, from the first tile's
/// top-left corner.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Geo {
    pub cols: usize,
    /// A tile's or row's width and height.
    pub size: [f32; 2],
    pub gap: f32,
    /// True for list rows: a press without travel selects the row under it (a second click opens
    /// it) instead of clearing the marks.
    pub rows: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Marquee {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub geo: Geo,
    /// Marks the box adds to: the old ones with Ctrl, else none.
    pub base: Vec<Arc<Path>>,
    /// Marks from before the drag, which Esc restores.
    pub before: Vec<Arc<Path>>,
}

/// Indices of the tiles the box touches, in order.
pub fn hits(
    from: [f32; 2],
    to: [f32; 2],
    cols: usize,
    size: [f32; 2],
    gap: f32,
    len: usize,
) -> Vec<usize> {
    let _ = (from, to, cols, size, gap, len);
    Vec::new()
}

/// Starts a box at `at`. `add` keeps the marks already there.
pub fn drag_begin(s: &mut State, at: [f32; 2], add: bool, geo: Geo) {
    let _ = (s, at, add, geo);
}

/// Moves the box's free corner, marks what it touches and reveals the entry nearest `at`.
pub fn drag_to(s: &mut State, at: [f32; 2], tx: &mut Tx) {
    let _ = (s, at, tx);
}

/// Removes the box. `escaped` restores the marks from before the drag.
pub fn drag_end(s: &mut State, escaped: bool) {
    let _ = escaped;
    s.marquee = None;
}
