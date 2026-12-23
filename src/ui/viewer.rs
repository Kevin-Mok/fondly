//! Full-window photo viewer. Card S6.
//!
//! The photo fills the window, the previous and next photos peek in from the left and right
//! edges, and a floating toolbar carries the mouse-only actions. The toolbar hides after two
//! seconds without pointer movement and comes back on the next move. Keys go through
//! [`crate::keys::on_key`]; every button and edge peek posts the same [`Action`] it would.
use crate::state::State;
use crate::types::{Action, Kind, Slot, SlotKey, Want};
use crate::ui::theme;
use crate::zoom::{View, zoom_at};
use rune::tok::type_;
use rune::{
    Anim, Cx, Drag, El, Phase, PointerEvent, Shape, SurfaceFit, Tx, WheelEvent, el, row, text,
};
use std::cell::Cell;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::path::Path;

/// Toolbar lifetime without pointer movement, in milliseconds.
const HIDE_AFTER_MS: i64 = 2000;
/// Toolbar pill height, in points.
const TOOLBAR_H: f32 = 40.0;
/// Gap between the toolbar and the window bottom, in points.
const TOOLBAR_BOTTOM: f32 = 24.0;
/// Play badge diameter over a video thumbnail, in points.
const BADGE: f32 = 64.0;
/// Markers for [`LAST_POINTER_MS`] before the first frame or a fresh move.
const UNSET: i64 = i64::MIN;
const DIRTY: i64 = i64::MIN + 1;
/// Largest viewer zoom, matching `State`'s own limit.
const MAX_ZOOM: f32 = 32.0;
/// Wheel points that make one `e` of zoom: wheel up (positive `dy`, content moving down) zooms
/// in.
const WHEEL_RATE: f32 = 200.0;

thread_local! {
    /// When the pointer last moved, as wall-clock milliseconds. `DIRTY` means "this build
    /// follows a pointer move"; the view replaces it with the frame's own wall clock.
    static LAST_POINTER_MS: Cell<i64> = const { Cell::new(UNSET) };
}

/// The window size in points. Falls back to `s.win` when the commit carries no viewport.
fn window(s: &State, cx: &Cx<State>) -> [f32; 2] {
    let (w, h) = cx.window_size();
    if w > 0.0 && h > 0.0 { [w, h] } else { s.win }
}

/// The previous index, if any. Never wraps. Test-only: the peeks go through [`State::neighbour`],
/// which skips files with no preview, and this pins the plain arithmetic it was built from.
#[cfg(test)]
fn prev_index(selected: usize) -> Option<usize> {
    selected.checked_sub(1)
}

/// The next index, if any. Never wraps. Test-only, as [`prev_index`].
#[cfg(test)]
fn next_index(selected: usize, len: usize) -> Option<usize> {
    (selected + 1 < len).then_some(selected + 1)
}

/// The longest side a slot was made for, so tiers and full-size reads compare directly.
fn slot_px(want: Want) -> u32 {
    match want {
        Want::Thumb(tier) => tier as u32,
        Want::Px(px) => px,
    }
}

