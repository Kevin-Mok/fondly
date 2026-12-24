//! The drag box's surface and the checkboxes. Card `multi-select`.
use crate::marquee::{self, Geo};
use crate::state::State;
use crate::types::{Action, Kind};
use crate::ui::{grid, theme};
use rune::tok::type_;
use rune::{Drag, El, Phase, Tx, col, el, text};

/// Empty room on each side of the entries, so a full grid still has a place to start a box.
pub const MARGIN: f32 = 24.0;

/// How far the pointer travels before a press on empty space becomes a drag box.
const START_TRAVEL: f32 = 4.0;

/// A press on empty space: a short one clears the marks (or, in the list, selects the row under
/// it), and a travelling one draws the box.
fn on_drag(s: &mut State, d: &mut Drag, tx: &mut Tx, geo: Geo) {
    let start = [d.start_x - MARGIN, d.start_y - theme::GAP];
    let at = [d.x - MARGIN, d.y - theme::GAP];
    match d.phase {
        Phase::Down => {}
        Phase::Move => {
            if s.marquee.is_none() {
                if !s.multi() || d.dx.hypot(d.dy) < START_TRAVEL {
                    return;
                }
                let add = d.press_mods.ctrl || d.press_mods.cmd;
                marquee::drag_begin(s, start, add, geo);
            }
            marquee::drag_to(s, at, tx);
        }
        Phase::Up => {
            if s.marquee.is_some() {
                marquee::drag_end(s, d.escaped());
            } else if d.dx.hypot(d.dy) < START_TRAVEL && !d.cancelled() {
                match row_at(s, start, geo) {
                    Some(i) => {
                        s.apply(grid::press_action(d.press_mods, i), tx);
                        if d.clicks >= 2 {
                            s.apply(Action::Open, tx);
                        }
                    }
                    None => s.apply(Action::ClearMarks, tx),
                }
            }
        }
    }
}

/// The list row under `at`, for a press beside its Name cell. Tiles take their own presses.
fn row_at(s: &State, at: [f32; 2], geo: Geo) -> Option<usize> {
    if !geo.rows {
        return None;
    }
    marquee::hits(at, at, geo.cols, geo.size, geo.gap, s.entries.len())
        .first()
        .copied()
}

/// Puts `content` (the virtual grid or list) on the surface a drag box starts from. It pads the
/// content by `MARGIN` at the sides and `theme::GAP` above and below.
pub fn wrap(s: &State, content: El, geo: Geo) -> El {
    let mut surface = col()
        .key("select-surface")
        .w_full()
        .min_h_frac(1.0)
        .px(MARGIN)
        .py(theme::GAP)
        .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| on_drag(s, d, tx, geo))
        .on_secondary_press_local(move |s: &mut State, press, tx: &mut Tx| {
            let at = [press.x - MARGIN, press.y - theme::GAP];
            if let Some(i) = row_at(s, at, geo) {
                let at = press.window();
                s.apply(Action::OpenMenu(i, [at.x, at.y]), tx);
            }
        })
        .child(content);
    if s.multi()
        && let Some(box_) = &s.marquee
    {
        let left = box_.from[0].min(box_.to[0]);
        let top = box_.from[1].min(box_.to[1]);
        let w = (box_.from[0] - box_.to[0]).abs();
        let h = (box_.from[1] - box_.to[1]).abs();
        surface = surface.child(
            el()
                .key("select-box")
                .absolute(left + MARGIN, top + theme::GAP)
                .w(w)
                .h(h)
                .border(1.0, theme::accent())
                .fill(theme::accent().alpha(0.15))
                .paint_order(1),
        );
    }
    surface
}

