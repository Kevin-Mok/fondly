//! The drag box that marks files. Card `multi-select`.
use crate::state::State;
use crate::types::Kind;
use rune::Tx;
use std::collections::HashSet;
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

/// The first and last candidate index along an axis, clamped to `count` cells. The caller checks
/// each candidate against the box, so a gap or a coordinate past the end simply drops out.
fn span(lo: f32, hi: f32, pitch: f32, extent: f32, count: usize) -> (usize, usize) {
    let first = ((lo - extent) / pitch).floor().max(0.0) as usize;
    let last = ((hi / pitch).floor().max(0.0) as usize).min(count.saturating_sub(1));
    (first.min(last), last)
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
    let (w, h) = (size[0], size[1]);
    if cols == 0 || len == 0 || !(w > 0.0) || !(h > 0.0) {
        return Vec::new();
    }
    let pitch_x = w + gap;
    let pitch_y = h + gap;
    if !(pitch_x > 0.0) || !(pitch_y > 0.0) {
        return Vec::new();
    }
    let x0 = from[0].min(to[0]);
    let x1 = from[0].max(to[0]);
    let y0 = from[1].min(to[1]);
    let y1 = from[1].max(to[1]);
    let rows = len.div_ceil(cols);
    let (first_col, last_col) = span(x0, x1, pitch_x, w, cols);
    let (first_row, last_row) = span(y0, y1, pitch_y, h, rows);
    let mut out = Vec::new();
    for row in first_row..=last_row {
        let top = row as f32 * pitch_y;
        for col in first_col..=last_col {
            let left = col as f32 * pitch_x;
            // A box edge exactly on a tile edge touches it, as a pointer there does.
            if left <= x1 && left + w >= x0 && top <= y1 && top + h >= y0 {
                let i = row * cols + col;
                if i < len {
                    out.push(i);
                }
            }
        }
    }
    out
}

/// The entry nearest `at`, by arithmetic: the tile whose column and row contain it.
pub(crate) fn index_at(at: [f32; 2], geo: Geo, len: usize) -> Option<usize> {
    let (w, h) = (geo.size[0], geo.size[1]);
    if len == 0 || geo.cols == 0 || !(w > 0.0) || !(h > 0.0) {
        return None;
    }
    let pitch_x = w + geo.gap;
    let pitch_y = h + geo.gap;
    if !(pitch_x > 0.0) || !(pitch_y > 0.0) {
        return None;
    }
    let col = ((at[0].max(0.0) / pitch_x).floor() as usize).min(geo.cols - 1);
    let row = (at[1].max(0.0) / pitch_y).floor() as usize;
    Some((row.saturating_mul(geo.cols) + col).min(len - 1))
}

/// Starts a box at `at`. `add` keeps the marks already there.
pub fn drag_begin(s: &mut State, at: [f32; 2], add: bool, geo: Geo) {
    let before = s.marked.clone();
    let base = if add {
        s.marked.clone()
    } else {
        s.marked.clear();
        Vec::new()
    };
    s.marquee = Some(Marquee {
        from: at,
        to: at,
        geo,
        base,
        before,
    });
}

/// Moves the box's free corner, marks what it touches and reveals the entry nearest `at`.
pub fn drag_to(s: &mut State, at: [f32; 2], tx: &mut Tx) {
    let Some(mut box_) = s.marquee.clone() else {
        return;
    };
    box_.to = at;
    let hit_indices = hits(
        box_.from,
        box_.to,
        box_.geo.cols,
        box_.geo.size,
        box_.geo.gap,
        s.entries.len(),
    );
    let hit_paths: HashSet<Arc<Path>> = hit_indices
        .iter()
        .filter_map(|&i| {
            let e = s.entries.get(i)?;
            (e.kind != Kind::Folder).then(|| e.path.clone())
        })
        .collect();
    let base: HashSet<&Arc<Path>> = box_.base.iter().collect();
    s.marked = s
        .entries
        .iter()
        .filter(|e| {
            e.kind != Kind::Folder
                && (hit_paths.contains(&e.path) || base.contains(&e.path))
        })
        .map(|e| e.path.clone())
        .collect();
    let last_file = hit_indices
        .iter()
        .rev()
        .find(|&&i| s.entries.get(i).is_some_and(|e| e.kind != Kind::Folder))
        .copied();
    if let Some(i) = last_file {
        s.selected = i;
        s.anchor = i;
    }
    let geo = box_.geo;
    s.marquee = Some(box_);
    if let Some(i) = index_at(at, geo, s.entries.len())
        && let Some(e) = s.entries.get(i)
    {
        tx.scroll_into_view(e.path.to_string_lossy().into_owned());
    }
}

