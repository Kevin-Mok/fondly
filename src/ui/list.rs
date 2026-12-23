//! The list view: a header that sorts, over one row per entry. Card `list-ui`.
use crate::details::{self, Detail};
use crate::listing::{Column, Layout};
use crate::state::State;
use crate::types::{
    Action, Entry, Kind, Sort, SortKey, Tier, Want, default_for, descending, flipped,
};
use crate::ui::{grid, select, statusbar, theme, tile};
use rune::tok::type_;
use rune::{Align, El, GrowthSpec, ScrollSpec, SurfaceFit, Tx, VisibleRows, col, el, row, text};
use std::borrow::Cow;

/// Height of the fixed column header, in points.
const HEADER_H: f32 = 28.0;
/// Row height with previews, in points.
const ROW_THUMBS_H: f32 = 48.0;
/// Row height with a small type icon instead, in points.
const ROW_PLAIN_H: f32 = 28.0;
/// Ext column width, in points.
const EXT_W: f32 = 64.0;
/// Modified and Created column width, in points.
const DATE_W: f32 = 140.0;
/// Size column width, in points.
const SIZE_W: f32 = 90.0;
/// Length and Items column width, in points.
const DETAIL_W: f32 = 80.0;
/// The column menu's width, in points.
const MENU_W: f32 = 176.0;
/// One column menu row's height, in points.
const MENU_ROW_H: f32 = 28.0;
/// Below this list width Created hides.
const CREATED_MIN: f32 = 760.0;
/// Below this list width Ext hides too.
const EXT_MIN: f32 = 560.0;
/// Below this list width Length and Items hide first, before Created.
const DETAIL_MIN: f32 = 900.0;

/// The height of a list row: with a preview, or with the small type icon.
fn row_height(s: &State) -> f32 {
    if s.list_thumbs {
        ROW_THUMBS_H
    } else {
        ROW_PLAIN_H
    }
}

fn is_shown(s: &State, column: Column) -> bool {
    s.columns.contains(&column)
}

/// The columns a list of `width` points draws, in their fixed left-to-right order.
fn shown_columns(s: &State, width: f32) -> Vec<Column> {
    let mut out = vec![Column::Name];
    if is_shown(s, Column::Ext) && width >= EXT_MIN {
        out.push(Column::Ext);
    }
    if is_shown(s, Column::Modified) {
        out.push(Column::Modified);
    }
    if is_shown(s, Column::Created) && width >= CREATED_MIN {
        out.push(Column::Created);
    }
    if is_shown(s, Column::Size) {
        out.push(Column::Size);
    }
    if width >= DETAIL_MIN {
        if is_shown(s, Column::Length) {
            out.push(Column::Length);
        }
        if is_shown(s, Column::Items) {
            out.push(Column::Items);
        }
    }
    out
}

/// The width a column takes, or 0 for Name, which takes the spare width.
fn column_width(column: Column) -> f32 {
    match column {
        Column::Name => 0.0,
        Column::Ext => EXT_W,
        Column::Modified | Column::Created => DATE_W,
        Column::Size => SIZE_W,
        Column::Length | Column::Items => DETAIL_W,
    }
}

fn column_title(column: Column) -> &'static str {
    match column {
        Column::Name => "Name",
        Column::Ext => "Ext",
        Column::Modified => "Modified",
        Column::Created => "Created",
        Column::Size => "Size",
        Column::Length => "Length",
        Column::Items => "Items",
    }
}

fn column_key(column: Column) -> &'static str {
    match column {
        Column::Name => "col-name",
        Column::Ext => "col-ext",
        Column::Modified => "col-modified",
        Column::Created => "col-created",
        Column::Size => "col-size",
        Column::Length => "col-length",
        Column::Items => "col-items",
    }
}

fn column_sort_key(column: Column) -> SortKey {
    match column {
        Column::Name => SortKey::Name,
        Column::Ext => SortKey::Ext,
        Column::Modified => SortKey::Modified,
        Column::Created => SortKey::Created,
        Column::Size => SortKey::Size,
        Column::Length | Column::Items => SortKey::Name,
    }
}

