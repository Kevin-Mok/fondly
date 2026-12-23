//! Thumbnail grid with its top bar. Card S5.
//!
//! The window is a top bar over a body. The body is the sidebar, when it is shown, beside a
//! scrolling virtual grid. The grid mounts only the tiles near the viewport, keeps `State::visible`
//! at the entries it shows, and zooms with `Ctrl` + wheel, the slider or the top-bar buttons.
use crate::state::State;
use crate::types::{
    Action, Entry, Kind, Screen, Slot, SlotKey, Sort, SortKey, Want, default_for, descending,
    flipped,
};
use crate::ui::{sidebar, statusbar, theme};
use crate::zoom::want_for;
use rune::tok::type_;
use rune::{Cx, Drag, El, ScrollSpec, Shape, SurfaceFit, Tx, VisibleRows, col, el, row, text};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Room under a tile for its filename, in points.
const NAME_H: f32 = 20.0;
/// Play badge diameter over a video tile, in points.
const BADGE: f32 = 40.0;
/// The zoom slider's track width, in points.
const SLIDER_W: f32 = 120.0;
/// The zoom slider's thumb diameter, in points.
const THUMB: f32 = 10.0;
/// The tile menu's width, in points.
const MENU_W: f32 = 168.0;
/// One tile menu row's height, in points.
const MENU_ROW_H: f32 = 28.0;
/// The slider snaps to this many columns, from 1 tile across to 10 tiles across.
const SLIDER_MAX_COLS: usize = 10;
/// The smallest cell the slider may pick while it reaches ten columns.
const SLIDER_MIN_CELL: f32 = 24.0;

/// The longest side a slot was made for, so tiers and full-size reads compare directly.
fn slot_px(want: Want) -> u32 {
    match want {
        Want::Thumb(tier) => tier as u32,
        Want::Px(px) => px,
    }
}

/// The slot a tile draws: the exact want when it is there, else the largest ready one, else the
/// largest failed one, so a failure keeps its tile visible instead of showing a blank block.
fn best_slot<'a>(slots: &'a HashMap<SlotKey, Slot>, path: &Path, want: Want) -> Option<&'a Slot> {
    let mut ready: Option<(u32, &'a Slot)> = None;
    let mut failed: Option<(u32, &'a Slot)> = None;
    for ((candidate, slot_want), slot) in slots {
        if candidate.as_ref() != path {
            continue;
        }
        if *slot_want == want {
            return Some(slot);
        }
        let px = slot_px(*slot_want);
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

/// Why a tile has no picture to show, if it has none. A folder is never empty: it says why the
/// mosaic could not be made instead.
fn tile_error<'a>(slots: &'a HashMap<SlotKey, Slot>, entry: &Entry, want: Want) -> Option<&'a str> {
    if entry.size == 0 && entry.kind != Kind::Folder {
        return Some("Empty file");
    }
    match best_slot(slots, &entry.path, want) {
        Some(Slot::Failed(reason)) => Some(reason),
        _ => None,
    }
}

/// Filenames are hidden below this cell size, as pcmanfm does when tiles get small.
fn name_visible(cell: f32) -> bool {
    cell >= theme::NAME_MIN_CELL
}

/// "3 items", "1 item", "0 items".
fn count_label(count: usize) -> String {
    if count == 1 {
        "1 item".to_string()
    } else {
        format!("{count} items")
    }
}

/// The caption on the sort buttons.
fn sort_label(key: SortKey) -> &'static str {
    match key {
        SortKey::Date => "Date",
        SortKey::Name => "Name",
        SortKey::Type => "Type",
        SortKey::Size => "Size",
    }
}

/// How many tiles fit across `grid_w` with `cell` wide tiles and a `theme::GAP` between them.
fn cols_for(grid_w: f32, cell: f32) -> usize {
    let cell = cell.max(1.0);
    if grid_w <= cell {
        return 1;
    }
    let cols = ((grid_w + theme::GAP) / (cell + theme::GAP)).floor();
    (cols as usize).max(1)
}

/// The cell side that puts `cols` tiles across `grid_w`. The slider reaches all ten stops even
/// when that means a cell below `MIN_CELL`, so keep its own smaller floor.
fn cell_for_cols(grid_w: f32, cols: usize) -> f32 {
    let grid_w = grid_w.max(SLIDER_MIN_CELL);
    let cols = cols.clamp(1, SLIDER_MAX_COLS) as f32;
    let cell = ((grid_w + theme::GAP) / cols - theme::GAP).floor();
    cell.clamp(SLIDER_MIN_CELL, grid_w)
}

/// The slider position for a grid: 1 tile across is 0.0 and 10 tiles across is 1.0.
fn slider_frac(grid_w: f32, cell: f32) -> f32 {
    let cols = cols_for(grid_w.max(1.0), cell).clamp(1, SLIDER_MAX_COLS);
    (cols - 1) as f32 / (SLIDER_MAX_COLS - 1) as f32
}

/// The grid's width: the laid-out one, or before the first layout the one it is about to get, so
/// the first frame already has the right columns.
fn grid_width(s: &State, win_w: f32) -> f32 {
    if s.grid_w > 0.0 {
        return s.grid_w;
    }
    let sidebar = if s.sidebar { theme::SIDEBAR_W } else { 0.0 };
    (win_w - sidebar - 2.0 * theme::GAP).max(0.0)
}

/// The tile height with room for a name, when names are shown.
fn tile_h(cell: f32) -> f32 {
    cell + if name_visible(cell) { NAME_H } else { 0.0 }
}

/// Reveals the selected tile, so a zoom step never hides what the user is looking at.
fn reveal(s: &State, tx: &mut Tx) {
    if let Some(entry) = s.entries.get(s.selected) {
        tx.scroll_into_view(entry.path.to_string_lossy().into_owned());
    }
}

/// Applies a zoom step from a control, then keeps the selection on screen.
fn zoom(s: &mut State, action: Action, tx: &mut Tx) {
    s.apply(action, tx);
    reveal(s, tx);
}

/// The root layout stores the window size and scale for the loader and the viewer.
fn on_root_layout(s: &mut State, rect: [f32; 4], tx: &mut Tx) {
    let [_, _, w, h] = rect;
    let scale = tx.scale();
    let mut changed = false;
    if w > 0.0 && h > 0.0 && (s.win[0] != w || s.win[1] != h) {
        s.win = [w, h];
        changed = true;
    }
    if scale > 0.0 && (s.scale - scale).abs() > f32::EPSILON {
        s.scale = scale;
        changed = true;
    }
    if changed {
        s.request();
    }
}

