//! The order of a folder's entries. Card `list-core`.
use crate::types::{Entry, Kind, Sort};
use std::cmp::Ordering;
use std::path::Path;

/// Orders folders, which always come before files.
pub fn sort_folders(folders: &mut [Entry], sort: Sort) {
    let _ = sort;
    folders.sort_by(|a, b| {
        natural_cmp(name_of(&a.path), name_of(&b.path)).then_with(|| a.path.cmp(&b.path))
    });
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
        // Card `list-core` gives these their own order.
        Sort::ModifiedDesc | Sort::ModifiedAsc => {}
        Sort::CreatedDesc | Sort::CreatedAsc => {}
        Sort::ExtAsc | Sort::ExtDesc => {}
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