/// Numbers sit at the right of their column, in the header as in the rows.
fn column_align(column: Column) -> Align {
    match column {
        Column::Size | Column::Length | Column::Items => Align::End,
        _ => Align::Start,
    }
}

/// Length and Items do not sort: their values would need every file in the folder read first.
fn sorts(column: Column) -> bool {
    !matches!(column, Column::Length | Column::Items)
}

/// The Name cell's width: the list width less every fixed column it shows.
fn name_width(s: &State, width: f32) -> f32 {
    let fixed: f32 = shown_columns(s, width).into_iter().map(column_width).sum();
    (width - fixed).max(40.0)
}

/// Keeps `State::cols` at one in the list, so `Action::Row` moves one row.
fn on_list_layout(s: &mut State, rect: [f32; 4], _tx: &mut Tx) {
    let [_, _, w, _] = rect;
    if w > 0.0 && (s.grid_w - w).abs() > 0.5 {
        s.grid_w = w;
    }
    if s.cols != 1 {
        s.cols = 1;
    }
}

/// Stores the rows on screen, asking the loader only when they changed.
fn on_visible_rows(s: &mut State, rows: VisibleRows) -> bool {
    grid::on_visible_rows(s, rows)
}

/// The sort a header press applies, as `sort_button` does: the key's default, or its flip when
/// that key is already active.
fn header_sort(column: Column, current: Sort) -> Option<Sort> {
    if !sorts(column) {
        return None;
    }
    let key = column_sort_key(column);
    Some(if crate::types::key(current) == key {
        flipped(current)
    } else {
        default_for(key)
    })
}

/// One header cell that sorts: same active marker and caption rule as `sort_button`.
fn sort_header(s: &State, column: Column, width: f32) -> El {
    let key = column_sort_key(column);
    let active = crate::types::key(s.sort) == key;
    let title = column_title(column);
    let caption = if active {
        format!("{}{}", title, if descending(s.sort) { "▾" } else { "▴" })
    } else {
        title.to_string()
    };
    row()
        .w(width)
        .key(column_key(column))
        .role("button")
        .label(format!("Sort by {}", title.to_lowercase()))
        .focusable(true)
        .focus_ring(2.0, 1.0, theme::accent())
        .h_full()
        .px(8.0)
        .center_y()
        .radius(theme::RADIUS)
        .press_scale(0.97)
        .hover_fill(theme::raised())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if let Some(next) = header_sort(column, s.sort) {
                s.apply(Action::SetSort(next), tx);
            }
        })
        .child(
            text(caption)
                .font(type_::LABEL)
                .color(if active {
                    theme::accent()
                } else {
                    theme::muted()
                })
                .grow(1.0)
                .align(column_align(column))
                .truncate_middle(),
        )
}

/// A header cell that does not sort: muted and inert, but right-clickable through the bar.
fn plain_header(column: Column) -> El {
    row()
        .key(column_key(column))
        .h_full()
        .w(column_width(column))
        .px(8.0)
        .center_y()
        .child(
            text(column_title(column))
                .font(type_::LABEL)
                .color(theme::muted())
                .grow(1.0)
                .align(column_align(column))
                .truncate_middle(),
        )
}

/// The fixed header over the rows: every shown column, and a menu on a right-click.
fn header(s: &State, width: f32) -> El {
    let mut cells = row().key("list-header-cells").w_full().h_full();
    for column in shown_columns(s, width) {
        cells = if sorts(column) {
            let cell_w = match column {
                Column::Name => name_width(s, width),
                _ => column_width(column),
            };
            cells.child(sort_header(s, column, cell_w))
        } else {
            cells.child(plain_header(column))
        };
    }
    row()
        .key("list-header")
        .w_full()
        .h(HEADER_H)
        .px(select::MARGIN)
        .fill(theme::surface())
        .border_sides([0.0, 0.0, 1.0, 0.0], theme::border())
        .child(cells)
        .on_secondary_press(|s: &mut State, press: rune::PointerPress, tx: &mut Tx| {
            s.apply(Action::OpenColumnMenu([press.x, press.y]), tx)
        })
}