/// The grid layout stores its width and column count, which row keys and `Action::Row` read. A
/// slider snap re-derives its cell here, so a scrollbar appearing or leaving cannot turn ten
/// chosen columns into eleven.
fn on_grid_layout(s: &mut State, rect: [f32; 4], _tx: &mut Tx) {
    let [_, _, w, _] = rect;
    let mut changed = false;
    // A sub-point wobble must not start a rebuild loop with the scrollbar appearing.
    if w > 0.0 && (s.grid_w - w).abs() > 0.5 {
        s.grid_w = w;
        changed = true;
    }
    if let Some(snap) = s.snap_cols {
        let cell = cell_for_cols(w, snap);
        if (cell - s.cell).abs() > 0.5 {
            s.cell = cell;
            changed = true;
        }
    }
    let cols = cols_for(w, s.cell);
    if cols != s.cols {
        s.cols = cols;
        changed = true;
    }
    if changed {
        s.request();
    }
}

/// Stores the entries on screen, asking the loader only when they changed. In a virtual grid
/// Rune's "rows" are items, so the range is already in entry indices.
fn on_visible_rows(s: &mut State, rows: VisibleRows) -> bool {
    let end = rows.overlapping.end.min(s.entries.len());
    let next = rows.overlapping.start.min(end)..end;
    if next == s.visible {
        return false;
    }
    s.visible = next;
    s.request();
    false
}

/// `Ctrl` + wheel zooms; a plain wheel is left to the scroll viewport.
fn on_grid_wheel(s: &mut State, event: rune::WheelEvent, tx: &mut Tx) -> bool {
    if !event.mods.ctrl {
        return false;
    }
    // Positive `dy` moves content down, which is wheel up.
    let action = if event.dy > 0.0 {
        Action::ZoomIn
    } else if event.dy < 0.0 {
        Action::ZoomOut
    } else {
        return false;
    };
    zoom(s, action, tx);
    true
}

/// The failure text on a tile: the filename over the reason, on `surface`, never an icon.
fn failed_tile(name: &str, reason: &str) -> El {
    col()
        .w_full()
        .h_full()
        .px(6.0)
        .gap(2.0)
        .center()
        .child(
            text(name.to_string())
                .font(type_::LABEL)
                .color(theme::text())
                .truncate_middle(),
        )
        .child(
            text(reason.to_string())
                .font(type_::LABEL)
                .color(theme::muted())
                .truncate_middle(),
        )
}

/// The play badge centred over a video tile.
fn play_badge(cell: f32) -> El {
    let triangle = Shape::new().fill([[0.0, 0.0], [0.0, 14.0], [10.0, 7.0]], theme::text());
    row()
        .absolute((cell - BADGE).max(0.0) * 0.5, (cell - BADGE).max(0.0) * 0.5)
        .size(BADGE, BADGE)
        .radius(BADGE * 0.5)
        .fill(theme::surface().alpha(0.82))
        .border(1.0, theme::border())
        .center()
        .child(el().size(10.0, 14.0).shape(triangle))
}

/// The folder badge: a small disc holding a folder glyph, 6 pt in from the tile's bottom-left
/// corner once its mosaic is ready.
fn folder_badge(cell: f32) -> El {
    let diameter = (cell * 0.16).clamp(16.0, 26.0);
    let width = diameter * 0.5;
    let scale = width / 16.0;
    let glyph = Shape::new().fill(
        [
            [0.0, 2.0],
            [0.0, 12.0],
            [16.0, 12.0],
            [16.0, 4.0],
            [8.0, 4.0],
            [6.0, 2.0],
        ]
        .map(|[x, y]| [x * scale, y * scale]),
        theme::text(),
    );
    row()
        .key("folder-badge")
        .absolute(6.0, cell - diameter - 6.0)
        .size(diameter, diameter)
        .radius(diameter * 0.5)
        .fill(theme::surface().alpha(0.82))
        .border(1.0, theme::border())
        .center()
        .child(el().size(width, 12.0 * scale).shape(glyph))
}

/// The action a press on tile `i` means: extend from the anchor with Shift, toggle the mark
/// with Ctrl or ⌘, and otherwise select.
fn press_action(mods: rune::Mods, i: usize) -> Action {
    if mods.shift {
        Action::MarkTo(i)
    } else if mods.ctrl || mods.cmd {
        Action::ToggleMark(i)
    } else {
        Action::Select(i)
    }
}

/// One tile: the best slot it has, a play badge for videos, its name when tiles are big enough,
/// the soft ring when it is marked, and the accent ring when it is selected. One press selects it
/// or marks it; a double press opens it.
fn tile(s: &State, i: usize) -> El {
    let entry = &s.entries[i];
    let cell = s.cell;
    let label = entry.name.to_string();
    let want = want_for(cell, s.scale);
    // The viewer's photo carries the same id, so it grows out of this tile.
    let mut area = el()
        .matched(entry.path.to_string_lossy().into_owned())
        .w_full()
        .h(cell)
        .radius(theme::RADIUS)
        .fill(theme::surface());
    let error = tile_error(&s.slots, entry, want);
    if let Some(reason) = error {
        area = area.child(failed_tile(&entry.name, reason));
    } else if let Some(Slot::Ready(pixels)) = best_slot(&s.slots, &entry.path, want) {
        area = area.pixels_fit(pixels, SurfaceFit::Fit);
    }
    if entry.kind == Kind::Video && error.is_none() {
        area = area.child(play_badge(cell));
    }
    if entry.kind == Kind::Folder
        && matches!(best_slot(&s.slots, &entry.path, want), Some(Slot::Ready(_)))
    {
        area = area.child(folder_badge(cell));
    }

    let mut children = vec![area];
    if name_visible(cell) {
        children.push(
            row().w_full().h(NAME_H).px(6.0).center_y().child(
                text(label.clone())
                    .font(type_::LABEL)
                    .color(theme::text())
                    .truncate_middle(),
            ),
        );
    }

    if s.marked.iter().any(|marked| marked == &entry.path) {
        children.push(
            el().absolute(0.0, 0.0)
                .size(cell, tile_h(cell))
                .radius(theme::RADIUS)
                .border(2.0, theme::accent().alpha(0.45)),
        );
    }

    if i == s.selected {
        // Last, so the picture cannot cover the ring.
        children.push(
            el().absolute(0.0, 0.0)
                .size(cell, tile_h(cell))
                .radius(theme::RADIUS)
                .border(2.0, theme::accent()),
        );
    }

    col()
        .size(cell, tile_h(cell))
        .role("button")
        .label(label)
        .focusable(true)
        .focus_ring(2.0, 1.0, theme::accent())
        .press_scale(0.97)
        .children(children)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            let mods = tx.mods();
            s.apply(press_action(mods, i), tx);
            if tx.press_clicks() >= 2 {
                s.apply(Action::Open, tx);
            }
        })
        .on_secondary_press(
            move |s: &mut State, press: rune::PointerPress, tx: &mut Tx| {
                s.apply(Action::OpenMenu(i, [press.x, press.y]), tx)
            },
        )
}