/// The checkbox for entry `i`, placed by the caller. `None` for a folder and in a picker that
/// takes one file. The tile or row around it is a `hover_group`.
pub fn checkbox(s: &State, i: usize) -> Option<El> {
    if !s.multi() {
        return None;
    }
    let e = s.entries.get(i)?;
    if e.kind == Kind::Folder {
        return None;
    }
    let marked = s.marked.iter().any(|marked| marked == &e.path);
    let mut check = el()
        .key(format!("check-{i}"))
        .size(20.0, 20.0)
        .radius(4.0)
        .fill(if marked {
            theme::accent()
        } else {
            theme::bg().alpha(0.6)
        })
        .border(
            1.0,
            if marked {
                theme::accent()
            } else {
                theme::border()
            },
        )
        .role("checkbox")
        .label(format!("Select {}", e.name))
        .checked(marked)
        .focusable(true)
        .on_press(move |s: &mut State, tx: &mut Tx| s.apply(Action::ToggleCheck(i), tx))
        .center();
    if marked {
        check = check.child(text("✓").font(type_::LABEL).color(theme::bg()));
    }
    // Once any file is marked, every file shows its box; before that, the hovered tile does.
    if !s.marked.is_empty() {
        Some(check)
    } else {
        Some(check.group_opacity(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Entry, Kind, Screen};
    use rune::{Cx, Env, Runtime};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    const DT: f64 = 1.0 / 60.0;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fondly-select-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn entry(dir: &Path, i: usize, name: &str, kind: Kind) -> Entry {
        Entry {
            path: Arc::from(dir.join(name)),
            name: Arc::from(name),
            kind,
            mtime: i as i64,
            taken: i as i64,
            size: 1,
            created: None,
        }
    }

    fn files(tag: &str, count: usize) -> State {
        let dir = temp_dir(tag);
        let mut s = State::new(dir.clone());
        s.entries = (0..count)
            .map(|i| entry(&dir, i, &format!("f{i}.jpg"), Kind::Image))
            .collect();
        s
    }

    fn view(s: &State, cx: &mut Cx<State>) -> El {
        crate::ui::grid::view(s, cx)
    }

    fn runtime(s: State) -> Runtime<State> {
        let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
        for _ in 0..6 {
            rt.frame(DT);
        }
        rt
    }

    fn key(s: &State, i: usize) -> String {
        s.entries[i].path.to_string_lossy().into_owned()
    }

    fn marked_names(s: &State) -> Vec<String> {
        s.marked
            .iter()
            .map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned())
            .collect()
    }

    /// A point in the empty room below the last row.
    fn empty_point(rt: &Runtime<State>) -> (f32, f32) {
        let ([x, y, w, h], _) = rt.presented("select-surface").expect("select surface");
        let last = rt.state.entries.len() - 1;
        let ([_, top, _, height], _) = rt.presented(&key(&rt.state, last)).expect("last tile");
        let below = top + height;
        let point_y = (below + 20.0).min(y + h - 10.0);
        assert!(point_y > below, "no empty room below the last row");
        (x + w / 2.0, point_y)
    }

    #[test]
    fn a_drag_from_a_tile_draws_no_box() {
        let mut rt = runtime(files("tile-drag", 4));
        let (x, y) = rt.find(&key(&rt.state, 0)).expect("first tile");
        rt.pointer_down(x, y);
        rt.frame(DT);
        rt.pointer_move(x + 40.0, y + 40.0);
        rt.frame(DT);
        assert!(rt.state.marquee.is_none(), "a tile press started a box");
        assert!(rt.presented("select-box").is_none(), "a box was drawn");
        rt.pointer_up(x + 40.0, y + 40.0);
        rt.frame(DT);
    }

    /// The file names a drag from entry `i` hands to another app.
    fn dragged(rt: &mut Runtime<State>, i: usize) -> Vec<String> {
        let (x, y) = rt.find(&key(&rt.state, i)).expect("tile");
        rt.pointer_down(x, y);
        rt.frame(DT);
        rt.pointer_move(x + 40.0, y + 40.0);
        // Before the next frame, which drops a drag the window did not take.
        let start = rt.take_drag_out().expect("the drag carries nothing");
        start
            .item
            .paths()
            .iter()
            .map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn dragging_a_marked_file_carries_every_mark() {
        let mut s = files("drag-out-marked", 4);
        s.marked = vec![s.entries[0].path.clone(), s.entries[2].path.clone()];
        assert_eq!(dragged(&mut runtime(s), 2), ["f0.jpg", "f2.jpg"]);
    }

    #[test]
    fn dragging_an_unmarked_file_carries_only_it() {
        let mut s = files("drag-out-unmarked", 4);
        s.marked = vec![s.entries[0].path.clone(), s.entries[2].path.clone()];
        assert_eq!(dragged(&mut runtime(s), 1), ["f1.jpg"]);
    }

    #[test]
    fn a_drag_below_the_last_row_draws_a_box() {
        let mut rt = runtime(files("below-row", 4));
        let (x, y) = empty_point(&rt);
        rt.pointer_down(x, y);
        rt.frame(DT);
        rt.pointer_move(x + 30.0, y + 20.0);
        rt.frame(DT);
        assert!(rt.state.marquee.is_some(), "no drag box below the last row");
        assert!(rt.presented("select-box").is_some(), "no box was drawn");
        rt.pointer_up(x + 30.0, y + 20.0);
        rt.frame(DT);
        assert!(rt.state.marquee.is_none(), "the box outlived the drag");
    }

    #[test]
    fn clicking_empty_space_clears_the_marks() {
        let mut rt = runtime(files("empty-click", 4));
        let marked = rt.state.entries[0].path.clone();
        rt.update(|s, _| s.marked = vec![marked]);
        rt.frame(DT);
        let (x, y) = empty_point(&rt);
        rt.pointer_down(x, y);
        rt.frame(DT);
        rt.pointer_up(x, y);
        rt.frame(DT);
        assert!(rt.state.marked.is_empty(), "the marks survived a click on empty space");
    }

    #[test]
    fn checkbox_marks_without_clearing_others() {
        let mut s = files("check-other", 3);
        s.marked = vec![s.entries[0].path.clone()];
        let mut rt = runtime(s);
        let check = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("check-1"))
            .expect("checkbox for file 1");
        assert_eq!(check.role, "checkbox");
        assert_eq!(check.label.as_deref(), Some("Select f1.jpg"));
        rt.click("check-2");
        assert_eq!(
            marked_names(&rt.state),
            ["f0.jpg", "f2.jpg"],
            "the checkbox cleared the other mark or pressed the tile"
        );
    }

    #[test]
    fn folders_have_no_checkbox() {
        let dir = temp_dir("folder-check");
        let mut s = State::new(dir.clone());
        s.entries = vec![
            entry(&dir, 0, "album", Kind::Folder),
            entry(&dir, 1, "f1.jpg", Kind::Image),
        ];
        s.marked = vec![s.entries[1].path.clone()];
        let rt = runtime(s);
        let elements = rt.elements();
        assert!(
            !elements
                .iter()
                .any(|e| e.key.as_deref() == Some("check-0")),
            "a folder wore a checkbox"
        );
        assert!(
            elements
                .iter()
                .any(|e| e.key.as_deref() == Some("check-1")),
            "the file lost its checkbox"
        );
    }

    #[test]
    fn double_click_still_opens() {
        let mut rt = runtime(files("double-click", 3));
        let key = key(&rt.state, 0);
        rt.click(&key);
        rt.click(&key);
        assert_eq!(rt.state.screen, Screen::Viewer, "a double-click no longer opens");
    }

    fn list_files(tag: &str, count: usize) -> State {
        let mut s = files(tag, count);
        s.layout = crate::listing::Layout::List;
        s
    }

    /// A point on row `i`, right of its Name cell.
    fn beside(rt: &Runtime<State>, i: usize) -> (f32, f32) {
        let key = key(&rt.state, i);
        let [x, y, w, h] = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&key) && e.role == "button")
            .expect("a Name cell")
            .rect;
        (x + w + 30.0, y + h / 2.0)
    }

    fn press_at(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
        rt.pointer_down(x, y);
        rt.frame(DT);
        rt.pointer_up(x, y);
        rt.frame(DT);
    }

    #[test]
    fn a_short_folder_does_not_scroll() {
        for s in [files("short", 4), list_files("short-list", 4)] {
            let rt = runtime(s);
            let scroll = if rt.presented("list-scroll").is_some() { "list-scroll" } else { "grid-scroll" };
            let (view, _) = rt.presented(scroll).expect("the scroll view");
            let (surface, _) = rt.presented("select-surface").expect("the surface");
            assert!(
                (surface[3] - view[3]).abs() < 1.0,
                "{scroll}: the surface is {} high in a view of {}",
                surface[3],
                view[3]
            );
        }
    }

    #[test]
    fn a_single_file_picker_selects_beside_the_name() {
        let mut s = list_files("single", 3);
        let dir = s.dir.clone();
        let args = ["open", "--out"].map(std::ffi::OsString::from);
        let args = [args.to_vec(), vec![dir.join("answer").into_os_string()]].concat();
        s.pick = Some(crate::pick::parse(&args).unwrap());
        let mut rt = runtime(s);
        let at = beside(&rt, 1);
        press_at(&mut rt, at);
        assert_eq!(rt.state.selected, 1);
        rt.pointer_down(at.0, at.1);
        rt.frame(DT);
        rt.pointer_move(at.0 + 20.0, at.1 + 60.0);
        rt.frame(DT);
        assert!(rt.state.marquee.is_none(), "one file only, so no box");
    }

    #[test]
    fn a_click_below_the_last_row_clears_the_marks() {
        let mut s = list_files("below-list", 3);
        s.marked = vec![s.entries[0].path.clone()];
        let mut rt = runtime(s);
        let (x, y) = beside(&rt, 2);
        press_at(&mut rt, (x, y + 100.0));
        assert!(rt.state.marked.is_empty());
        assert_eq!(rt.state.selected, 0, "no row was there");
    }

    #[test]
    fn escape_during_a_drag_restores_the_marks() {
        for picking in [false, true] {
            let mut s = list_files(&format!("escape-{picking}"), 4);
            s.marked = vec![s.entries[3].path.clone()];
            if picking {
                let args = ["open", "--multiple", "--out", "/tmp/unused"];
                let args = args.map(std::ffi::OsString::from);
                s.pick = Some(crate::pick::parse(&args).unwrap());
            }
            let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
            for _ in 0..6 {
                rt.frame(DT);
            }
            let (x, y) = beside(&rt, 0);
            rt.pointer_down(x, y);
            rt.frame(DT);
            rt.pointer_move(x + 10.0, y + 48.0);
            rt.frame(DT);
            assert_eq!(marked_names(&rt.state), ["f0.jpg", "f1.jpg"]);
            let escape = rune::KeyEvent {
                key: rune::Key::Escape,
                mods: rune::Mods::NONE,
            };
            // The app's own keys come first, and must leave this one to the drag.
            let used = crate::keys::on_key(&mut rt.state, &escape, &mut Tx::default());
            assert!(!used, "picking: {picking}");
            rt.key(escape);
            rt.frame(DT);
            assert!(rt.state.marquee.is_none());
            assert_eq!(marked_names(&rt.state), ["f3.jpg"], "picking: {picking}");
        }
    }

    #[test]
    fn ctrl_click_beside_the_name_marks_the_row() {
        let mut rt = runtime(list_files("ctrl-row", 4));
        let at = beside(&rt, 0);
        press_at(&mut rt, at);
        rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::CTRL));
        let at = beside(&rt, 2);
        press_at(&mut rt, at);
        assert_eq!(marked_names(&rt.state), ["f0.jpg", "f2.jpg"]);
    }
}