/// "MD", "FILE": the large extension text a plain Other file shows, else a small kind glyph.
fn kind_icon(kind: Kind, name: &str, side: f32) -> El {
    let cell = el().size(side, side).center();
    match kind {
        Kind::Other => cell.child(
            text(tile::ext_label(name))
                .font(type_::LABEL)
                .color(theme::muted())
                .truncate_middle(),
        ),
        Kind::Folder => cell.child(
            el().size(side * 0.75, side * 0.5).shape(
                rune::Shape::new().fill(
                    [
                        [0.0, 2.0],
                        [0.0, 12.0],
                        [16.0, 12.0],
                        [16.0, 4.0],
                        [8.0, 4.0],
                        [6.0, 2.0],
                    ]
                    .map(|[x, y]| [x * side * 0.75 / 16.0, y * side * 0.5 / 12.0]),
                    theme::muted(),
                ),
            ),
        ),
        Kind::Video => cell.child(
            el().size(side * 0.5, side * 0.5).shape(
                rune::Shape::new().fill(
                    [[0.0, 0.0], [0.0, 16.0], [12.0, 8.0]]
                        .map(|[x, y]| [x * side * 0.5 / 12.0, y * side * 0.5 / 16.0]),
                    theme::muted(),
                ),
            ),
        ),
        Kind::Image => cell.child(
            el().size(side * 0.75, side * 0.6).shape(
                rune::Shape::new().fill(
                    [
                        [0.0, 12.0],
                        [5.0, 5.0],
                        [9.0, 9.0],
                        [12.0, 6.0],
                        [16.0, 12.0],
                    ]
                    .map(|[x, y]| [x * side * 0.75 / 16.0, y * side * 0.6 / 12.0]),
                    theme::muted(),
                ),
            ),
        ),
    }
}

/// A row's preview: the exact Tier::Normal slot, else the best ready one, else a type icon.
/// With thumbnails off nothing asks for or draws preview work.
fn row_art(s: &State, entry: &Entry, side: f32) -> El {
    if s.list_thumbs
        && let Some(slot) = tile::best_slot(&s.slots, &entry.path, Want::Thumb(Tier::Normal))
        && let crate::types::Slot::Ready(pixels) = slot
    {
        return el()
            .key(format!("row-preview-{}", entry.path.to_string_lossy()))
            .size(side, side)
            .radius(2.0)
            .pixels_fit(pixels, SurfaceFit::Fit);
    }
    kind_icon(entry.kind, &entry.name, side)
}

fn date_text(seconds: i64) -> String {
    crate::listing::date_label(seconds)
}

/// The value a Length or Items cell shows, or "–" while it loads or cannot be read.
fn detail_text(s: &State, entry: &Entry, column: Column) -> String {
    match column {
        Column::Length => match s.details.get(&entry.path) {
            Some(Detail::Length(Some(seconds))) => details::length_label(*seconds),
            _ => "–".to_string(),
        },
        Column::Items => match s.details.get(&entry.path) {
            Some(Detail::Items(Some(count))) => count.to_string(),
            _ => "–".to_string(),
        },
        _ => String::new(),
    }
}

/// The text one row shows in `column`.
fn cell_text(s: &State, entry: &Entry, column: Column) -> String {
    match column {
        Column::Name => entry.name.to_string(),
        Column::Ext => crate::listing::ext_text(entry),
        Column::Modified => date_text(entry.mtime),
        Column::Created => entry
            .created
            .map(date_text)
            .unwrap_or_else(|| "–".to_string()),
        Column::Size => {
            if entry.kind == Kind::Folder {
                String::new()
            } else {
                statusbar::human_size(entry.size)
            }
        }
        Column::Length | Column::Items => detail_text(s, entry, column),
    }
}

/// A fixed-width row cell. Size, Length and Items are right aligned.
fn value_cell(s: &State, entry: &Entry, column: Column) -> El {
    let width = column_width(column);
    row().w(width).h_full().px(8.0).center_y().child(
        text(cell_text(s, entry, column))
            .font(type_::LABEL)
            .color(if column == Column::Items || column == Column::Length {
                theme::muted()
            } else {
                theme::text()
            })
            .grow(1.0)
            .align(column_align(column))
            .truncate_middle(),
    )
}

