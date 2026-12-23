//! The order of a folder's entries. Card `list-core`.
use crate::listing::ext_text;
use crate::types::{Entry, Kind, Sort};
use std::cmp::Ordering;
use std::path::Path;

/// Orders folders, which always come before files.
pub fn sort_folders(folders: &mut [Entry], sort: Sort) {
    match sort {
        // NameDesc reverses the name order, the only sort that reverses folders.
        Sort::NameDesc => folders.sort_by(|a, b| {
            natural_cmp(name_of(&b.path), name_of(&a.path)).then_with(|| a.path.cmp(&b.path))
        }),
        Sort::ModifiedDesc => folders.sort_by(|a, b| {
            b.mtime
                .cmp(&a.mtime)
                .then_with(|| natural_cmp(name_of(&a.path), name_of(&b.path)))
                .then_with(|| a.path.cmp(&b.path))
        }),
        Sort::ModifiedAsc => folders.sort_by(|a, b| {
            a.mtime
                .cmp(&b.mtime)
                .then_with(|| natural_cmp(name_of(&a.path), name_of(&b.path)))
                .then_with(|| a.path.cmp(&b.path))
        }),
        Sort::CreatedDesc | Sort::CreatedAsc => {
            let desc = sort == Sort::CreatedDesc;
            folders.sort_by(|a, b| {
                created_cmp(a.created, b.created, desc)
                    .then_with(|| natural_cmp(name_of(&a.path), name_of(&b.path)))
                    .then_with(|| a.path.cmp(&b.path))
            })
        }
        // Every other sort keeps the folders in name order, still first.
        _ => folders.sort_by(|a, b| {
            natural_cmp(name_of(&a.path), name_of(&b.path)).then_with(|| a.path.cmp(&b.path))
        }),
    }
}

/// Orders the files of one folder.
pub fn sort_files(entries: &mut [Entry], sort: Sort) {
    match sort {
        Sort::NameAsc => {
            entries.sort_by(|a, b| natural_cmp(&a.name, &b.name).then_with(|| a.path.cmp(&b.path)))
        }
        Sort::NameDesc => {
            entries.sort_by(|a, b| natural_cmp(&b.name, &a.name).then_with(|| a.path.cmp(&b.path)))
        }
        // DateDesc: newest taken first, then by name. DateAsc is the other way.
        Sort::DateDesc => entries.sort_by(|a, b| {
            b.taken
                .cmp(&a.taken)
                .then_with(|| natural_cmp(&a.name, &b.name))
                .then_with(|| a.path.cmp(&b.path))
        }),
        Sort::DateAsc => entries.sort_by(|a, b| {
            a.taken
                .cmp(&b.taken)
                .then_with(|| natural_cmp(&a.name, &b.name))
                .then_with(|| a.path.cmp(&b.path))
        }),
        Sort::SizeDesc => entries.sort_by(|a, b| {
            b.size
                .cmp(&a.size)
                .then_with(|| natural_cmp(&a.name, &b.name))
                .then_with(|| a.path.cmp(&b.path))
        }),
        Sort::SizeAsc => entries.sort_by(|a, b| {
            a.size
                .cmp(&b.size)
                .then_with(|| natural_cmp(&a.name, &b.name))
                .then_with(|| a.path.cmp(&b.path))
        }),
        // TypeAsc: images before videos, then the lowercase extension, then the name.
        Sort::TypeAsc => entries.sort_by(|a, b| {
            kind_rank(a.kind)
                .cmp(&kind_rank(b.kind))
                .then_with(|| ext_of(&a.name).cmp(&ext_of(&b.name)))
                .then_with(|| natural_cmp(&a.name, &b.name))
                .then_with(|| a.path.cmp(&b.path))
        }),
        // TypeDesc reverses kind and extension, and keeps the name ascending.
        Sort::TypeDesc => entries.sort_by(|a, b| {
            kind_rank(b.kind)
                .cmp(&kind_rank(a.kind))
                .then_with(|| ext_of(&b.name).cmp(&ext_of(&a.name)))
                .then_with(|| natural_cmp(&a.name, &b.name))
                .then_with(|| a.path.cmp(&b.path))
        }),
        // The list's date columns read the file's own dates, never the name's.
        Sort::ModifiedDesc => entries.sort_by(|a, b| {
            b.mtime
                .cmp(&a.mtime)
                .then_with(|| natural_cmp(&a.name, &b.name))
                .then_with(|| a.path.cmp(&b.path))
        }),
        Sort::ModifiedAsc => entries.sort_by(|a, b| {
            a.mtime
                .cmp(&b.mtime)
                .then_with(|| natural_cmp(&a.name, &b.name))
                .then_with(|| a.path.cmp(&b.path))
        }),
        Sort::CreatedDesc | Sort::CreatedAsc => {
            let desc = sort == Sort::CreatedDesc;
            entries.sort_by(|a, b| {
                created_cmp(a.created, b.created, desc)
                    .then_with(|| natural_cmp(&a.name, &b.name))
                    .then_with(|| a.path.cmp(&b.path))
            })
        }
        // The Ext column is A to Z by extension alone, not photos first.
        Sort::ExtAsc => entries.sort_by(|a, b| {
            ext_cmp(&ext_text(a), &ext_text(b), false)
                .then_with(|| natural_cmp(&a.name, &b.name))
                .then_with(|| a.path.cmp(&b.path))
        }),
        Sort::ExtDesc => entries.sort_by(|a, b| {
            ext_cmp(&ext_text(a), &ext_text(b), true)
                .then_with(|| natural_cmp(&a.name, &b.name))
                .then_with(|| a.path.cmp(&b.path))
        }),
    }
}

