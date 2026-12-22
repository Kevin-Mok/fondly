//! Subfolders and bookmarks. Card S5.
//!
//! The sidebar lists the folders inside the current one, then the user's bookmarks. A row is a
//! folder name that jumps straight there, and the whole list scrolls when it is long.
use crate::state::State;
use crate::types::Action;
use crate::ui::theme;
use rune::tok::type_;
use rune::{Cx, El, ScrollSpec, Tx, col, row, text};
use std::path::{Path, PathBuf};

/// The height of one folder row, in points.
const ROW_H: f32 = 28.0;

/// One clickable folder row. `key` is what a test or `Tx::scroll_into_view` can target.
fn folder_row(key: String, name: String, folder: PathBuf, current: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(format!("Go to {}", folder.display()))
        .focusable(true)
        .focus_ring(2.0, 1.0, theme::accent())
        .w_full()
        .h(ROW_H)
        .px(8.0)
        .center_y()
        .radius(theme::RADIUS)
        .press_scale(0.98)
        .hover_fill(theme::raised())
        .on_press(move |s: &mut State, tx: &mut Tx| s.apply(Action::Go(folder.clone()), tx))
        .child(
            text(name)
                .font(type_::LABEL)
                .color(if current {
                    theme::accent()
                } else {
                    theme::text()
                })
                .truncate_middle(),
        )
}

/// A small heading above a group of rows.
fn section(title: &'static str) -> El {
    row()
        .key(format!("sidebar-section-{title}"))
        .w_full()
        .h(22.0)
        .px(8.0)
        .center_y()
        .child(text(title).font(type_::LABEL).color(theme::muted()))
}

/// The folder name for a path, or its display form when it has none.
fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

pub fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let mut rows: Vec<El> = Vec::new();
    if !s.subdirs.is_empty() {
        rows.push(section("Folders"));
        for folder in &s.subdirs {
            rows.push(folder_row(
                folder.to_string_lossy().into_owned(),
                folder_name(folder),
                folder.clone(),
                *folder == s.dir,
            ));
        }
    }
    if !s.bookmarks.is_empty() {
        rows.push(section("Bookmarks"));
        for (name, folder) in &s.bookmarks {
            rows.push(folder_row(
                format!("bookmark-{}", folder.to_string_lossy()),
                name.clone(),
                folder.clone(),
                *folder == s.dir,
            ));
        }
    }
    if rows.is_empty() {
        rows.push(
            row()
                .key("sidebar-empty")
                .w_full()
                .h(ROW_H)
                .px(8.0)
                .center_y()
                .child(text("No folders").font(type_::LABEL).color(theme::muted())),
        );
    }
    col()
        .key("sidebar")
        .w(theme::SIDEBAR_W)
        .h_full()
        .min_h(0.0)
        .fill(theme::surface())
        .border_sides([0.0, 1.0, 0.0, 0.0], theme::border())
        .child(
            col()
                .key("sidebar-scroll")
                .w_full()
                .h_full()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    col()
                        .key("sidebar-list")
                        .w_full()
                        .py(6.0)
                        .px(4.0)
                        .gap(2.0)
                        .children(rows),
                ),
        )
}