/// One row: the tile's press and menu behaviour on the Name cell, the type columns beside it,
/// and the full-row mark and selection highlight. Its key is the entry's path, so both clicks
/// and `Tx::scroll_into_view` reach it.
fn list_row(s: &State, i: usize, width: f32, height: f32) -> El {
    let entry = &s.entries[i];
    let label = entry.name.to_string();
    let key = entry.path.to_string_lossy().into_owned();
    let marked = s.marked.contains(&entry.path);
    let selected = i == s.selected;
    let mut outer = row().w(width).h(height).hover_group();
    if selected {
        outer = outer.fill(theme::accent().alpha(0.16));
    } else if marked {
        outer = outer.fill(theme::raised());
    }

    // The checkbox has its own room, so it never covers the picture.
    let check_w = if s.multi() { 24.0 } else { 0.0 };
    let art = row_height(s) - if s.list_thumbs { 8.0 } else { 6.0 };
    let mut name = row()
        .key(&key)
        .max_w(name_width(s, width) - check_w)
        .h_full()
        .min_w(0.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .role("button")
        .label(label.clone())
        .focusable(true)
        .focus_ring(2.0, 1.0, theme::accent())
        .child(row_art(s, entry, art));
    name = name.child(
        row().min_w(0.0).h_full().center_y().child(
            text(label)
                .font(type_::LABEL)
                .color(theme::text())
                .truncate_middle(),
        ),
    );
    name = grid::tile_events(name, i);
    // Only the icon and the name are the file. The blank rest of the cell starts a drag box.
    let mut slot = row().w(check_w).h_full().center_y();
    if let Some(check) = select::checkbox(s, i) {
        slot = slot.child(check);
    }
    let cell = row()
        .w(name_width(s, width))
        .h_full()
        .min_w(0.0)
        .child(slot)
        .child(name);
    outer = outer.child(cell);

    for column in shown_columns(s, width) {
        if column != Column::Name {
            outer = outer.child(value_cell(s, entry, column));
        }
    }

    // Presses beside the Name cell belong to the surface `select::wrap` makes: a handler here
    // would keep a drag box from starting.
    outer
}

/// The scrolling virtual list, one row per entry.
fn rows(s: &State, width: f32) -> El {
    let height = row_height(s);
    let scroll = col()
        .key("list-scroll")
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
                .key("list-empty")
                .w_full()
                .h_full()
                .center()
                .child(text("Empty folder").font(type_::BODY).color(theme::muted())),
        );
    }
    let list = col()
        .key("list")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .on_layout_tx(on_list_layout)
        .virtual_rows(
            s.entries.len(),
            height,
            |s: &State, i| Cow::Owned(s.entries[i].path.to_string_lossy().into_owned()),
            move |s: &State, i| list_row(s, i, width, height),
        )
        .virtual_overscan(1.5, 0.25)
        .on_visible_rows_detail(on_visible_rows);
    let geo = crate::marquee::Geo {
        cols: 1,
        size: [width, height],
        gap: 0.0,
        rows: true,
    };
    scroll.child(select::wrap(s, list, geo))
}

/// The header and the scrolling rows. `grid_w` is the width the entries get.
pub fn view(s: &State, grid_w: f32) -> El {
    let width = grid_w.max(1.0);
    col()
        .key("list-view")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .child(header(s, width))
        .child(rows(s, width))
}

/// A column menu row's key.
fn menu_key(column: Column) -> &'static str {
    match column {
        Column::Name => "menu-name",
        Column::Ext => "menu-ext",
        Column::Modified => "menu-modified",
        Column::Created => "menu-created",
        Column::Size => "menu-size",
        Column::Length => "menu-length",
        Column::Items => "menu-items",
    }
}

/// One menu row: a tick when the column is on, and a press that toggles and saves it.
fn menu_row(s: &State, column: Column) -> El {
    let tick = if s.columns.contains(&column) {
        "✓"
    } else {
        " "
    };
    row()
        .key(menu_key(column))
        .role("button")
        .label(format!("Show or hide {}", column_title(column)))
        .focusable(true)
        .focus_ring(2.0, 1.0, theme::accent())
        .w_full()
        .h(MENU_ROW_H)
        .px(10.0)
        .center_y()
        .hover_fill(theme::border())
        .on_press(move |s: &mut State, tx: &mut Tx| s.apply(Action::ToggleColumn(column), tx))
        .child(
            text(format!("{tick} {}", column_title(column)))
                .font(type_::LABEL)
                .color(theme::text())
                .truncate_middle(),
        )
}