fn name_of(path: &Path) -> &str {
    path.file_name().and_then(|n| n.to_str()).unwrap_or("")
}

/// Images before videos, so a Type sort starts with the photos. Folders never reach it.
fn kind_rank(kind: Kind) -> u8 {
    match kind {
        Kind::Image => 0,
        Kind::Video => 1,
        Kind::Other => 2,
        Kind::Folder => 3,
    }
}

/// The lowercase extension a Type sort compares, without the dot.
fn ext_of(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Newest or oldest first, and a date the file system does not record comes last both ways.
fn created_cmp(a: Option<i64>, b: Option<i64>, desc: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) if desc => b.cmp(&a),
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// A to Z or Z to A by extension, and a name without one comes last both ways.
fn ext_cmp(a: &str, b: &str, desc: bool) -> Ordering {
    match (a.is_empty(), b.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) if desc => b.cmp(a),
        (false, false) => a.cmp(b),
    }
}

/// Compare digit runs as numbers, so `2.jpg` sorts before `10.jpg`.
pub(crate) fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    loop {
        match (i < a.len(), j < b.len()) {
            (false, false) => return Ordering::Equal,
            (false, true) => return Ordering::Less,
            (true, false) => return Ordering::Greater,
            (true, true) => {}
        }
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (ae, be) = (digit_end(a, i), digit_end(b, j));
            let (an, bn) = (trim_zeros(&a[i..ae]), trim_zeros(&b[j..be]));
            let ord = an.len().cmp(&bn.len()).then_with(|| an.cmp(bn));
            if ord != Ordering::Equal {
                return ord;
            }
            i = ae;
            j = be;
        } else {
            let (ae, be) = (chunk_end(a, i), chunk_end(b, j));
            let ord = a[i..ae].cmp(&b[j..be]);
            if ord != Ordering::Equal {
                return ord;
            }
            i = ae;
            j = be;
        }
    }
}

fn digit_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    i
}

fn chunk_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && !b[i].is_ascii_digit() {
        i += 1;
    }
    i
}