/// Keeps a tile menu of `rows` rows at `x, y`, 8 pt inside the window `win`.
fn menu_origin(x: f32, y: f32, win: [f32; 2], rows: usize) -> [f32; 2] {
    let last_x = (win[0] - MENU_W - 8.0).max(8.0);
    let last_y = (win[1] - MENU_ROW_H * rows as f32 - 8.0).max(8.0);
    [x.clamp(8.0, last_x), y.clamp(8.0, last_y)]
}

/// One menu row: its key, caption and the action it applies to the menu's entry.
fn menu_row(key: &'static str, caption: &str, at: usize, action: Action) -> El {
    row()
        .key(key)
        .w_full()
        .h(MENU_ROW_H)
        .px(10.0)
        .center_y()
        .hover_fill(theme::border())
        .child(
            text(caption.to_string())
                .font(type_::LABEL)
                .color(theme::text())
                .truncate_middle(),
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.apply(Action::Select(at), tx);
            s.apply(action.clone(), tx);
        })
}

/// The right-click menu for the tile it was opened on. A folder gets Open only.
fn context_menu(s: &State) -> Option<El> {
    if s.screen != Screen::Grid {
        return None;
    }
    let menu = s.menu?;
    let entry = s.entries.get(menu.at)?;
    let rows = if entry.kind == Kind::Folder { 1 } else { 2 };
    let [x, y] = menu_origin(menu.x, menu.y, s.win, rows);
    let mut sheet = col()
        .absolute(x, y)
        .w(MENU_W)
        .radius(theme::RADIUS)
        .fill(theme::raised())
        .border(1.0, theme::border())
        .shadow(4.0, 12.0, theme::viewer_bg())
        .child(menu_row("menu-open", "Open", menu.at, Action::Open));
    if entry.kind != Kind::Folder {
        sheet = sheet.child(menu_row(
            "menu-trash",
            "Move to Trash",
            menu.at,
            Action::AskDelete,
        ));
    }
    Some(sheet)
}

/// The scrolling virtual grid. Its tiles are keyed by path, so `Tx::scroll_into_view` finds them.
fn grid_view(s: &State, grid_w: f32) -> El {
    let cell = s.cell;
    let scroll = col()
        .key("grid-scroll")
        .w_full()
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if s.entries.is_empty() {
        return scroll.child(
            row()
                .key("grid-empty")
                .w_full()
                .h_full()
                .center()
                .child(text("Empty folder").font(type_::BODY).color(theme::muted())),
        );
    }
    let grid = col()
        .key("grid")
        .w_full()
        .gap(theme::GAP)
        .on_layout_tx(on_grid_layout)
        .virtual_grid(
            s.entries.len(),
            (cell, tile_h(cell)),
            |s: &State, i| Cow::Owned(s.entries[i].path.to_string_lossy().into_owned()),
            tile,
        )
        .virtual_grid_cols(cols_for(grid_w, cell))
        .virtual_overscan(1.5, 0.25)
        .on_wheel(on_grid_wheel)
        .on_visible_rows_detail(on_visible_rows);
    scroll.child(col().w_full().padding(theme::GAP).child(grid))
}

/// One top-bar button: a caption for the eye, a label for the screen reader, and its action.
fn bar_button(key: &'static str, caption: &'static str, label: &'static str, action: Action) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_ring(2.0, 1.0, theme::accent())
        .h_full()
        .px(8.0)
        .center()
        .radius(theme::RADIUS)
        .press_scale(0.96)
        .hover_fill(theme::raised())
        .on_press(move |s: &mut State, tx: &mut Tx| s.apply(action.clone(), tx))
        .child(text(caption).font(type_::LABEL).color(theme::text()))
}

/// A Back or Forward button: `bar_button` when it leads somewhere, a muted caption otherwise.
fn nav_button(
    key: &'static str,
    caption: &'static str,
    label: &'static str,
    action: Action,
    enabled: bool,
) -> El {
    if enabled {
        return bar_button(key, caption, label, action);
    }
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(false)
        .h_full()
        .px(8.0)
        .center()
        .radius(theme::RADIUS)
        .child(text(caption).font(type_::LABEL).color(theme::muted()))
}

/// A zoom button, which also reveals the selected tile after the step.
fn zoom_button(key: &'static str, caption: &'static str, label: &'static str, up: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_ring(2.0, 1.0, theme::accent())
        .h_full()
        .px(8.0)
        .center()
        .radius(theme::RADIUS)
        .press_scale(0.96)
        .hover_fill(theme::raised())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            let action = if up { Action::ZoomIn } else { Action::ZoomOut };
            zoom(s, action, tx);
        })
        .child(text(caption).font(type_::LABEL).color(theme::text()))
}

/// A sort choice. `sort` is what a press applies, and `current` is the grid's sort now, so the
/// active button can flip it. The active one is drawn in the accent colour with its direction.
fn sort_button(key: &'static str, sort: Sort, current: Sort) -> El {
    let this = crate::types::key(sort);
    let active = crate::types::key(current) == this;
    let caption = if active {
        format!(
            "{}{}",
            sort_label(this),
            if descending(current) { "▾" } else { "▴" }
        )
    } else {
        sort_label(this).to_string()
    };
    row()
        .key(key)
        .role("button")
        .label(format!("Sort by {}", sort_label(this).to_lowercase()))
        .focusable(true)
        .focus_ring(2.0, 1.0, theme::accent())
        .h_full()
        .px(8.0)
        .center()
        .radius(theme::RADIUS)
        .press_scale(0.96)
        .hover_fill(theme::raised())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            let next = if active {
                flipped(s.sort)
            } else {
                sort
            };
            s.apply(Action::SetSort(next), tx);
        })
        .child(text(caption).font(type_::LABEL).color(if active {
            theme::accent()
        } else {
            theme::muted()
        }))
}