/// The menu a right-click on the header opens, at `State::col_menu`. Name has no row:
/// it is always shown.
pub fn column_menu(s: &State) -> Option<El> {
    if s.layout != Layout::List {
        return None;
    }
    let [x, y] = s.col_menu?;
    let choices = [
        Column::Ext,
        Column::Modified,
        Column::Created,
        Column::Size,
        Column::Length,
        Column::Items,
    ];
    let height = MENU_ROW_H * choices.len() as f32 + 8.0;
    let last_x = (s.win[0] - MENU_W - 8.0).max(8.0);
    let last_y = (s.win[1] - height - 8.0).max(8.0);
    let mut sheet = col()
        .key("col-menu")
        .absolute(x.clamp(8.0, last_x), y.clamp(8.0, last_y))
        .w(MENU_W)
        .py(4.0)
        .radius(theme::RADIUS)
        .fill(theme::raised())
        .border(1.0, theme::border())
        .shadow(4.0, 12.0, theme::viewer_bg());
    for column in choices {
        sheet = sheet.child(menu_row(s, column));
    }
    Some(sheet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listing::DEFAULT_COLUMNS;
    use crate::types::Entry;
    use rune::{Env, Runtime};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("fondly-list-{name}-{}", std::process::id()))
    }

    fn file(dir: &Path, name: &str, kind: Kind) -> Entry {
        Entry {
            path: Arc::from(dir.join(name)),
            name: Arc::from(name),
            kind,
            mtime: 1_700_000_000,
            taken: 1_700_000_000,
            size: 1,
            created: Some(1_700_000_000),
        }
    }

    fn media_state(name: &str) -> (PathBuf, State) {
        let dir = temp_dir(name);
        let _ = fs::create_dir_all(&dir);
        for file in ["a.jpg", "b.png", "c.gif"] {
            fs::write(dir.join(file), [0u8; 1]).expect("write a media file");
        }
        let mut s = State::new(dir.clone());
        let mut tx = Tx::default();
        s.apply(Action::Go(dir.clone()), &mut tx);
        s.layout = Layout::List;
        s.sidebar = false;
        (dir, s)
    }

    fn mounted(rt: &Runtime<State>, key: &str) -> bool {
        rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
    }

    fn key_order(rt: &Runtime<State>) -> Vec<String> {
        rt.elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|k| k.starts_with("col-"))
            .collect()
    }

    #[test]
    fn header_click_sorts_then_flips() {
        let (_dir, mut s) = media_state("header-sort");
        s.sort = Sort::NameAsc;
        let mut rt = Runtime::new(s, grid::view, (1_100.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.sort, Sort::NameAsc);
        rt.click("col-modified");
        assert_eq!(
            rt.state.sort,
            Sort::ModifiedDesc,
            "first press takes the column's default"
        );
        rt.click("col-modified");
        assert_eq!(
            rt.state.sort,
            Sort::ModifiedAsc,
            "second press flips the active column"
        );
    }

    #[test]
    fn header_menu_turns_length_on() {
        let (_dir, mut s) = media_state("header-menu");
        s.columns = DEFAULT_COLUMNS.to_vec();
        let mut rt = Runtime::new(s, grid::view, (1_100.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let (x, y) = rt.find("col-modified").expect("the Modified header");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(0.0);
        assert!(rt.state.col_menu.is_some(), "the header menu did not open");
        rt.click("menu-length");
        assert!(
            rt.state.columns.contains(&Column::Length),
            "the menu did not turn Length on"
        );
        assert!(mounted(&rt, "col-length"), "the Length header is not drawn");
    }

    #[test]
    fn headers_line_up_with_their_columns() {
        let (dir, mut s) = media_state("align");
        s.columns.extend([Column::Length, Column::Items]);
        let width = 1000.0;
        let mut rt = Runtime::new(
            s,
            |s: &State, _: &mut rune::Cx<State>| {
                // Beside a sidebar, as the window draws it.
                row()
                    .w_full()
                    .h_full()
                    .child(el().w(200.0).h_full())
                    .child(view(s, 1000.0))
            },
            (200.0 + width + 2.0 * select::MARGIN, 400.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (list, _) = rt.presented("list-view").expect("the list");
        assert!((list[0] - 200.0).abs() < 1.0, "the list starts at {}", list[0]);
        assert!(
            (list[2] - width - 2.0 * select::MARGIN).abs() < 1.0,
            "the list is {} wide, past the window's edge",
            list[2]
        );
        let mut x = 200.0 + select::MARGIN;
        for column in shown_columns(&rt.state, width) {
            let (rect, _) = rt.presented(column_key(column)).expect("a header");
            assert!((rect[0] - x).abs() < 1.0, "{column:?} at {} not {x}", rect[0]);
            x += if column == Column::Name {
                name_width(&rt.state, width)
            } else {
                column_width(column)
            };
        }
        assert!((x - 200.0 - select::MARGIN - width).abs() < 1.0, "the last one ends the row");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn length_header_does_not_sort() {
        let (_dir, mut s) = media_state("length-header");
        s.columns = DEFAULT_COLUMNS.to_vec();
        s.columns.push(Column::Length);
        let before = s.sort;
        let mut rt = Runtime::new(s, grid::view, (1_100.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        rt.click("col-length");
        assert_eq!(rt.state.sort, before, "Length must not sort");
    }

    #[test]
    fn default_columns_in_order() {
        let (_dir, s) = media_state("default-columns");
        assert_eq!(
            shown_columns(&s, 1_100.0),
            DEFAULT_COLUMNS.to_vec(),
            "the default list columns are Name, Ext, Modified, Created, Size"
        );
        let mut rt = Runtime::new(s, grid::view, (1_100.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            key_order(&rt),
            vec![
                "col-name".to_string(),
                "col-ext".to_string(),
                "col-modified".to_string(),
                "col-created".to_string(),
                "col-size".to_string(),
            ],
            "headers are drawn in that order"
        );
        assert_eq!(rt.state.cols, 1, "the list lays one entry per row");
    }

    #[test]
    fn narrow_lists_hide_created_then_ext() {
        let (_dir, s) = media_state("narrow");
        let wide = shown_columns(&s, 1_100.0);
        assert!(wide.contains(&Column::Created));
        assert!(wide.contains(&Column::Ext));
        let middle = shown_columns(&s, 700.0);
        assert!(
            !middle.contains(&Column::Created),
            "Created hides under 760 pt"
        );
        assert!(middle.contains(&Column::Ext), "Ext survives 700 pt");
        let narrow = shown_columns(&s, 500.0);
        assert!(!narrow.contains(&Column::Ext), "Ext hides under 560 pt");
        assert_eq!(narrow, vec![Column::Name, Column::Modified, Column::Size]);
    }

    #[test]
    fn thumbs_off_asks_for_no_previews() {
        let (_dir, mut s) = media_state("thumbs-off");
        let visible = s.entries[0].path.clone();
        let want = Want::Thumb(Tier::Normal);
        s.slots.insert(
            (visible.clone(), want),
            crate::types::Slot::Ready(rune::Pixels::from_rgba(2, 2, vec![0; 16])),
        );
        let preview_key = format!("row-preview-{}", visible.to_string_lossy());
        let mut rt = Runtime::new(s, grid::view, (1_000.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert!(
            mounted(&rt, &preview_key),
            "a ready Tier::Normal slot is drawn with thumbnails on"
        );

        rt.update(|s, tx| {
            s.list_thumbs = false;
            tx.instant();
        });
        rt.frame(0.0);
        assert!(
            !mounted(&rt, &preview_key),
            "thumbnails off draw no preview and ask for no preview work"
        );
        let any_preview = rt.elements().iter().any(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("row-preview-"))
        });
        assert!(!any_preview, "no row preview is mounted");
        assert_eq!(row_height(&rt.state), ROW_PLAIN_H, "plain rows are shorter");
    }

    #[test]
    fn switching_view_keeps_the_selection() {
        let (_dir, mut s) = media_state("switch-view");
        s.selected = 1;
        let selected = s.entries[1].path.clone();
        let mut tx = Tx::default();
        s.apply(Action::SetLayout(Layout::List), &mut tx);
        assert_eq!(s.layout, Layout::List);
        assert_eq!(s.selected, 1, "switching to the list kept the selection");
        assert_eq!(s.entries[s.selected].path, selected);
        s.apply(Action::SetLayout(Layout::Grid), &mut tx);
        assert_eq!(s.layout, Layout::Grid);
        assert_eq!(s.selected, 1, "switching back kept the selection");
        assert_eq!(s.entries[s.selected].path, selected);
    }

    #[test]
    fn five_thousand_rows_mount_fewer_than_300() {
        let dir = temp_dir("many-rows");
        let mut s = State::new(dir.clone());
        s.entries = (0..5_000)
            .map(|i| file(&dir, &format!("f{i:05}.jpg"), Kind::Image))
            .collect();
        s.layout = Layout::List;
        s.sidebar = false;
        let keys: std::collections::HashSet<String> = s
            .entries
            .iter()
            .map(|e| e.path.to_string_lossy().into_owned())
            .collect();
        let mut rt = Runtime::new(s, grid::view, (1_100.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let mounted = rt
            .elements()
            .iter()
            .filter(|e| e.key.as_ref().is_some_and(|k| keys.contains(k)))
            .count();
        assert!(mounted > 0, "no rows mounted");
        assert!(mounted < 300, "mounted {mounted} rows");
    }

    #[test]
    fn drag_right_of_the_name_marks_rows() {
        let dir = temp_dir("drag-rows");
        let mut s = State::new(dir.clone());
        s.entries = (0..6)
            .map(|i| file(&dir, &format!("f{i}.jpg"), Kind::Image))
            .collect();
        s.layout = Layout::List;
        s.sidebar = false;
        let mut rt = Runtime::new(s, grid::view, (1_000.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        let key = rt.state.entries[0].path.to_string_lossy().into_owned();
        let info = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&key) && e.role == "button")
            .expect("the first row is mounted");
        let x = info.rect[0] + info.rect[2] + 20.0;
        let y = info.rect[1] + info.rect[3] * 0.5;
        rt.pointer_down(x, y);
        rt.pointer_move(x, y + ROW_THUMBS_H);
        rt.pointer_move(x, y + ROW_THUMBS_H * 2.0);
        rt.pointer_up(x, y + ROW_THUMBS_H * 2.0);
        rt.frame(0.0);
        assert!(
            !rt.state.marked.is_empty(),
            "a drag right of the Name cell marked no rows"
        );
    }

    #[test]
    fn double_click_a_row_opens_it() {
        let dir = temp_dir("double-click");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("album")).expect("create the folder");
        fs::write(dir.join("a.jpg"), [0u8; 1]).expect("write a photo");
        let mut s = State::new(dir.clone());
        s.layout = Layout::List;
        s.sidebar = false;
        let mut tx = Tx::default();
        s.apply(Action::Go(dir.clone()), &mut tx);
        let album = s
            .entries
            .iter()
            .find(|e| e.kind == Kind::Folder)
            .expect("the album row")
            .path
            .to_string_lossy()
            .into_owned();
        let mut rt = Runtime::new(s, grid::view, (1_000.0, 700.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        rt.click(&album);
        rt.click(&album);
        assert_eq!(
            rt.state.dir,
            dir.join("album"),
            "a double-click on a row did not enter its folder"
        );
        assert_eq!(rt.state.screen, crate::types::Screen::Grid);
    }

    #[test]
    fn down_moves_one_row() {
        let dir = temp_dir("down-one");
        let mut s = State::new(dir.clone());
        s.entries = (0..5)
            .map(|i| file(&dir, &format!("f{i}.jpg"), Kind::Image))
            .collect();
        s.layout = Layout::List;
        s.selected = 1;
        let mut tx = Tx::default();
        s.apply(Action::Row(1), &mut tx);
        assert_eq!(s.selected, 2, "Down in the list moves exactly one row");
    }
}