fn trim_zeros(digits: &[u8]) -> &[u8] {
    let mut i = 0;
    while i + 1 < digits.len() && digits[i] == b'0' {
        i += 1;
    }
    &digits[i..]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn entry(name: &str, kind: Kind, mtime: i64, taken: i64, created: Option<i64>) -> Entry {
        Entry {
            path: Arc::from(PathBuf::from(name)),
            name: Arc::from(name),
            kind,
            mtime,
            taken,
            size: 1,
            created,
        }
    }

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| &*e.name).collect()
    }

    #[test]
    fn modified_sort_ignores_the_name_date() {
        // The first name says 2023 but its file is newer; the second name says 2024.
        let newer_file = "a_20230101_000000.jpg";
        let older_file = "b_20240101_000000.jpg";
        let mut files = vec![
            entry(newer_file, Kind::Image, 1_760_000_000, 1_672_531_200, None),
            entry(older_file, Kind::Image, 1_600_000_000, 1_704_067_200, None),
        ];
        sort_files(&mut files, Sort::ModifiedDesc);
        assert_eq!(names(&files), [newer_file, older_file], "newest mtime first");
        sort_files(&mut files, Sort::ModifiedAsc);
        assert_eq!(names(&files), [older_file, newer_file], "oldest mtime first");
        // The Date sort keeps its old habit: the date in the name wins.
        sort_files(&mut files, Sort::DateDesc);
        assert_eq!(names(&files), [older_file, newer_file], "DateDesc reads the name");
    }

    #[test]
    fn ext_sort_ignores_the_media_kind() {
        let mut files = vec![
            entry("a.avi", Kind::Video, 1, 1, None),
            entry("z.png", Kind::Image, 1, 1, None),
            entry("Makefile", Kind::Other, 1, 1, None),
        ];
        sort_files(&mut files, Sort::ExtAsc);
        assert_eq!(
            names(&files),
            ["a.avi", "z.png", "Makefile"],
            "A to Z by extension, no extension last"
        );
        sort_files(&mut files, Sort::ExtDesc);
        assert_eq!(
            names(&files),
            ["z.png", "a.avi", "Makefile"],
            "Z to A by extension, no extension last"
        );
        // TypeAsc puts the photo first instead, because it sorts by media kind.
        sort_files(&mut files, Sort::TypeAsc);
        assert_eq!(names(&files), ["z.png", "a.avi", "Makefile"]);
    }

    #[test]
    fn missing_created_dates_come_last() {
        let mut files = vec![
            entry("a.jpg", Kind::Image, 1, 1, Some(100)),
            entry("b.jpg", Kind::Image, 1, 1, None),
            entry("c.jpg", Kind::Image, 1, 1, Some(200)),
        ];
        sort_files(&mut files, Sort::CreatedDesc);
        assert_eq!(
            names(&files),
            ["c.jpg", "a.jpg", "b.jpg"],
            "newest first, unknown last"
        );
        sort_files(&mut files, Sort::CreatedAsc);
        assert_eq!(
            names(&files),
            ["a.jpg", "c.jpg", "b.jpg"],
            "oldest first, unknown last"
        );
    }

    #[test]
    fn folders_follow_name_and_modified_sorts() {
        let mut folders = vec![
            entry("10", Kind::Folder, 30, 30, Some(300)),
            entry("2", Kind::Folder, 10, 10, Some(100)),
            entry("apple", Kind::Folder, 20, 20, None),
        ];
        sort_folders(&mut folders, Sort::NameAsc);
        assert_eq!(names(&folders), ["2", "10", "apple"]);
        sort_folders(&mut folders, Sort::NameDesc);
        assert_eq!(names(&folders), ["apple", "10", "2"], "NameDesc reverses them");
        sort_folders(&mut folders, Sort::ModifiedDesc);
        assert_eq!(
            names(&folders),
            ["10", "apple", "2"],
            "the newest folder first"
        );
        sort_folders(&mut folders, Sort::ModifiedAsc);
        assert_eq!(
            names(&folders),
            ["2", "apple", "10"],
            "the oldest folder first"
        );
        sort_folders(&mut folders, Sort::CreatedDesc);
        assert_eq!(
            names(&folders),
            ["10", "2", "apple"],
            "the unknown created date last"
        );
        // Every other sort keeps the folders in name order, still first.
        for sort in [Sort::DateDesc, Sort::SizeDesc, Sort::TypeAsc, Sort::ExtAsc] {
            sort_folders(&mut folders, sort);
            assert_eq!(
                names(&folders),
                ["2", "10", "apple"],
                "{sort:?} keeps the name order"
            );
        }
    }
}