/// The Folders toggle: a labelled button drawn like a sort choice, accent when folder tiles show.
fn folders_toggle(show: bool) -> El {
    row()
        .key("toggle-folders")
        .role("button")
        .label(if show { "Hide folders" } else { "Show folders" })
        .focusable(true)
        .focus_ring(2.0, 1.0, theme::accent())
        .h_full()
        .px(8.0)
        .center()
        .radius(theme::RADIUS)
        .press_scale(0.96)
        .hover_fill(theme::raised())
        .on_press(|s: &mut State, tx: &mut Tx| s.apply(Action::ToggleFolders, tx))
        .child(text("Folders").font(type_::LABEL).color(if show {
            theme::accent()
        } else {
            theme::muted()
        }))
}

/// The zoom slider: a track with a thumb snapped to the column count. A drag picks the nearest
/// of 1..=10 tiles across, so the grid lands on a predictable width per row.
fn zoom_slider(s: &State, grid_w: f32) -> El {
    let frac = s
        .snap_cols
        .map(|cols| (cols - 1) as f32 / (SLIDER_MAX_COLS - 1) as f32)
        .unwrap_or_else(|| slider_frac(grid_w, s.cell));
    col()
        .key("zoom-slider")
        .w(SLIDER_W)
        .h(theme::TOP_BAR_H)
        .role("slider")
        .label("Thumbnail size")
        .focusable(true)
        .focus_ring(2.0, 1.0, theme::accent())
        .on_drag(|s: &mut State, drag: &mut Drag, tx: &mut Tx| {
            if drag.w <= 0.0 {
                return;
            }
            let frac = (drag.x / drag.w).clamp(0.0, 1.0);
            let cols = 1 + (frac * (SLIDER_MAX_COLS - 1) as f32).round() as usize;
            let cell = cell_for_cols(s.grid_w, cols);
            if (cell - s.cell).abs() > 0.5 || s.snap_cols != Some(cols) {
                s.cell = cell;
                s.snap_cols = Some(cols);
                s.request();
                reveal(s, tx);
            }
        })
        .child(
            el().absolute(0.0, (theme::TOP_BAR_H - 4.0) * 0.5)
                .w(SLIDER_W)
                .h(4.0)
                .radius(2.0)
                .fill(theme::border()),
        )
        .child(
            el().absolute(frac * (SLIDER_W - THUMB), (theme::TOP_BAR_H - THUMB) * 0.5)
                .size(THUMB, THUMB)
                .radius(THUMB * 0.5)
                .fill(theme::accent()),
        )
}

/// The clickable path: every folder from the root down, each going straight there.
fn path_parts(s: &State) -> Vec<El> {
    let mut parts: Vec<(String, PathBuf)> = Vec::new();
    let mut path = PathBuf::new();
    for component in s.dir.components() {
        path.push(component.as_os_str());
        let label = if component.as_os_str().is_empty() {
            "/".to_string()
        } else {
            component.as_os_str().to_string_lossy().into_owned()
        };
        parts.push((label, path.clone()));
    }
    let last = parts.len().saturating_sub(1);
    let mut out = Vec::new();
    for (i, (label, folder)) in parts.into_iter().enumerate() {
        let key: &'static str = match i {
            0 => "crumb-0",
            _ => "",
        };
        let current = i == last;
        let mut crumb = row()
            .role("button")
            .label(format!("Go to {}", folder.display()))
            .focusable(!current)
            .focus_ring(2.0, 1.0, theme::accent())
            .h_full()
            .px(6.0)
            .center()
            .radius(theme::RADIUS)
            .hover_fill(theme::raised());
        if !key.is_empty() {
            crumb = crumb.key(key);
        }
        if !current {
            crumb = crumb.on_press(move |s: &mut State, tx: &mut Tx| {
                s.apply(Action::Go(folder.clone()), tx);
            });
        }
        out.push(
            crumb.child(text(label).font(type_::LABEL).color(if current {
                theme::text()
            } else {
                theme::muted()
            })),
        );
        if !current {
            out.push(
                row()
                    .h_full()
                    .center()
                    .child(text("›").font(type_::LABEL).color(theme::muted())),
            );
        }
    }
    out
}