/// The largest ready slot for `path`, so the sharpest available image is drawn until the
/// requested one arrives. A ready slot always beats a failed one; a failed largest slot wins
/// only when nothing at all is ready.
fn best_slot<'a>(slots: &'a HashMap<SlotKey, Slot>, path: &Path) -> Option<&'a Slot> {
    let mut ready: Option<(u32, &'a Slot)> = None;
    let mut failed: Option<(u32, &'a Slot)> = None;
    for ((candidate, want), slot) in slots {
        if candidate.as_ref() != path {
            continue;
        }
        let px = slot_px(*want);
        let best = match slot {
            Slot::Ready(_) => &mut ready,
            Slot::Failed(_) => &mut failed,
        };
        if best.is_none_or(|(seen, _)| px > seen) {
            *best = Some((px, slot));
        }
    }
    ready.or(failed).map(|(_, slot)| slot)
}

/// Clockwise angle for `quarter_turns` quarter turns.
fn angle(quarter_turns: u8) -> f32 {
    (quarter_turns % 4) as f32 * FRAC_PI_2
}

/// Where the photo is drawn: `[x, y, w, h]` of its unturned box, and the clockwise angle it is
/// turned by. The photo is fitted to the window turned, so its turned centre sits on the window
/// centre plus `view.pan`. Rotating about the box centre keeps the turned picture centred.
fn placement(win: [f32; 2], img: [f32; 2], view: &View) -> ([f32; 4], f32) {
    let turned = if view.quarter_turns % 2 == 1 {
        [img[1], img[0]]
    } else {
        img
    };
    if win[0] <= 0.0 || win[1] <= 0.0 || turned[0] <= 0.0 || turned[1] <= 0.0 {
        return ([0.0; 4], 0.0);
    }
    let fit = (win[0] / turned[0]).min(win[1] / turned[1]);
    let w = fit * view.zoom * img[0];
    let h = fit * view.zoom * img[1];
    let cx = win[0] * 0.5 + view.pan[0];
    let cy = win[1] * 0.5 + view.pan[1];
    (
        [cx - w * 0.5, cy - h * 0.5, w, h],
        angle(view.quarter_turns),
    )
}

/// Whether the toolbar is still up: it goes away after two seconds without pointer movement.
fn toolbar_shown(now_ms: i64, last_pointer_ms: i64) -> bool {
    now_ms - last_pointer_ms < HIDE_AFTER_MS
}

/// The last pointer time, replacing an unset or dirty marker with this frame's clock.
fn pointer_last(now_ms: i64) -> i64 {
    LAST_POINTER_MS.with(|cell| {
        let seen = cell.get();
        if seen == UNSET || seen == DIRTY {
            cell.set(now_ms);
            now_ms
        } else {
            seen
        }
    })
}

/// Marks the next build as following a pointer move.
fn poke_pointer() {
    LAST_POINTER_MS.with(|cell| cell.set(DIRTY));
}

/// The pixel size of the sharpest ready image for the selected photo.
fn drawn_size(s: &State) -> Option<[f32; 2]> {
    let entry = s.entries.get(s.selected)?;
    match best_slot(&s.slots, &entry.path) {
        Some(Slot::Ready(pixels)) => {
            let (w, h) = pixels.size();
            (w > 0 && h > 0).then_some([w as f32, h as f32])
        }
        _ => None,
    }
}

/// `pan` clamped so a zoomed photo never shows empty space, centred on axes it fits.
fn clamp_pan(s: &State, pan: [f32; 2]) -> Option<[f32; 2]> {
    let img = drawn_size(s)?;
    let dims = if s.view.quarter_turns % 2 == 1 {
        [img[1], img[0]]
    } else {
        img
    };
    let fit = (s.win[0] / dims[0]).min(s.win[1] / dims[1]);
    let mut clamped = [0.0; 2];
    for i in 0..2 {
        let shown = fit * s.view.zoom * dims[i];
        let limit = ((shown - s.win[i]) / 2.0).max(0.0);
        clamped[i] = pan[i].clamp(-limit, limit);
    }
    Some(clamped)
}

/// Zooms about the wheel pointer, clamped to the fit and the maximum, and refits the pan at
/// `1.0` while keeping the rotation. A positive `dy` is wheel up, content moving down, so it
/// zooms in.
fn wheel_zoom(s: &mut State, e: &WheelEvent, win: [f32; 2]) -> bool {
    if !e.dy.is_finite() || e.dy == 0.0 {
        return false;
    }
    let Some(img) = drawn_size(s) else {
        return false;
    };
    let wanted = (s.view.zoom * (e.dy / WHEEL_RATE).exp()).clamp(1.0, MAX_ZOOM);
    let mut next = zoom_at(s.view, wanted / s.view.zoom, [e.x, e.y], win, img);
    next.zoom = wanted;
    if wanted <= 1.0 {
        next.pan = [0.0, 0.0];
    }
    if next != s.view {
        s.view = next;
        s.request();
    }
    true
}

/// Records the viewer root's window and display scale, reporting whether either changed.
fn store_layout(s: &mut State, rect: [f32; 4], scale: f32) -> bool {
    let win = [rect[2], rect[3]];
    let changed = win != s.win || scale != s.scale;
    if changed {
        s.win = win;
        s.scale = scale;
    }
    changed
}

/// Pans the photo with a drag. A press whose pointer travels is a drag, not a click, so this
/// also keeps edge peeks from moving to the next photo.
fn pan_drag(e: El) -> El {
    e.on_drag(|s: &mut State, d: &mut Drag, _: &mut Tx| match d.phase {
        Phase::Down => d.data_xy = s.view.pan,
        Phase::Move => {
            if let Some(pan) = clamp_pan(s, [d.data_xy[0] + d.dx, d.data_xy[1] + d.dy]) {
                s.view.pan = pan;
            }
        }
        Phase::Up => {}
    })
}

/// A small text label in the muted colour, keyed `key`.
fn notice(key: &'static str, message: &str, win: [f32; 2]) -> El {
    row()
        .key(key)
        .absolute(0.0, (win[1] * 0.5).max(0.0))
        .w_full()
        .center()
        .child(text(message).font(type_::BODY).color(theme::muted()))
}

/// The current photo, drawn at the largest ready slot, or its failure message. It carries the
/// entry path as its matched id, so the grid tile with the same id flies into place when the
/// viewer opens, while a next/previous switch lands at once.
fn photo(s: &State, win: [f32; 2]) -> El {
    let Some(entry) = s.entries.get(s.selected) else {
        return pan_drag(el().key("photo"));
    };
    let ready = match best_slot(&s.slots, &entry.path) {
        Some(Slot::Ready(pixels)) => {
            let (w, h) = pixels.size();
            let (rect, radians) = placement(win, [w as f32, h as f32], &s.view);
            el().key("photo")
                .absolute(rect[0], rect[1])
                .w(rect[2])
                .h(rect[3])
                .origin(0.5, 0.5)
                .rotate(radians)
                .matched(entry.path.to_string_lossy().into_owned())
                .frame_motion(Anim::INSTANT)
                .pixels_fit(pixels, SurfaceFit::Fit)
        }
        Some(Slot::Failed(reason)) => notice("photo-error", reason, win),
        None => el().key("photo"),
    };
    pan_drag(ready)
}

/// The edge peek. `right` puts it on the right edge and borders its left side.
fn peek(
    slots: &HashMap<SlotKey, Slot>,
    path: &Path,
    key: &'static str,
    right: bool,
    win: [f32; 2],
    action: Action,
) -> El {
    let mut strip = el()
        .key(key)
        .role("button")
        .label(if right {
            "Go to next photo"
        } else {
            "Go to previous photo"
        })
        .focusable(true)
        .focus_ring(2.0, -2.0, theme::accent())
        .absolute(
            if right {
                (win[0] - theme::PEEK_W).max(0.0)
            } else {
                0.0
            },
            0.0,
        )
        .w(theme::PEEK_W)
        .h_full()
        .fill(theme::surface())
        .on_press(move |s: &mut State, tx: &mut Tx| s.apply(action.clone(), tx));
    if let Some(Slot::Ready(pixels)) = best_slot(slots, path) {
        strip = strip.pixels_fit(pixels, SurfaceFit::Fill);
    }
    strip = if right {
        strip.border_sides([0.0, 0.0, 0.0, 1.0], theme::border())
    } else {
        strip.border_sides([0.0, 1.0, 0.0, 0.0], theme::border())
    };
    pan_drag(strip)
}

/// The play badge over a video thumbnail. A press opens the video, and `Enter` does the same
/// through the keymap.
fn play_badge(win: [f32; 2]) -> El {
    let triangle = Shape::new().fill([[0.0, 0.0], [0.0, 24.0], [18.0, 12.0]], theme::text());
    row()
        .key("play-badge")
        .role("button")
        .label("Play video")
        .focusable(true)
        .focus_ring(2.0, 2.0, theme::accent())
        .absolute((win[0] - BADGE) * 0.5, (win[1] - BADGE) * 0.5)
        .w(BADGE)
        .h(BADGE)
        .radius(BADGE * 0.5)
        .fill(theme::surface().alpha(0.9))
        .border(1.0, theme::border())
        .center()
        .on_press(|s: &mut State, tx: &mut Tx| s.apply(Action::Open, tx))
        .child(el().w(18.0).h(24.0).shape(triangle))
}

/// One toolbar button: a caption for the eye, a label for the screen reader, and the action it
/// posts. Every button can take focus and shows a ring while it has it.
fn button(key: &'static str, label: String, caption: &'static str, action: Action) -> El {
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_ring(2.0, 1.0, theme::accent())
        .h_full()
        .px(10.0)
        .center()
        .radius(theme::RADIUS)
        .press_scale(0.96)
        .hover_fill(theme::raised())
        .on_press(move |s: &mut State, tx: &mut Tx| s.apply(action.clone(), tx))
        .child(text(caption).font(type_::LABEL).color(theme::text()))
}

/// The floating bottom toolbar. `fit/100%` toggles between fitting the window and actual size.
fn toolbar(win: [f32; 2], zoom: f32) -> El {
    let at_fit = (zoom - 1.0).abs() < f32::EPSILON;
    let fit_button = if at_fit {
        button("tool-fit", "Actual size".into(), "100%", Action::ActualSize)
    } else {
        button("tool-fit", "Fit to window".into(), "Fit", Action::ZoomReset)
    };
    let pill = row()
        .h(TOOLBAR_H)
        .gap(2.0)
        .px(6.0)
        .radius(TOOLBAR_H * 0.5)
        .fill(theme::surface().alpha(0.92))
        .border(1.0, theme::border())
        .children([
            button("tool-zoom", "Zoom in".into(), "Zoom +", Action::ZoomIn),
            button(
                "tool-zoom-out",
                "Zoom out".into(),
                "Zoom −",
                Action::ZoomOut,
            ),
            fit_button,
            button(
                "tool-prev",
                "Previous photo".into(),
                "Prev",
                Action::Move(-1),
            ),
            button(
                "tool-full",
                "Full screen".into(),
                "Full",
                Action::FullScreen,
            ),
            button("tool-next", "Next photo".into(), "Next", Action::Move(1)),
            button(
                "tool-rotl",
                "Rotate left".into(),
                "Rot L",
                Action::RotateCcw,
            ),
            button(
                "tool-rotr",
                "Rotate right".into(),
                "Rot R",
                Action::RotateCw,
            ),
            button(
                "tool-delete",
                "Delete photo".into(),
                "Delete",
                Action::AskDelete,
            ),
        ]);
    row()
        .key("toolbar")
        .absolute(0.0, (win[1] - TOOLBAR_H - TOOLBAR_BOTTOM).max(0.0))
        .w_full()
        .h(TOOLBAR_H)
        .center()
        .child(pill)
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let win = window(s, cx);
    let now = cx.unix_ms();
    let last = pointer_last(now);
    let show_toolbar = toolbar_shown(now, last);
    if show_toolbar {
        // Rebuild at the deadline so the toolbar can go away without another input.
        cx.wake_at_unix(last + HIDE_AFTER_MS);
    }

    let mut root = el()
        .key("viewer")
        .w_full()
        .h_full()
        .fill(theme::viewer_bg())
        .on_layout_tx(|s: &mut State, rect, tx: &mut Tx| {
            if store_layout(s, rect, tx.scale()) {
                s.request();
            }
        })
        .on_pointer_move_local(|_: &mut State, _: PointerEvent, _: &mut Tx| poke_pointer())
        .on_wheel(|s: &mut State, e: WheelEvent, _: &mut Tx| {
            let win = s.win;
            wheel_zoom(s, &e, win)
        });
    root = pan_drag(root);
    root = root.child(photo(s, win));
    // Peeks use the same neighbour rule as the keys, so a file with no preview never peeks.
    if let Some(prev) = s.neighbour(s.selected, -1).and_then(|i| s.entries.get(i)) {
        root = root.child(peek(
            &s.slots,
            &prev.path,
            "peek-prev",
            false,
            win,
            Action::Move(-1),
        ));
    }
    if let Some(next) = s.neighbour(s.selected, 1).and_then(|i| s.entries.get(i)) {
        root = root.child(peek(
            &s.slots,
            &next.path,
            "peek-next",
            true,
            win,
            Action::Move(1),
        ));
    }
    if s.entries
        .get(s.selected)
        .is_some_and(|entry| entry.kind == Kind::Video)
    {
        root = root.child(play_badge(win));
    }
    if show_toolbar {
        root = root.child(toolbar(win, s.view.zoom));
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys;
    use crate::types::{Entry, Screen, Sort, Tier};
    use rune::{Env, Key, KeyEvent, Mods, Pixels, Runtime, WheelEvent};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, SystemTime};

    const WIN: [f32; 2] = [1000.0, 700.0];

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    fn entry(name: &str, kind: Kind) -> Entry {
        Entry {
            path: Arc::from(temp(name)),
            name: Arc::from(name),
            kind,
            mtime: 0,
            taken: 0,
            size: 1,
            created: None,
        }
    }

    fn image(name: &str) -> Entry {
        entry(name, Kind::Image)
    }

    /// Straight-alpha RGBA8 with every pixel opaque grey.
    fn pixels(w: u32, h: u32) -> Pixels {
        Pixels::from_rgba(w, h, vec![128; (w * h * 4) as usize])
    }

    /// A viewer holding `entries`, with `selected` chosen.
    fn runtime(entries: Vec<Entry>, selected: usize) -> Runtime<State> {
        let mut s = State::new(temp("fondly-viewer"));
        s.entries = entries;
        s.sort = Sort::DateDesc;
        s.screen = Screen::Viewer;
        s.selected = selected;
        s.win = WIN;
        let rt = Runtime::new(s, view, (WIN[0], WIN[1]), Env::new(true, 1.0));
        // Threads are pooled between tests; start each viewer with no stale pointer time.
        LAST_POINTER_MS.with(|cell| cell.set(UNSET));
        rt
    }

    /// A viewer whose state starts with `win` as the window size, to prove the layout handler
    /// fills in a placeholder.
    fn runtime_at(entries: Vec<Entry>, selected: usize, win: [f32; 2]) -> Runtime<State> {
        let mut rt = runtime(entries, selected);
        rt.update(|s, _| s.win = win);
        rt
    }

    /// Whether `key` is in the current tree, ignoring elements that are on their way out.
    fn showing(rt: &Runtime<State>, key: &str) -> bool {
        rt.elements()
            .iter()
            .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
    }

    /// Sends one key through the real keymap.
    fn press(rt: &mut Runtime<State>, key: Key) {
        rt.update(|s, tx| {
            let event = KeyEvent {
                key,
                mods: Mods::NONE,
            };
            assert!(keys::on_key(s, &event, tx));
        });
    }

    /// Adds `want`'s pixels to `s`'s slots for the selected entry.
    fn fill_slot(s: &mut State, want: Want, px: Pixels) {
        let path = s.entries[s.selected].path.clone();
        s.slots.insert((path, want), Slot::Ready(px));
    }

    #[test]
    fn right_moves_by_one_and_stops_at_the_last() {
        let mut rt = runtime(vec![image("a.jpg"), image("b.jpg"), image("c.jpg")], 0);
        rt.frame(0.0);

        press(&mut rt, Key::Right);
        rt.frame(0.0);
        assert_eq!(rt.state.selected, 1);

        press(&mut rt, Key::Right);
        rt.frame(0.0);
        assert_eq!(rt.state.selected, 2);

        // The last photo is the end: another Right stays put.
        press(&mut rt, Key::Right);
        rt.frame(0.0);
        assert_eq!(rt.state.selected, 2);
    }

    #[test]
    fn escape_returns_to_the_grid_with_the_same_item_selected() {
        let mut rt = runtime(vec![image("a.jpg"), image("b.jpg"), image("c.jpg")], 2);
        rt.frame(0.0);
        assert_eq!(rt.state.screen, Screen::Viewer);

        press(&mut rt, Key::Escape);
        rt.frame(0.0);
        assert_eq!(rt.state.screen, Screen::Grid);
        assert_eq!(rt.state.selected, 2);
    }

    #[test]
    fn rotating_four_times_restores_the_view() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        rt.frame(0.0);
        let upright = rt.state.view;

        for _ in 0..4 {
            press(&mut rt, Key::Text("r".into()));
            rt.frame(0.0);
        }
        assert_eq!(rt.state.view, upright);
        assert!(rt.state.view.zoom > 0.0);
    }

    #[test]
    fn edge_peeks_appear_only_where_a_neighbour_exists() {
        let mut rt = runtime(vec![image("a.jpg"), image("b.jpg"), image("c.jpg")], 0);
        rt.frame(0.0);
        assert!(!showing(&rt, "peek-prev"));
        assert!(showing(&rt, "peek-next"));

        rt.update(|s, _| s.selected = 1);
        rt.frame(0.0);
        assert!(showing(&rt, "peek-prev"));
        assert!(showing(&rt, "peek-next"));

        rt.update(|s, _| s.selected = 2);
        rt.frame(0.0);
        assert!(showing(&rt, "peek-prev"));
        assert!(!showing(&rt, "peek-next"));
    }

    #[test]
    fn peeks_are_seventy_two_points_at_the_edges() {
        let mut rt = runtime(vec![image("a.jpg"), image("b.jpg"), image("c.jpg")], 1);
        rt.frame(0.0);
        let (left, _) = rt.presented("peek-prev").expect("left peek");
        assert_eq!(left[0], 0.0);
        assert_eq!(left[2], theme::PEEK_W);
        let (right, _) = rt.presented("peek-next").expect("right peek");
        assert_eq!(right[0], WIN[0] - theme::PEEK_W);
        assert_eq!(right[2], theme::PEEK_W);
    }

    #[test]
    fn toolbar_buttons_are_labelled_focusable_buttons() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        rt.frame(0.0);
        let labels = [
            "Zoom in",
            "Zoom out",
            "Actual size",
            "Previous photo",
            "Full screen",
            "Next photo",
            "Rotate left",
            "Rotate right",
            "Delete photo",
        ];
        let elements = rt.elements();
        for label in labels {
            let button = elements
                .iter()
                .find(|el| el.label.as_deref() == Some(label) && !el.exiting)
                .unwrap_or_else(|| panic!("missing {label} button"));
            assert_eq!(button.role, "button", "{label} is not a button");
            assert!(button.focusable, "{label} cannot take focus");
            assert!(
                button.accessible_name.as_deref() == Some(label),
                "{label} has the wrong accessible name: {:?}",
                button.accessible_name
            );
        }
    }

    #[test]
    fn toolbar_buttons_show_a_focus_ring_when_tabbed_to() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        rt.frame(0.0);
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::NONE,
        });
        rt.frame(0.0);
        let focused = rt
            .elements()
            .into_iter()
            .find(|el| el.focused && !el.exiting)
            .expect("Tab must focus a toolbar button");
        assert!(
            focused
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("tool-")),
            "Tab focused {:?} instead of a toolbar button",
            focused.key
        );
        assert!(focused.focus_visible, "keyboard focus must draw the ring");
    }

    #[test]
    fn pointer_movement_keeps_the_toolbar_up_for_another_two_seconds() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        rt.set_wall_time(base);
        LAST_POINTER_MS.with(|cell| cell.set(UNSET));
        rt.frame(0.0);
        assert!(showing(&rt, "toolbar"));

        // A move at 1.5 s must restart the two-second clock, not just the first one.
        rt.set_wall_time(base + Duration::from_millis(1_500));
        rt.pointer_move(500.0, 350.0);
        rt.frame(0.0);
        assert!(showing(&rt, "toolbar"));

        rt.frame(1.0);
        assert!(
            showing(&rt, "toolbar"),
            "toolbar hid early: the move was not seen"
        );
        rt.frame(0.7);
        assert!(
            showing(&rt, "toolbar"),
            "toolbar hid before two seconds passed"
        );
        rt.frame(0.8);
        assert!(
            !showing(&rt, "toolbar"),
            "toolbar should hide two seconds after the move"
        );
    }

    #[test]
    fn toolbar_hides_after_two_seconds_without_pointer_movement() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        rt.set_wall_time(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000));
        LAST_POINTER_MS.with(|cell| cell.set(UNSET));
        rt.frame(0.0);
        assert!(showing(&rt, "toolbar"));

        rt.frame(2.5);
        assert!(
            !showing(&rt, "toolbar"),
            "toolbar should hide after two seconds"
        );
    }

    #[test]
    fn videos_show_a_play_badge_and_images_do_not() {
        let mut rt = runtime(vec![image("a.jpg"), entry("b.mp4", Kind::Video)], 1);
        rt.frame(0.0);
        let badge = rt.presented("play-badge").expect("video play badge");
        assert_eq!(badge.0[2], BADGE);

        rt.update(|s, _| s.selected = 0);
        rt.frame(0.0);
        assert!(!showing(&rt, "play-badge"));
    }

    #[test]
    fn the_largest_ready_slot_is_drawn() {
        let path: Arc<Path> = Arc::from(temp("largest.jpg"));
        let mut slots = HashMap::new();
        slots.insert(
            (path.clone(), Want::Thumb(Tier::Normal)),
            Slot::Ready(pixels(128, 128)),
        );
        slots.insert((path.clone(), Want::Px(8192)), Slot::Ready(pixels(64, 64)));
        slots.insert(
            (path.clone(), Want::Thumb(Tier::XxLarge)),
            Slot::Failed("no preview".into()),
        );

        match best_slot(&slots, &path) {
            Some(Slot::Ready(px)) => assert_eq!(px.size(), (64, 64)),
            _ => panic!("largest ready slot not chosen"),
        }

        // With nothing ready, the largest failure stands so the user sees why.
        slots.remove(&(path.clone(), Want::Px(8192)));
        slots.remove(&(path.clone(), Want::Thumb(Tier::Normal)));
        match best_slot(&slots, &path) {
            Some(Slot::Failed(reason)) => assert_eq!(reason.as_ref(), "no preview"),
            _ => panic!("largest failed slot not chosen"),
        }
    }

    #[test]
    fn four_quarter_turns_are_a_full_circle() {
        let win = WIN;
        let img = [4000.0, 3000.0];
        let upright = placement(win, img, &View::default());
        let around = placement(
            win,
            img,
            &View {
                quarter_turns: 4,
                ..View::default()
            },
        );
        assert_eq!(around, upright);

        for turns in 1..4 {
            let (rect, radians) = placement(
                win,
                img,
                &View {
                    quarter_turns: turns,
                    ..View::default()
                },
            );
            // The picture stays centred on the window whatever its quarter turn.
            assert_eq!(rect[0] + rect[2] * 0.5, win[0] * 0.5);
            assert_eq!(rect[1] + rect[3] * 0.5, win[1] * 0.5);
            assert_eq!(radians, turns as f32 * FRAC_PI_2);
        }
    }

    #[test]
    fn zoom_and_pan_move_the_photo_without_uncentring_it() {
        let view = View {
            zoom: 2.0,
            pan: [30.0, -20.0],
            quarter_turns: 0,
        };
        let (rect, radians) = placement(WIN, [4000.0, 3000.0], &view);
        assert_eq!(radians, 0.0);
        assert_eq!(rect[0] + rect[2] * 0.5, WIN[0] * 0.5 + 30.0);
        assert_eq!(rect[1] + rect[3] * 0.5, WIN[1] * 0.5 - 20.0);
        // A 4:3 photo fits the window's width and keeps its aspect ratio.
        let fit = (WIN[0] / 4000.0).min(WIN[1] / 3000.0);
        assert!((rect[2] - 2.0 * fit * 4000.0).abs() < 0.01);
        assert!((rect[3] - 2.0 * fit * 3000.0).abs() < 0.01);
    }

    #[test]
    fn toolbar_visibility_is_a_two_second_window() {
        assert!(toolbar_shown(0, 0));
        assert!(toolbar_shown(HIDE_AFTER_MS - 1, 0));
        assert!(!toolbar_shown(HIDE_AFTER_MS, 0));
        assert!(!toolbar_shown(HIDE_AFTER_MS + 5_000, 0));
    }

    #[test]
    fn selection_indices_never_wrap() {
        assert_eq!(prev_index(0), None);
        assert_eq!(prev_index(2), Some(1));
        assert_eq!(next_index(0, 0), None);
        assert_eq!(next_index(0, 1), None);
        assert_eq!(next_index(0, 2), Some(1));
        assert_eq!(next_index(1, 2), None);
    }

    #[test]
    fn the_photo_is_fitted_to_the_window_slot() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        rt.update(|s, _| fill_slot(s, Want::Px(2048), pixels(4, 2)));
        rt.frame(0.0);
        let (rect, _) = rt.presented("photo").expect("photo");
        assert!((rect[2] - WIN[0]).abs() < 0.01, "photo width {rect:?}");
        assert!(
            (rect[3] - WIN[0] * 0.5).abs() < 0.01,
            "photo height {rect:?}"
        );
        assert!((rect[0]).abs() < 0.01, "photo left {rect:?}");
    }

    #[test]
    fn wheel_zooms_in_about_the_pointer() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        rt.update(|s, _| fill_slot(s, Want::Px(2048), pixels(4000, 3000)));
        rt.frame(0.0);
        let (before, _) = rt.presented("photo").expect("photo");
        let pointer = [600.0, 350.0];

        // Wheel up moves content down, so `dy` is positive.
        rt.wheel_event(WheelEvent::new(0.0, 100.0).at(pointer[0], pointer[1]));
        rt.frame(1.0 / 60.0);

        assert!(
            rt.state.view.zoom > 1.0,
            "wheel up must zoom in: {:?}",
            rt.state.view
        );
        assert_eq!(rt.state.view.quarter_turns, 0);
        let (after, _) = rt.presented("photo").expect("photo");
        // The image point that was under the pointer is still under it.
        let u = (pointer[0] - before[0]) / before[2];
        let v = (pointer[1] - before[1]) / before[3];
        let reached = [after[0] + u * after[2], after[1] + v * after[3]];
        assert!((reached[0] - pointer[0]).abs() < 0.5, "{reached:?}");
        assert!((reached[1] - pointer[1]).abs() < 0.5, "{reached:?}");
        // Zooming about a point right of centre pulls the photo left.
        assert!(rt.state.view.pan[0] < 0.0, "pan {:?}", rt.state.view.pan);
    }

    #[test]
    fn ctrl_wheel_zooms_like_a_plain_wheel() {
        let mut plain = runtime(vec![image("a.jpg")], 0);
        plain.update(|s, _| fill_slot(s, Want::Px(2048), pixels(4000, 3000)));
        plain.frame(0.0);
        plain.wheel_event(WheelEvent::new(0.0, 100.0).at(600.0, 350.0));
        plain.frame(1.0 / 60.0);

        let mut ctrl = runtime(vec![image("a.jpg")], 0);
        ctrl.update(|s, _| fill_slot(s, Want::Px(2048), pixels(4000, 3000)));
        ctrl.frame(0.0);
        ctrl.wheel_event(WheelEvent::new(0.0, 100.0).at(600.0, 350.0).mods(Mods {
            ctrl: true,
            ..Mods::NONE
        }));
        ctrl.frame(1.0 / 60.0);

        assert!(ctrl.state.view.zoom > 1.0);
        assert_eq!(ctrl.state.view, plain.state.view);
    }

    #[test]
    fn wheel_up_zooms_in_and_wheel_down_zooms_out() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        rt.update(|s, _| fill_slot(s, Want::Px(2048), pixels(4000, 3000)));
        rt.frame(0.0);

        // Rolling away from the user (wheel up) moves content down: a positive `dy`, so it
        // zooms in. A negative `dy` is wheel down and zooms out.
        rt.wheel_event(WheelEvent::new(0.0, 100.0).at(500.0, 350.0));
        rt.frame(1.0 / 60.0);
        let zoomed_in = rt.state.view.zoom;
        assert!(zoomed_in > 1.0, "wheel up zooms in: {:?}", rt.state.view);

        rt.wheel_event(WheelEvent::new(0.0, -40.0).at(500.0, 350.0));
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.view.zoom < zoomed_in && rt.state.view.zoom > 1.0,
            "wheel down zooms out: {:?}",
            rt.state.view
        );
    }

    #[test]
    fn wheel_zoom_clamps_and_refits() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        rt.update(|s, _| {
            fill_slot(s, Want::Px(8192), pixels(4000, 3000));
            s.view = View {
                zoom: 31.0,
                pan: [300.0, 200.0],
                quarter_turns: 1,
            };
        });
        rt.frame(0.0);

        rt.wheel_event(WheelEvent::new(0.0, 500.0).at(500.0, 350.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.view.zoom, 32.0, "zoom clamps at 32");
        assert_eq!(rt.state.view.quarter_turns, 1);
        let (rect, _) = rt.presented("photo").expect("photo");
        let limit = [
            ((rect[2] - WIN[0]) / 2.0).max(0.0),
            ((rect[3] - WIN[1]) / 2.0).max(0.0),
        ];
        for (axis, bound) in limit.iter().enumerate() {
            assert!(
                rt.state.view.pan[axis].abs() <= *bound + 0.01,
                "pan {:?} leaves empty space on axis {axis}",
                rt.state.view.pan
            );
        }

        rt.update(|s, _| {
            s.view = View {
                zoom: 1.05,
                pan: [8.0, 6.0],
                quarter_turns: 3,
            }
        });
        rt.frame(0.0);
        rt.wheel_event(WheelEvent::new(0.0, -500.0).at(0.0, 0.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.view.zoom, 1.0, "zoom clamps at fit");
        assert_eq!(rt.state.view.pan, [0.0, 0.0], "fit resets the pan");
        assert_eq!(rt.state.view.quarter_turns, 3, "fit keeps the rotation");
    }

    #[test]
    fn drag_pans_a_zoomed_photo() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        rt.update(|s, _| {
            fill_slot(s, Want::Px(8192), pixels(4000, 3000));
            s.view = View {
                zoom: 2.0,
                ..View::default()
            };
        });
        rt.frame(0.0);

        rt.pointer_down(500.0, 350.0);
        rt.frame(0.0);
        rt.pointer_move(600.0, 400.0);
        rt.frame(0.0);
        rt.pointer_up(600.0, 400.0);
        rt.frame(0.0);

        assert_eq!(rt.state.view.pan, [100.0, 50.0]);
    }

    #[test]
    fn drag_pan_never_leaves_empty_space() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        rt.update(|s, _| {
            fill_slot(s, Want::Px(8192), pixels(4000, 3000));
            s.view = View {
                zoom: 2.0,
                ..View::default()
            };
        });
        rt.frame(0.0);

        rt.pointer_down(500.0, 350.0);
        rt.frame(0.0);
        rt.pointer_move(5000.0, 5000.0);
        rt.frame(0.0);
        rt.pointer_up(5000.0, 5000.0);
        rt.frame(0.0);

        let (rect, _) = rt.presented("photo").expect("photo");
        let limit = [
            ((rect[2] - WIN[0]) / 2.0).max(0.0),
            ((rect[3] - WIN[1]) / 2.0).max(0.0),
        ];
        assert!(
            (rt.state.view.pan[0] - limit[0]).abs() < 0.01,
            "x {:?} vs {limit:?}",
            rt.state.view.pan
        );
        assert!(
            (rt.state.view.pan[1] - limit[1]).abs() < 0.01,
            "y {:?} vs {limit:?}",
            rt.state.view.pan
        );
    }

    #[test]
    fn drag_leaves_an_axis_the_photo_fits_centred() {
        let mut rt = runtime(vec![image("wide.jpg")], 0);
        rt.update(|s, _| {
            fill_slot(s, Want::Px(8192), pixels(4000, 1000));
            s.view = View {
                zoom: 2.0,
                ..View::default()
            };
        });
        rt.frame(0.0);

        rt.pointer_down(500.0, 350.0);
        rt.frame(0.0);
        rt.pointer_move(580.0, 430.0);
        rt.frame(0.0);
        rt.pointer_up(580.0, 430.0);
        rt.frame(0.0);

        assert_eq!(rt.state.view.pan[1], 0.0, "a fit axis never pans");
        assert!(
            rt.state.view.pan[0] > 0.0,
            "the larger axis pans: {:?}",
            rt.state.view.pan
        );
    }

    #[test]
    fn dragging_a_peek_pans_instead_of_moving_on() {
        let mut rt = runtime(vec![image("a.jpg"), image("b.jpg")], 0);
        rt.frame(0.0);
        let peek_x = WIN[0] - theme::PEEK_W * 0.5;

        rt.pointer_down(peek_x, 350.0);
        rt.frame(0.0);
        rt.pointer_move(peek_x - 120.0, 350.0);
        rt.frame(0.0);
        rt.pointer_up(peek_x - 120.0, 350.0);
        rt.frame(0.0);
        assert_eq!(
            rt.state.selected, 0,
            "a drag must not fire the peek's press"
        );

        rt.pointer_down(peek_x, 350.0);
        rt.frame(0.0);
        rt.pointer_up(peek_x, 350.0);
        rt.frame(0.0);
        assert_eq!(
            rt.state.selected, 1,
            "a click on the peek still moves by one"
        );
    }

    #[test]
    fn the_root_layout_stores_the_window_and_display_scale() {
        let mut rt = runtime_at(vec![image("a.jpg")], 0, [0.0, 0.0]);
        // The layout handler runs after the first layout commit, not during it.
        for _ in 0..4 {
            rt.frame(1.0 / 120.0);
        }
        assert_eq!(rt.state.win, WIN, "layout replaces the placeholder window");
        assert_eq!(rt.state.scale, 1.0);

        rt.set_viewport((WIN[0], WIN[1]), 2.0);
        for _ in 0..4 {
            rt.frame(1.0 / 120.0);
        }
        assert_eq!(
            rt.state.scale, 2.0,
            "a display scale change reaches the state"
        );
        assert_eq!(rt.state.win, WIN);
    }

    #[test]
    fn layout_stores_only_changed_values() {
        let mut s = State::new(temp("fondly-viewer"));
        s.win = WIN;
        s.scale = 1.0;
        assert!(!store_layout(&mut s, [0.0, 0.0, WIN[0], WIN[1]], 1.0));
        assert!(store_layout(&mut s, [0.0, 0.0, 900.0, 650.0], 1.0));
        assert!(!store_layout(&mut s, [0.0, 0.0, 900.0, 650.0], 1.0));
        assert!(store_layout(&mut s, [0.0, 0.0, 900.0, 650.0], 2.0));
        assert_eq!(s.win, [900.0, 650.0]);
        assert_eq!(s.scale, 2.0);
    }

    #[test]
    fn the_zoom_out_button_zooms_out() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        rt.update(|s, _| {
            fill_slot(s, Want::Px(2048), pixels(4000, 3000));
            s.view = View {
                zoom: 2.0,
                ..View::default()
            };
        });
        rt.frame(0.0);

        let (rect, _) = rt.presented("tool-zoom-out").expect("Zoom out button");
        let (x, y) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
        rt.pointer_down(x, y);
        rt.frame(0.0);
        rt.pointer_up(x, y);
        rt.frame(0.0);

        assert!(
            rt.state.view.zoom < 2.0,
            "zoom out must shrink: {:?}",
            rt.state.view
        );
        assert!(rt.state.view.zoom >= 1.0);
    }

    #[test]
    fn every_toolbar_caption_is_a_word_or_symbol() {
        let mut rt = runtime(vec![image("a.jpg")], 0);
        rt.frame(0.0);
        let elements = rt.elements();
        for button in elements
            .iter()
            .filter(|e| e.key.as_deref().is_some_and(|key| key.starts_with("tool-")) && !e.exiting)
        {
            let caption = elements
                .iter()
                .find(|child| {
                    child.path.starts_with(&format!("{}/", button.path)) && child.text.is_some()
                })
                .and_then(|child| child.text.as_deref())
                .unwrap_or("");
            assert!(
                !caption.trim().is_empty(),
                "{:?} has no visible caption",
                button.key
            );
        }
    }

    #[test]
    fn peeks_skip_other_files() {
        // A non-media file at either end must not become the peek there.
        let mut rt = runtime(vec![image("a.jpg"), entry("b.txt", Kind::Other)], 0);
        rt.frame(0.0);
        assert!(!showing(&rt, "peek-prev"));
        assert!(
            !showing(&rt, "peek-next"),
            "b.txt has no preview, so there is no next peek"
        );

        let mut rt = runtime(vec![entry("b.txt", Kind::Other), image("a.jpg")], 1);
        rt.frame(0.0);
        assert!(
            !showing(&rt, "peek-prev"),
            "b.txt has no preview, so there is no previous peek"
        );
        assert!(!showing(&rt, "peek-next"));

        // In the middle, the peek is the media file beyond the other one.
        let mut rt = runtime(
            vec![image("a.jpg"), entry("b.txt", Kind::Other), image("c.jpg")],
            0,
        );
        rt.frame(0.0);
        assert_eq!(
            rt.state.neighbour(0, 1),
            Some(2),
            "the neighbour of a.jpg is c.jpg, not b.txt"
        );
        assert!(
            showing(&rt, "peek-next"),
            "the peek skips b.txt and shows c.jpg"
        );
    }

    fn opening_view(s: &State, cx: &mut Cx<State>) -> El {
        // The app root stays across the screen swap, as a real app's does, so the grid tile can
        // exit while the photo mounts.
        let root = el().key("app").w_full().h_full().fill(theme::viewer_bg());
        if s.screen == Screen::Viewer {
            return root.child(view(s, cx));
        }
        let id = s
            .entries
            .get(s.selected)
            .map(|entry| entry.path.to_string_lossy())
            .unwrap_or_default();
        root.child(
            el().key("tile")
                .absolute(10.0, 20.0)
                .w(100.0)
                .h(80.0)
                .fill(theme::surface())
                .matched(id),
        )
    }

    fn grid_state(entries: Vec<Entry>, selected: usize) -> State {
        let mut s = State::new(temp("fondly-viewer"));
        s.entries = entries;
        s.screen = Screen::Grid;
        s.selected = selected;
        s.win = WIN;
        s
    }

    #[test]
    fn opening_flies_the_photo_from_its_grid_tile() {
        let mut s = grid_state(vec![image("a.jpg")], 0);
        fill_slot(&mut s, Want::Px(2048), pixels(4000, 3000));
        let mut rt = Runtime::new(s, opening_view, (WIN[0], WIN[1]), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        let (tile, _) = rt.presented("tile").expect("grid tile");
        assert_eq!(tile, [10.0, 20.0, 100.0, 80.0]);

        rt.update(|s, tx| s.apply(Action::Open, tx));
        rt.frame(1.0 / 120.0);
        let (first, _) = rt.presented("photo").expect("photo");
        assert!(
            (first[0] - tile[0]).abs() < 8.0 && (first[2] - tile[2]).abs() < 8.0,
            "the flight starts at the tile: {first:?} vs {tile:?}"
        );

        for _ in 0..120 {
            rt.frame(1.0 / 60.0);
        }
        let (settled, _) = rt.presented("photo").expect("photo");
        let (fit, _) = placement(WIN, [4000.0, 3000.0], &View::default());
        assert!(
            (settled[0] - fit[0]).abs() < 1.0
                && (settled[1] - fit[1]).abs() < 1.0
                && (settled[2] - fit[2]).abs() < 1.0
                && (settled[3] - fit[3]).abs() < 1.0,
            "the photo settles at its fitted place: {settled:?} vs {fit:?}"
        );
    }

    #[test]
    fn next_photo_switches_without_a_flight() {
        let mut rt = runtime(vec![image("a.jpg"), image("b.jpg")], 0);
        rt.update(|s, _| {
            fill_slot(s, Want::Px(2048), pixels(4000, 3000));
            let path = s.entries[1].path.clone();
            s.slots
                .insert((path, Want::Px(2048)), Slot::Ready(pixels(3000, 4000)));
        });
        rt.frame(0.0);
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }

        press(&mut rt, Key::Right);
        rt.frame(1.0 / 120.0);
        let (rect, _) = rt.presented("photo").expect("photo");
        let (expected, _) = placement(WIN, [3000.0, 4000.0], &View::default());
        assert!(
            (rect[0] - expected[0]).abs() < 1.0
                && (rect[1] - expected[1]).abs() < 1.0
                && (rect[2] - expected[2]).abs() < 1.0
                && (rect[3] - expected[3]).abs() < 1.0,
            "next must switch immediately: {rect:?} vs {expected:?}"
        );
    }
}