/// Removes the box. `escaped` restores the marks from before the drag.
pub fn drag_end(s: &mut State, escaped: bool) {
    let Some(box_) = s.marquee.take() else {
        return;
    };
    if escaped {
        s.marked = box_.before;
        s.sync_marks();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Action, Entry, Kind};
    use rune::Tx;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fondly-marquee-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn entry(dir: &Path, i: usize, kind: Kind) -> Entry {
        let name = format!("f{i}.jpg");
        Entry {
            path: Arc::from(dir.join(&name)),
            name: Arc::from(name.as_str()),
            kind,
            mtime: i as i64,
            taken: i as i64,
            size: 1,
            created: None,
        }
    }

    fn state(tag: &str, kinds: &[Kind]) -> State {
        let dir = temp_dir(tag);
        let mut s = State::new(dir.clone());
        s.entries = kinds
            .iter()
            .enumerate()
            .map(|(i, &kind)| entry(&dir, i, kind))
            .collect();
        s
    }

    fn files(count: usize) -> Vec<Kind> {
        vec![Kind::Image; count]
    }

    fn names(s: &State) -> Vec<String> {
        s.marked
            .iter()
            .map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned())
            .collect()
    }

    fn name_at(s: &State, i: usize) -> String {
        s.entries[i].name.to_string()
    }

    fn geo(cols: usize) -> Geo {
        Geo {
            cols,
            size: [100.0, 100.0],
            gap: 10.0,
            rows: false,
        }
    }

    #[test]
    fn hits_cases() {
        // One tile, a box wholly inside it.
        assert_eq!(hits([0.0, 0.0], [10.0, 10.0], 1, [10.0, 10.0], 10.0, 1), [0]);
        // A box only in the gap between two tiles touches neither.
        assert_eq!(
            hits([11.0, 0.0], [19.0, 10.0], 2, [10.0, 10.0], 10.0, 2),
            Vec::<usize>::new()
        );
        // Reversed corners are the same box.
        assert_eq!(hits([25.0, 25.0], [5.0, 5.0], 2, [10.0, 10.0], 10.0, 4), [0, 1, 2, 3]);
        // The last short row stops at the number of entries.
        assert_eq!(hits([0.0, 15.0], [40.0, 25.0], 3, [10.0, 10.0], 10.0, 5), [3, 4]);
        // A box past the end still stops at the last entry.
        assert_eq!(
            hits([0.0, 0.0], [1000.0, 1000.0], 3, [10.0, 10.0], 10.0, 5),
            [0, 1, 2, 3, 4]
        );
    }

    #[test]
    fn dragging_marks_every_file_in_the_box() {
        let mut s = state("drag-box", &files(6));
        let mut tx = Tx::default();
        drag_begin(&mut s, [5.0, 5.0], false, geo(3));
        drag_to(&mut s, [215.0, 215.0], &mut tx);
        assert_eq!(names(&s), ["f0.jpg", "f1.jpg", "f3.jpg", "f4.jpg"]);
        assert_eq!(s.selected, 4, "the last file hit is selected");
    }

    #[test]
    fn ctrl_drag_adds_to_the_marks() {
        let mut s = state("drag-add", &files(3));
        s.marked = vec![s.entries[0].path.clone()];
        let mut tx = Tx::default();
        drag_begin(&mut s, [115.0, 5.0], true, geo(3));
        drag_to(&mut s, [235.0, 25.0], &mut tx);
        assert_eq!(names(&s), ["f0.jpg", "f1.jpg", "f2.jpg"]);
        assert_eq!(s.selected, 2);
    }

    #[test]
    fn escape_restores_the_old_marks() {
        let mut s = state("drag-escape", &files(3));
        s.marked = vec![s.entries[0].path.clone()];
        let mut tx = Tx::default();
        drag_begin(&mut s, [115.0, 5.0], false, geo(3));
        drag_to(&mut s, [235.0, 25.0], &mut tx);
        assert_eq!(names(&s), ["f1.jpg", "f2.jpg"], "the drag replaced the marks");
        drag_end(&mut s, true);
        assert_eq!(names(&s), ["f0.jpg"], "Esc puts the old marks back");
        assert!(s.marquee.is_none());
    }

    #[test]
    fn folders_are_not_marked_by_a_drag() {
        let mut s = state("drag-folder", &[Kind::Folder, Kind::Image, Kind::Image]);
        let mut tx = Tx::default();
        drag_begin(&mut s, [5.0, 5.0], false, geo(2));
        drag_to(&mut s, [215.0, 25.0], &mut tx);
        assert_eq!(names(&s), ["f1.jpg"], "the folder is never marked");
        assert_eq!(
            s.entries[s.selected].kind,
            Kind::Image,
            "the last file hit is selected, not a folder"
        );
    }

    #[test]
    fn click_then_ctrl_click_marks_both() {
        let mut s = state("click-ctrl", &files(3));
        let mut tx = Tx::default();
        s.apply(Action::Select(0), &mut tx);
        s.apply(Action::ToggleMark(1), &mut tx);
        assert_eq!(names(&s), ["f0.jpg", "f1.jpg"]);
        assert_eq!(s.selected, 1);
        s.apply(Action::ToggleMark(1), &mut tx);
        assert_eq!(names(&s), ["f0.jpg"], "Ctrl+click again unmarks");
    }

    #[test]
    fn the_default_selection_is_not_added() {
        let mut s = state("default-pick", &files(3));
        let mut tx = Tx::default();
        assert_eq!(name_at(&s, s.selected), "f0.jpg");
        s.apply(Action::ToggleMark(1), &mut tx);
        assert_eq!(
            names(&s),
            ["f1.jpg"],
            "the tile a folder opened on was never clicked"
        );
    }
}