/// The top bar: parent, the path, the item count, sort, and the zoom slider.
fn top_bar(s: &State, grid_w: f32) -> El {
    row()
        .key("top-bar")
        .w_full()
        .h(theme::TOP_BAR_H)
        .px(8.0)
        .gap(4.0)
        .center_y()
        .fill(theme::surface())
        .border_sides([0.0, 0.0, 1.0, 0.0], theme::border())
        .child(nav_button(
            "nav-back",
            "‹",
            "Back",
            Action::HistoryBack,
            s.history_at > 0,
        ))
        .child(nav_button(
            "nav-forward",
            "›",
            "Forward",
            Action::HistoryForward,
            s.history_at + 1 < s.history.len(),
        ))
        .child(bar_button(
            "up",
            "Up",
            "Go to the parent folder",
            Action::Parent,
        ))
        .children(path_parts(s))
        .child(
            text(count_label(s.entries.len()))
                .font(type_::LABEL)
                .color(theme::muted()),
        )
        .child(el().grow(1.0))
        .child(folders_toggle(s.show_folders))
        .child(sort_button("sort-date", default_for(SortKey::Date), s.sort))
        .child(sort_button("sort-name", default_for(SortKey::Name), s.sort))
        .child(sort_button("sort-type", default_for(SortKey::Type), s.sort))
        .child(sort_button("sort-size", default_for(SortKey::Size), s.sort))
        .child(zoom_button("zoom-out", "−", "Zoom out", false))
        .child(zoom_slider(s, grid_w))
        .child(zoom_button("zoom-in", "+", "Zoom in", true))
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let grid_w = grid_width(s, cx.window_size().0);
    let body = if s.sidebar {
        row()
            .key("body")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(sidebar::view(s, cx))
            .child(grid_view(s, grid_w))
    } else {
        row()
            .key("body")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(grid_view(s, grid_w))
    };
    let mut screen = col()
        .key("grid-screen")
        .w_full()
        .h_full()
        .fill(theme::bg())
        .on_layout_tx(on_root_layout)
        .child(top_bar(s, grid_w))
        .child(body)
        .child(statusbar::view(s, cx))
        .on_background_press(|s: &mut State, tx: &mut Tx| s.apply(Action::CloseMenu, tx));
    if let Some(menu) = context_menu(s) {
        screen = screen.child(menu);
    }
    screen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Entry, Screen, Tier};
    use rune::{Env, Mods, Runtime, WheelEvent};
    use std::collections::HashSet;
    use std::ops::Range;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn make_entry(dir: &Path, index: usize, name: &str, kind: Kind) -> Entry {
        Entry {
            path: Arc::from(dir.join(name)),
            name: Arc::from(name),
            kind,
            mtime: index as i64,
            taken: index as i64,
            size: 1,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("fondly-grid-{name}-{}", std::process::id()))
    }

    /// A folder tile: `Kind::Folder`, size 0, as the listing makes it.
    fn make_folder_entry(dir: &Path, index: usize, name: &str) -> Entry {
        Entry {
            path: Arc::from(dir.join(name)),
            name: Arc::from(name),
            kind: Kind::Folder,
            mtime: index as i64,
            taken: index as i64,
            size: 0,
        }
    }

    /// Whether any mounted element carries the folder badge.
    fn badge_mounted(rt: &Runtime<State>) -> bool {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("folder-badge"))
    }

    #[test]
    fn folder_tile_wears_a_badge_when_its_mosaic_is_ready() {
        let dir = temp_dir("folder-badge");
        let mut s = State::new(dir.clone());
        s.entries = vec![make_folder_entry(&dir, 0, "album")];
        s.slots.insert(
            (s.entries[0].path.clone(), want_for(s.cell, 1.0)),
            Slot::Ready(rune::Pixels::from_rgba(64, 64, vec![0; 16_384])),
        );
        let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(badge_mounted(&rt), "the folder tile has no folder-badge");
    }

    #[test]
    fn folder_tile_without_a_mosaic_has_no_badge() {
        let dir = temp_dir("folder-no-badge");
        let mut s = State::new(dir.clone());
        s.entries = vec![make_folder_entry(&dir, 0, "album")];
        let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert!(!badge_mounted(&rt), "a plain folder tile wore a badge");
    }

    #[test]
    fn folder_tile_with_no_photos_says_so_not_empty_file() {
        let folder = make_folder_entry(&temp_dir("folder-no-photos"), 0, "album");
        let want = Want::Thumb(Tier::Large);
        let mut slots = HashMap::new();
        assert_eq!(
            tile_error(&slots, &folder, want),
            None,
            "a folder with no slot yet is still loading"
        );
        slots.insert(
            (folder.path.clone(), want),
            Slot::Failed(Arc::from("No photos")),
        );
        assert_eq!(tile_error(&slots, &folder, want), Some("No photos"));
    }

    #[test]
    fn folder_tile_toggle_button_hides_folders() {
        let dir = temp_dir("folder-toggle");
        std::fs::create_dir_all(dir.join("album")).expect("create folder");
        std::fs::write(dir.join("a.jpg"), [0u8; 3]).expect("write file");
        let mut s = State::new(dir.clone());
        let mut tx = Tx::default();
        s.apply(Action::Go(dir.clone()), &mut tx);
        assert!(s.show_folders);
        assert_eq!(s.entries[0].kind, Kind::Folder);
        let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        rt.click("toggle-folders");
        assert!(
            !rt.state.show_folders,
            "the toggle did not hide folder tiles"
        );
        rt.click("toggle-folders");
        assert!(rt.state.show_folders, "the toggle did not show them again");
    }

    #[test]
    fn five_thousand_entries_mount_fewer_than_300_tiles() {
        let dir = temp_dir("mount");
        let mut s = State::new(dir.clone());
        s.entries = (0..5_000)
            .map(|i| make_entry(&dir, i, &format!("f{i:04}.jpg"), Kind::Image))
            .collect();
        let keys: HashSet<String> = s
            .entries
            .iter()
            .map(|e| e.path.to_string_lossy().into_owned())
            .collect();
        let mut rt = Runtime::new(s, view, (1_200.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let mounted = rt
            .elements()
            .iter()
            .filter(|e| e.key.as_ref().is_some_and(|k| keys.contains(k)))
            .count();
        assert!(mounted > 0, "no tiles mounted");
        assert!(mounted < 300, "mounted {mounted} tiles");
    }

    #[test]
    fn clicking_tile_3_selects_it() {
        let dir = temp_dir("click");
        let mut s = State::new(dir.clone());
        s.entries = (0..8)
            .map(|i| make_entry(&dir, i, &format!("f{i}.jpg"), Kind::Image))
            .collect();
        let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let key = rt.state.entries[3].path.to_string_lossy().into_owned();
        rt.click(&key);
        assert_eq!(rt.state.selected, 3);
    }

    #[test]
    fn double_click_on_video_opens_it_without_the_viewer() {
        let dir = temp_dir("video");
        let mut s = State::new(dir.clone());
        s.entries = vec![
            make_entry(&dir, 0, "a.jpg", Kind::Image),
            make_entry(&dir, 1, "b.jpg", Kind::Image),
            make_entry(&dir, 2, "clip.mp4", Kind::Video),
            make_entry(&dir, 3, "c.jpg", Kind::Image),
        ];
        let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let key = rt.state.entries[2].path.to_string_lossy().into_owned();
        let video = PathBuf::from(&key);
        rt.click(&key);
        rt.click(&key);
        let requests = rt.take_path_requests();
        assert!(
            requests.iter().any(|r| r.path == video),
            "open_path not asked for: {requests:?}"
        );
        assert_eq!(rt.state.screen, Screen::Grid);
    }

    #[test]
    fn best_slot_prefers_the_exact_want() {
        let path: Arc<Path> = Arc::from(Path::new("/photos/a.jpg"));
        let mut slots: HashMap<_, Slot> = HashMap::new();
        slots.insert(
            (Arc::clone(&path), Want::Thumb(Tier::Large)),
            Slot::Ready(rune::Pixels::from_rgba(2, 2, vec![0; 16])),
        );
        slots.insert(
            (Arc::clone(&path), Want::Thumb(Tier::XLarge)),
            Slot::Ready(rune::Pixels::from_rgba(4, 4, vec![0; 64])),
        );
        let best = best_slot(&slots, &path, Want::Thumb(Tier::Large)).expect("a slot");
        match best {
            Slot::Ready(px) => assert_eq!(px.size(), (2, 2)),
            Slot::Failed(_) => panic!("exact slot must win over a larger one"),
        }
    }

    #[test]
    fn best_slot_falls_back_to_the_largest_available() {
        let path: Arc<Path> = Arc::from(Path::new("/photos/b.jpg"));
        let mut slots: HashMap<_, Slot> = HashMap::new();
        slots.insert(
            (Arc::clone(&path), Want::Thumb(Tier::Normal)),
            Slot::Ready(rune::Pixels::from_rgba(2, 2, vec![0; 16])),
        );
        slots.insert(
            (Arc::clone(&path), Want::Thumb(Tier::XLarge)),
            Slot::Ready(rune::Pixels::from_rgba(3, 3, vec![0; 36])),
        );
        slots.insert(
            (Arc::clone(&path), Want::Px(4_096)),
            Slot::Ready(rune::Pixels::from_rgba(5, 5, vec![0; 100])),
        );
        let best = best_slot(&slots, &path, Want::Thumb(Tier::XxLarge)).expect("a slot");
        match best {
            Slot::Ready(px) => assert_eq!(px.size(), (5, 5)),
            Slot::Failed(_) => panic!("largest ready slot expected"),
        }
    }

    #[test]
    fn best_slot_keeps_a_failed_slot_visible() {
        let path: Arc<Path> = Arc::from(Path::new("/photos/c.jpg"));
        let mut slots: HashMap<_, Slot> = HashMap::new();
        slots.insert(
            (Arc::clone(&path), Want::Thumb(Tier::Normal)),
            Slot::Failed(Arc::from("bad file")),
        );
        assert!(matches!(
            best_slot(&slots, &path, Want::Thumb(Tier::Large)),
            Some(Slot::Failed(_))
        ));
        assert!(
            best_slot(
                &slots,
                Path::new("/photos/other.jpg"),
                Want::Thumb(Tier::Large)
            )
            .is_none()
        );
    }

    #[test]
    fn names_hide_below_120_points() {
        assert!(!name_visible(96.0));
        assert!(!name_visible(119.9));
        assert!(name_visible(120.0));
        assert!(name_visible(400.0));
    }

    #[test]
    fn count_and_sort_labels() {
        assert_eq!(count_label(0), "0 items");
        assert_eq!(count_label(1), "1 item");
        assert_eq!(count_label(2), "2 items");
        assert_eq!(sort_label(SortKey::Date), "Date");
        assert_eq!(sort_label(SortKey::Name), "Name");
        assert_eq!(sort_label(SortKey::Type), "Type");
        assert_eq!(sort_label(SortKey::Size), "Size");
    }

    #[test]
    fn sort_by_clicking_the_active_sort_flips_it() {
        use crate::types::{default_for, SortKey};

        let dir = temp_dir("sort-flip");
        std::fs::create_dir_all(&dir).expect("create dir");
        std::fs::write(dir.join("a.jpg"), [0u8; 3]).expect("write a");
        std::fs::write(dir.join("b.jpg"), [0u8; 6]).expect("write b");
        let mut s = State::new(dir.clone());
        s.sort = default_for(SortKey::Date);
        let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.sort, Sort::DateDesc);

        rt.click("sort-date");
        assert_eq!(
            rt.state.sort,
            Sort::DateAsc,
            "clicking the active Date sort did not flip it"
        );
        rt.click("sort-date");
        assert_eq!(rt.state.sort, Sort::DateDesc, "a second click did not flip back");

        rt.click("sort-name");
        assert_eq!(rt.state.sort, Sort::NameAsc, "an inactive sort applies its default");
    }

    #[test]
    fn columns_follow_the_grid_width() {
        assert_eq!(cols_for(12.0, 200.0), 1);
        assert_eq!(cols_for(212.0, 200.0), 1);
        assert_eq!(cols_for(424.0, 200.0), 2);
        assert_eq!(cols_for(636.0, 200.0), 3);
        assert_eq!(cols_for(0.0, 200.0), 1);
    }

    #[test]
    fn slider_cell_sizes_round_trip_their_column_count() {
        let grid_w = 1_136.0;
        for cols in 1..=SLIDER_MAX_COLS {
            let cell = cell_for_cols(grid_w, cols);
            assert_eq!(cols_for(grid_w, cell), cols, "cols {cols}, cell {cell}");
            assert!((slider_frac(grid_w, cell) - (cols - 1) as f32 / 9.0).abs() < 0.001);
        }
        // A narrow grid cannot fit ten columns even at the smallest cell.
        assert_eq!(cell_for_cols(300.0, SLIDER_MAX_COLS), SLIDER_MIN_CELL);
        assert_eq!(cols_for(300.0, SLIDER_MIN_CELL), 8);
    }

    /// Presses on `key` and moves the pointer to `to_x`, as a slider drag.
    fn drag_to(rt: &mut Runtime<State>, key: &str, to_frac: f32) {
        let ([x, y, w, h], _) = rt.presented(key).expect("slider");
        let y = y + h * 0.5;
        let start = x + 2.0;
        let end = x + w * to_frac;
        rt.pointer_move(start, y);
        rt.pointer_down(start, y);
        rt.frame(1.0 / 60.0);
        for k in 1..=6 {
            let f = k as f32 / 6.0;
            rt.pointer_move(start + (end - start) * f, y);
            rt.frame(1.0 / 60.0);
        }
        rt.pointer_up(end, y);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn dragging_the_slider_snaps_to_whole_columns() {
        let mut rt = settle(20);
        drag_to(&mut rt, "zoom-slider", 1.0);
        assert_eq!(rt.state.cols, SLIDER_MAX_COLS, "cell {}", rt.state.cell);
        assert_eq!(cols_for(rt.state.grid_w, rt.state.cell), SLIDER_MAX_COLS);
        drag_to(&mut rt, "zoom-slider", 0.0);
        assert_eq!(rt.state.cols, 1);
        assert!(
            (rt.state.cell - rt.state.grid_w).abs() < 1.0,
            "cell {}",
            rt.state.cell
        );
        // A drag landing mid-track rounds to the nearest of the ten stops.
        drag_to(&mut rt, "zoom-slider", 0.55);
        assert_eq!(rt.state.cols, 6, "cell {}", rt.state.cell);
    }

    #[test]
    fn a_slider_snap_keeps_its_columns_when_the_grid_width_changes() {
        let mut rt = settle(20);
        rt.update(|s, tx| {
            s.cell = 200.0;
            s.snap_cols = Some(SLIDER_MAX_COLS);
            on_grid_layout(s, [0.0, 0.0, 1_100.0, 800.0], tx);
        });
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.cols, SLIDER_MAX_COLS, "cell {}", rt.state.cell);
        assert_eq!(cols_for(rt.state.grid_w, rt.state.cell), SLIDER_MAX_COLS);
        // Another zoom control releases the snap.
        rt.update(|s, tx| s.apply(Action::ZoomReset, tx));
        assert_eq!(rt.state.snap_cols, None);
        assert_eq!(rt.state.cell, 200.0);
    }

    /// Mounts `count` entries and lays out a stable first frame.
    fn settle(count: usize) -> Runtime<State> {
        let dir = temp_dir(&format!("settle-{count}"));
        let mut s = State::new(dir.clone());
        s.entries = (0..count)
            .map(|i| make_entry(&dir, i, &format!("f{i:04}.jpg"), Kind::Image))
            .collect();
        let mut rt = Runtime::new(s, view, (1_200.0, 800.0), Env::new(true, 1.0));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    #[test]
    fn ctrl_wheel_zooms_the_grid_one_step() {
        let mut rt = settle(20);
        assert_eq!(rt.state.cell, 200.0);
        rt.wheel_event(WheelEvent::new(0.0, 6.0).at(600.0, 400.0).mods(Mods::CTRL));
        rt.frame(1.0 / 60.0);
        assert!((rt.state.cell - 240.0).abs() < 0.01, "{}", rt.state.cell);
        rt.wheel_event(WheelEvent::new(0.0, -6.0).at(600.0, 400.0).mods(Mods::CTRL));
        rt.frame(1.0 / 60.0);
        assert!((rt.state.cell - 200.0).abs() < 0.01, "{}", rt.state.cell);
    }

    #[test]
    fn scrolling_moves_the_visible_entry_range() {
        let mut rt = settle(5_000);
        let cols = rt.state.cols;
        assert!(cols > 1, "cols {cols}");
        let first = rt.state.visible.clone();
        assert!(!first.is_empty(), "visible {first:?}");
        assert_eq!(first.start % cols, 0);
        rt.update(|_, tx| tx.scroll_to_y("grid-scroll", 900.0));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        let after = rt.state.visible.clone();
        assert_ne!(after, first, "visible range did not change");
        assert!(after.start > first.start, "visible {after:?}");
        assert!(after.end <= 5_000, "visible {after:?}");
        assert_eq!(after.start % cols, 0, "visible {after:?}");
    }

    #[test]
    fn clicking_a_sidebar_folder_changes_it() {
        let dir = temp_dir("sidebar-click");
        let inner = dir.join("inner");
        std::fs::create_dir_all(&inner).expect("create folder");
        let mut s = State::new(dir.clone());
        s.subdirs = vec![inner.clone()];
        let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let key = inner.to_string_lossy().into_owned();
        rt.click(&key);
        assert_eq!(rt.state.dir, inner);
    }

    /// The entries whose tiles are drawn inside the scroll viewport.
    fn on_screen(rt: &Runtime<State>) -> Range<usize> {
        let ([_, top, _, height], _) = rt.presented("grid-scroll").expect("viewport");
        let shown: Vec<usize> = (0..rt.state.entries.len())
            .filter(|&i| {
                let key = rt.state.entries[i].path.to_string_lossy().into_owned();
                rt.presented(&key)
                    .is_some_and(|([_, y, _, h], _)| y + h > top && y < top + height)
            })
            .collect();
        match (shown.first(), shown.last()) {
            (Some(first), Some(last)) => *first..last + 1,
            _ => 0..0,
        }
    }

    #[test]
    fn visible_matches_the_tiles_on_screen_at_the_top_and_the_end() {
        let mut rt = settle(500);
        assert_eq!(rt.state.visible, on_screen(&rt), "at the top");
        rt.update(|s, tx| s.apply(Action::Last, tx));
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(on_screen(&rt).end, 500, "the last tile is on screen");
        assert_eq!(rt.state.visible, on_screen(&rt), "at the end");
    }

    #[test]
    fn a_plain_wheel_down_scrolls_the_grid() {
        let mut rt = settle(500);
        rt.wheel_event(WheelEvent::new(0.0, -600.0).at(600.0, 400.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.cell, 200.0);
        assert!(rt.state.visible.start > 0, "{:?}", rt.state.visible);
        assert_eq!(rt.state.visible, on_screen(&rt));
    }

    #[test]
    fn an_empty_file_says_so() {
        let mut entry = make_entry(&temp_dir("empty"), 0, "zero.jpg", Kind::Image);
        let mut slots = HashMap::new();
        let want = Want::Thumb(Tier::Large);
        assert_eq!(tile_error(&slots, &entry, want), None);
        slots.insert(
            (entry.path.clone(), want),
            Slot::Failed(Arc::from("bad file")),
        );
        assert_eq!(tile_error(&slots, &entry, want), Some("bad file"));
        entry.size = 0;
        assert_eq!(tile_error(&slots, &entry, want), Some("Empty file"));
    }

    #[test]
    fn opening_a_photo_flies_it_out_of_its_tile() {
        fn screens(s: &State, cx: &mut Cx<State>) -> El {
            let screen = match s.screen {
                Screen::Grid => view(s, cx),
                Screen::Viewer => crate::ui::viewer::view(s, cx),
            };
            col().key("app").w_full().h_full().child(screen)
        }
        let dir = temp_dir("fly");
        let mut s = State::new(dir.clone());
        s.entries = vec![make_entry(&dir, 0, "a.jpg", Kind::Image)];
        s.slots.insert(
            (s.entries[0].path.clone(), want_for(s.cell, 1.0)),
            Slot::Ready(rune::Pixels::from_rgba(200, 200, vec![0; 160_000])),
        );
        let mut rt = Runtime::new(s, screens, (1_200.0, 800.0), Env::new(true, 1.0));
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        rt.update(|s, tx| s.apply(Action::Open, tx));
        rt.frame(1.0 / 60.0);
        let early = rt.presented("photo").expect("photo").0[2];
        for _ in 0..120 {
            rt.frame(1.0 / 60.0);
        }
        let settled = rt.presented("photo").expect("photo").0[2];
        assert!(early < settled * 0.9, "no flight: {early} then {settled}");
    }

    #[test]
    fn the_first_frame_already_has_every_column() {
        let dir = temp_dir("first");
        let mut s = State::new(dir.clone());
        s.entries = (0..40)
            .map(|i| make_entry(&dir, i, &format!("f{i}.jpg"), Kind::Image))
            .collect();
        let mut rt = Runtime::new(s, view, (1_200.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let place = |rt: &Runtime<State>, i: usize| {
            let key = rt.state.entries[i].path.to_string_lossy().into_owned();
            rt.presented(&key).expect("tile").0
        };
        let (first, second) = (place(&rt, 0), place(&rt, 1));
        assert_eq!(first[1], second[1], "tiles 0 and 1 share a row");
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(place(&rt, 1), second, "the layout does not jump");
    }

    #[test]
    fn tiles_keep_a_gap_from_the_sidebar_and_the_top_bar() {
        let rt = settle(40);
        let key = rt.state.entries[0].path.to_string_lossy().into_owned();
        let (tile, _) = rt.presented(&key).expect("tile");
        assert!(tile[0] >= theme::SIDEBAR_W + theme::GAP - 0.5, "{tile:?}");
        assert!(tile[1] >= theme::TOP_BAR_H + theme::GAP - 0.5, "{tile:?}");
    }

    #[test]
    fn status_bar_is_mounted_under_the_grid() {
        let rt = settle(20);
        let ([_, grid_y, _, grid_h], _) = rt.presented("grid-scroll").expect("the grid");
        let ([bar_x, bar_y, bar_w, bar_h], _) = rt.presented("status-bar").expect("the status bar");
        assert_eq!(bar_h, theme::STATUS_BAR_H, "the bar's height");
        assert!(
            bar_x <= 0.5 && (bar_w - 1_200.0).abs() < 1.0,
            "the bar does not span the window: {bar_x}, {bar_w}"
        );
        assert!(
            bar_y >= grid_y + grid_h - 0.5,
            "the bar overlaps the grid: {bar_y} against {}",
            grid_y + grid_h
        );
        assert!(
            bar_y + bar_h <= 800.5,
            "the bar hangs past the window: {}",
            bar_y + bar_h
        );
    }

    /// The card's own tests, under a `history` module so `cargo test history` runs them all.
    mod history {
        use super::*;

        /// Whether the element `key` accepts keyboard focus, or `None` if it is not mounted.
        fn focusable(rt: &Runtime<State>, key: &str) -> Option<bool> {
            rt.elements()
                .iter()
                .find(|e| e.key.as_deref() == Some(key))
                .map(|e| e.focusable)
        }

        #[test]
        fn back_and_forward_buttons_follow_history() {
            let dir = temp_dir("nav-history");
            let album = dir.join("album");
            std::fs::create_dir_all(&album).expect("create folder");
            std::fs::write(dir.join("a.jpg"), [0u8; 3]).expect("write file");
            let s = State::new(dir.clone());
            let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
            assert_eq!(focusable(&rt, "nav-back"), Some(false), "at the start");
            assert_eq!(focusable(&rt, "nav-forward"), Some(false), "at the start");
            let target = album.clone();
            rt.update(|s, tx| s.apply(Action::Go(target), tx));
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
            assert_eq!(
                focusable(&rt, "nav-back"),
                Some(true),
                "Back leads somewhere after a second Go"
            );
            rt.click("nav-back");
            assert_eq!(rt.state.dir, dir, "the button went back");
            assert_eq!(focusable(&rt, "nav-forward"), Some(true), "Forward leads on");
        }
    }

    /// The card's own tests, under a `menu` module so `cargo test menu` runs them all.
    mod menu {
        use super::*;

        fn menu_rt(name: &str) -> Runtime<State> {
            let dir = temp_dir(name);
            let mut s = State::new(dir.clone());
            s.entries = vec![
                make_entry(&dir, 0, "a.jpg", Kind::Image),
                make_entry(&dir, 1, "b.jpg", Kind::Image),
                make_folder_entry(&dir, 2, "album"),
            ];
            let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
            rt.frame(1.0 / 60.0);
            rt
        }

        #[test]
        fn menu_rows_open_and_trash_their_target() {
            let mut rt = menu_rt("menu-rows");
            rt.update(|s, tx| s.apply(Action::OpenMenu(1, [300.0, 200.0]), tx));
            rt.frame(1.0 / 60.0);
            assert!(rt.state.menu.is_some(), "no menu mounted");
            rt.click("menu-trash");
            let asked = rt
                .state
                .confirm_delete
                .clone()
                .expect("Trash asked about the target");
            assert_eq!(asked.len(), 1);
            assert_eq!(&*asked[0], &*rt.state.entries[1].path);
            assert_eq!(rt.state.menu, None, "the row closed the menu");

            rt.update(|s, tx| s.apply(Action::CancelDelete, tx));
            rt.update(|s, tx| s.apply(Action::OpenMenu(1, [300.0, 200.0]), tx));
            rt.frame(1.0 / 60.0);
            rt.click("menu-open");
            assert_eq!(rt.state.screen, Screen::Viewer, "Open opened the target");

            rt.update(|s, tx| s.apply(Action::Back, tx));
            rt.update(|s, tx| s.apply(Action::OpenMenu(2, [600.0, 400.0]), tx));
            rt.frame(1.0 / 60.0);
            assert!(rt.state.menu.is_some(), "a folder has a menu");
            let elements = rt.elements();
            let live = |key: &str| {
                elements
                    .iter()
                    .any(|e| !e.exiting && e.key.as_deref() == Some(key))
            };
            assert!(live("menu-open"), "the folder menu lost its Open row");
            assert!(!live("menu-trash"), "a folder has no Trash row");
        }

        #[test]
        fn menu_origin_stays_inside_the_window() {
            let win = [1_000.0, 700.0];
            assert_eq!(menu_origin(100.0, 120.0, win, 2), [100.0, 120.0]);
            let [x, y] = menu_origin(980.0, 690.0, win, 2);
            assert!(x >= 8.0 && y >= 8.0, "{x}, {y}");
            assert!(x + MENU_W <= win[0] - 8.0, "{x} overhangs");
            assert!(y + MENU_ROW_H * 2.0 <= win[1] - 8.0, "{y} overhangs");
            assert_eq!(menu_origin(-50.0, -10.0, win, 2), [8.0, 8.0]);
        }
    }

    /// The card's own tests, under a `marked` module so `cargo test marked` runs them all.
    mod marked {
        use super::*;

        #[test]
        fn press_action_marks_by_modifier() {
            assert_eq!(press_action(Mods::SHIFT, 4), Action::MarkTo(4));
            assert_eq!(press_action(Mods::CMD, 4), Action::ToggleMark(4));
            assert_eq!(
                press_action(
                    Mods {
                        ctrl: true,
                        ..Mods::NONE
                    },
                    4
                ),
                Action::ToggleMark(4)
            );
            assert_eq!(press_action(Mods::NONE, 4), Action::Select(4));
        }

        #[test]
        fn marked_tiles_get_a_soft_ring() {
            let mut rt = settle(3);
            let marked = rt.state.entries[1].path.clone();
            rt.update(|s, _| s.marked = vec![marked]);
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
            let key = rt.state.entries[1].path.to_string_lossy().into_owned();
            let elements = rt.elements();
            let tile_at = elements
                .iter()
                .position(|e| e.key.as_deref() == Some(key.as_str()))
                .expect("the marked tile mounted");
            let ring = elements.iter().any(|e| {
                if e.border_color != Some(theme::accent().alpha(0.45)) {
                    return false;
                }
                let mut parent = e.parent;
                while let Some(p) = parent {
                    if p == tile_at {
                        return true;
                    }
                    parent = elements[p].parent;
                }
                false
            });
            assert!(ring, "no soft ring on the marked tile");
        }
    }
}
