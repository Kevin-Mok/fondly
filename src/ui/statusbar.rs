//! The status bar under the grid: how many folders and files, and how large the selection is.
use crate::state::State;
use crate::types::{Entry, Kind};
use crate::ui::theme;
use rune::tok::type_;
use rune::{Cx, El, el, row, text};

/// "0 B", "45 KB", "1.2 GB": 1024 per step, one decimal from MB up, and none for B and KB.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while unit + 1 < UNITS.len() && value >= 1024.0 {
        value /= 1024.0;
        unit += 1;
    }
    // A KB that rounds up to 1024 is a megabyte.
    if unit == 1 && value.round() >= 1024.0 {
        value /= 1024.0;
        unit = 2;
    }
    match unit {
        0 => format!("{bytes} B"),
        1 => format!("{} {}", value.round() as u64, UNITS[unit]),
        _ => {
            let shown = format!("{value:.1}");
            let shown = shown.strip_suffix(".0").unwrap_or(&shown);
            format!("{shown} {}", UNITS[unit])
        }
    }
}

/// "92 folders · 134 files · 1.2 GB". A zero part is left out. Nothing gives "0 items".
pub fn summary(folders: usize, files: &[Entry]) -> String {
    let mut parts = Vec::new();
    if folders > 0 {
        parts.push(if folders == 1 {
            "1 folder".to_string()
        } else {
            format!("{folders} folders")
        });
    }
    if !files.is_empty() {
        let bytes = files.iter().fold(0u64, |sum, file| sum.saturating_add(file.size));
        parts.push(if files.len() == 1 {
            "1 file".to_string()
        } else {
            format!("{} files", files.len())
        });
        parts.push(human_size(bytes));
    }
    if parts.is_empty() {
        return "0 items".to_string();
    }
    parts.join(" · ")
}

/// "3 selected · 45 MB".
pub fn selection(count: usize, bytes: u64) -> String {
    format!("{count} selected · {}", human_size(bytes))
}

/// The files the right side speaks for: every marked file, and the selected file when it is not
/// one of them, with their sizes.
fn selected_files(s: &State) -> (usize, u64) {
    let mut count = 0;
    let mut bytes = 0u64;
    for entry in &s.entries {
        if entry.kind == Kind::Folder {
            continue;
        }
        let marked = s.marked.contains(&entry.path);
        let selected = s.entries.get(s.selected).is_some_and(|e| e.path == entry.path);
        if marked || selected {
            count += 1;
            bytes = bytes.saturating_add(entry.size);
        }
    }
    (count, bytes)
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let _ = cx;
    // Folder tiles lead the grid, so the rest of the entries are the files.
    let folders = s
        .entries
        .iter()
        .take_while(|entry| entry.kind == Kind::Folder)
        .count();
    let (count, bytes) = selected_files(s);
    let bar = row()
        .key("status-bar")
        .w_full()
        .h(theme::STATUS_BAR_H)
        .px(12.0)
        .center_y()
        .fill(theme::surface())
        .border_sides([1.0, 0.0, 0.0, 0.0], theme::border())
        .child(
            text(summary(folders, &s.entries[folders..]))
                .font(type_::LABEL)
                .color(theme::muted()),
        );
    if count == 0 {
        return bar;
    }
    bar.child(el().grow(1.0)).child(
        text(selection(count, bytes))
            .font(type_::LABEL)
            .color(theme::text()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("fondly-status-bar-{name}-{}", std::process::id()))
    }

    fn file(dir: &Path, index: usize, size: u64) -> Entry {
        let name = format!("f{index:03}.jpg");
        Entry {
            path: Arc::from(dir.join(&name)),
            name: Arc::from(name.as_str()),
            kind: Kind::Image,
            mtime: index as i64,
            taken: index as i64,
            size,
            created: None,
        }
    }

    #[test]
    fn status_bar_human_size() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1), "1 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1 KB");
        assert_eq!(human_size(45 * 1024), "45 KB");
        assert_eq!(human_size(45 * 1024 * 1024), "45 MB");
        assert_eq!(human_size(1_288_490_188), "1.2 GB");
    }

    #[test]
    fn status_bar_summary_lists_folders_files_and_size() {
        let dir = temp_dir("summary");
        let files: Vec<Entry> = (0..134).map(|i| file(&dir, i, 10_000_000)).collect();
        assert_eq!(summary(92, &files), "92 folders · 134 files · 1.2 GB");
    }

    #[test]
    fn status_bar_summary_leaves_out_zero_parts() {
        let dir = temp_dir("summary-zero");
        let none: Vec<Entry> = Vec::new();
        assert_eq!(summary(0, &none), "0 items");
        assert_eq!(summary(1, &none), "1 folder");
        assert_eq!(summary(7, &none), "7 folders");
        let one = [file(&dir, 0, 45 * 1024 * 1024)];
        assert_eq!(summary(0, &one), "1 file · 45 MB");
        assert_eq!(summary(1, &one), "1 folder · 1 file · 45 MB");
    }

    #[test]
    fn status_bar_selection_counts_each_file_once() {
        let dir = temp_dir("selection");
        let mut s = State::new(dir.clone());
        s.entries = vec![
            Entry {
                path: Arc::from(dir.join("album")),
                name: Arc::from("album"),
                kind: Kind::Folder,
                mtime: 0,
                taken: 0,
                size: 0,
                created: None,
            },
            file(&dir, 0, 1_000),
            file(&dir, 1, 2 * 1024 * 1024),
            file(&dir, 2, 3 * 1024 * 1024),
            file(&dir, 3, 4 * 1024 * 1024),
        ];
        s.marked = vec![s.entries[2].path.clone(), s.entries[3].path.clone()];
        s.selected = 4;
        assert_eq!(
            selected_files(&s),
            (3, 9 * 1024 * 1024),
            "two marked files and the selected unmarked one"
        );
        assert_eq!(
            selection(3, 9 * 1024 * 1024),
            "3 selected · 9 MB",
            "the right-side text"
        );

        s.selected = 3;
        assert_eq!(
            selected_files(&s),
            (2, 5 * 1024 * 1024),
            "a marked selected file is counted once"
        );

        s.selected = 0;
        assert_eq!(
            selected_files(&s),
            (2, 5 * 1024 * 1024),
            "a selected folder adds nothing"
        );
    }
}
