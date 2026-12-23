//! What the list view shows, and the view choices that outlive a window. Card `list-core`.
use crate::types::{Entry, Kind, Sort};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Grid,
    List,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Column {
    Name,
    Ext,
    Modified,
    Created,
    Size,
    Length,
    Items,
}

/// The columns a list starts with, in the order every list draws them.
pub const DEFAULT_COLUMNS: [Column; 5] = [
    Column::Name,
    Column::Ext,
    Column::Modified,
    Column::Created,
    Column::Size,
];

#[derive(Clone, PartialEq, Debug)]
pub struct Prefs {
    pub layout: Layout,
    pub thumbs: bool,
    pub sort: Sort,
    pub columns: Vec<Column>,
}

/// The saved choices, or `default` for whatever is missing or not valid.
pub fn load_prefs(file: &Path, default: Prefs) -> Prefs {
    let Ok(text) = fs::read_to_string(file) else {
        return default;
    };
    let mut prefs = default.clone();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            return default;
        };
        match key {
            "layout" => match layout_from(value) {
                Some(layout) => prefs.layout = layout,
                None => return default,
            },
            "thumbs" => match thumbs_from(value) {
                Some(thumbs) => prefs.thumbs = thumbs,
                None => return default,
            },
            "sort" => match sort_from(value) {
                Some(sort) => prefs.sort = sort,
                None => return default,
            },
            "columns" => match columns_from(value) {
                Some(columns) => prefs.columns = columns,
                None => return default,
            },
            _ => return default,
        }
    }
    prefs
}

/// Writes `prefs` as four `key=value` lines, creating the folder when it is missing.
pub fn save_prefs(file: &Path, prefs: &Prefs) -> std::io::Result<()> {
    let columns: Vec<&str> = prefs.columns.iter().map(|c| column_name(*c)).collect();
    let body = format!(
        "layout={}\nthumbs={}\nsort={}\ncolumns={}\n",
        layout_name(prefs.layout),
        prefs.thumbs,
        sort_name(prefs.sort),
        columns.join(",")
    );
    if let Some(dir) = file.parent()
        && !dir.as_os_str().is_empty()
    {
        fs::create_dir_all(dir)?;
    }
    let mut name = file.as_os_str().to_os_string();
    name.push(".tmp");
    let tmp = PathBuf::from(name);
    fs::write(&tmp, body)?;
    if let Err(error) = fs::rename(&tmp, file) {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    Ok(())
}

/// Lowercase extension without the dot: "jpg", "zip". Empty for folders and names without one.
pub fn ext_text(entry: &Entry) -> String {
    if entry.kind == Kind::Folder {
        return String::new();
    }
    file_ext(&entry.name)
}

/// The extension a name carries: empty for no dot, a dotfile, or nothing after the dot.
fn file_ext(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Local time, "2026-12-23 15:01".
pub fn date_label(seconds: i64) -> String {
    let at = rune::LocalTime::at(seconds.saturating_mul(1000));
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        at.year, at.month, at.day, at.hour, at.minute
    )
}

fn layout_name(layout: Layout) -> &'static str {
    match layout {
        Layout::Grid => "grid",
        Layout::List => "list",
    }
}

fn layout_from(value: &str) -> Option<Layout> {
    match value {
        "grid" => Some(Layout::Grid),
        "list" => Some(Layout::List),
        _ => None,
    }
}

fn thumbs_from(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn sort_name(sort: Sort) -> &'static str {
    match sort {
        Sort::DateDesc => "DateDesc",
        Sort::DateAsc => "DateAsc",
        Sort::NameAsc => "NameAsc",
        Sort::NameDesc => "NameDesc",
        Sort::SizeDesc => "SizeDesc",
        Sort::SizeAsc => "SizeAsc",
        Sort::TypeAsc => "TypeAsc",
        Sort::TypeDesc => "TypeDesc",
        Sort::ModifiedDesc => "ModifiedDesc",
        Sort::ModifiedAsc => "ModifiedAsc",
        Sort::CreatedDesc => "CreatedDesc",
        Sort::CreatedAsc => "CreatedAsc",
        Sort::ExtAsc => "ExtAsc",
        Sort::ExtDesc => "ExtDesc",
    }
}

fn sort_from(value: &str) -> Option<Sort> {
    match value {
        "DateDesc" => Some(Sort::DateDesc),
        "DateAsc" => Some(Sort::DateAsc),
        "NameAsc" => Some(Sort::NameAsc),
        "NameDesc" => Some(Sort::NameDesc),
        "SizeDesc" => Some(Sort::SizeDesc),
        "SizeAsc" => Some(Sort::SizeAsc),
        "TypeAsc" => Some(Sort::TypeAsc),
        "TypeDesc" => Some(Sort::TypeDesc),
        "ModifiedDesc" => Some(Sort::ModifiedDesc),
        "ModifiedAsc" => Some(Sort::ModifiedAsc),
        "CreatedDesc" => Some(Sort::CreatedDesc),
        "CreatedAsc" => Some(Sort::CreatedAsc),
        "ExtAsc" => Some(Sort::ExtAsc),
        "ExtDesc" => Some(Sort::ExtDesc),
        _ => None,
    }
}

fn column_name(column: Column) -> &'static str {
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

fn column_from(value: &str) -> Option<Column> {
    match value {
        "Name" => Some(Column::Name),
        "Ext" => Some(Column::Ext),
        "Modified" => Some(Column::Modified),
        "Created" => Some(Column::Created),
        "Size" => Some(Column::Size),
        "Length" => Some(Column::Length),
        "Items" => Some(Column::Items),
        _ => None,
    }
}

fn columns_from(value: &str) -> Option<Vec<Column>> {
    let mut columns = Vec::new();
    for name in value.split(',') {
        columns.push(column_from(name)?);
    }
    columns.contains(&Column::Name).then_some(columns)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Kind;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let mut p = std::env::temp_dir();
            p.push(format!(
                "fondly-list-core-{}-{}-{}",
                std::process::id(),
                tag,
                n
            ));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).expect("create temp dir");
            TempDir(p)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn entry(name: &str, kind: Kind) -> Entry {
        Entry {
            path: Arc::from(PathBuf::from(name)),
            name: Arc::from(name),
            kind,
            mtime: 1,
            taken: 1,
            size: 1,
            created: None,
        }
    }

    fn default_prefs() -> Prefs {
        Prefs {
            layout: Layout::Grid,
            thumbs: true,
            sort: Sort::DateDesc,
            columns: DEFAULT_COLUMNS.to_vec(),
        }
    }

    #[test]
    fn prefs_round_trip() {
        let tmp = TempDir::new("prefs");
        let file = tmp.path().join("view");
        let want = Prefs {
            layout: Layout::List,
            thumbs: false,
            sort: Sort::ExtAsc,
            columns: vec![Column::Name, Column::Modified, Column::Items],
        };
        save_prefs(&file, &want).expect("save prefs");
        assert_eq!(load_prefs(&file, default_prefs()), want);
        let body = fs::read_to_string(&file).expect("read prefs");
        assert_eq!(
            body, "layout=list\nthumbs=false\nsort=ExtAsc\ncolumns=Name,Modified,Items\n",
            "four key=value lines"
        );
        assert!(
            !tmp.path().join("view.tmp").exists(),
            "the temporary file is renamed away"
        );
    }

    #[test]
    fn saved_columns_always_hold_name() {
        assert_eq!(columns_from("Size"), None);
        assert_eq!(columns_from("Name,Size"), Some(vec![Column::Name, Column::Size]));
    }

    #[test]
    fn bad_prefs_give_the_default() {
        let tmp = TempDir::new("bad-prefs");
        let default = default_prefs();
        let missing = tmp.path().join("missing");
        assert_eq!(load_prefs(&missing, default.clone()), default);

        for body in [
            "wat=1\n",
            "layout=Diagonal\n",
            "thumbs=true\nthumbs=maybe\n",
            "sort=Sideways\n",
            "columns=Name,Nope\n",
            "columns=\n",
        ] {
            let file = tmp.path().join("bad");
            fs::write(&file, body).expect("write prefs");
            assert_eq!(
                load_prefs(&file, default.clone()),
                default,
                "{body:?} gave a bad file"
            );
        }
    }

    #[test]
    fn ext_text_cases() {
        assert_eq!(ext_text(&entry("a.JPG", Kind::Image)), "jpg");
        assert_eq!(ext_text(&entry("b.JpEg", Kind::Image)), "jpeg");
        assert_eq!(ext_text(&entry("x.tar.gz", Kind::Other)), "gz");
        assert_eq!(ext_text(&entry("Makefile", Kind::Other)), "");
        assert_eq!(ext_text(&entry(".env", Kind::Other)), "");
        assert_eq!(ext_text(&entry("a.", Kind::Other)), "");
        assert_eq!(
            ext_text(&entry("folder.jpg", Kind::Folder)),
            "",
            "a folder has no extension"
        );
    }

    #[test]
    fn date_label_uses_local_time() {
        // 2026-12-23 15:01:00 UTC.
        let secs = 1_798_038_060;
        let here = rune::LocalTime::at(secs * 1000);
        let want = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            here.year, here.month, here.day, here.hour, here.minute
        );
        assert_eq!(date_label(secs), want, "the OS time zone's fields");
        let utc = rune::LocalTime::at_offset(secs * 1000, 0);
        let utc_label = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            utc.year, utc.month, utc.day, utc.hour, utc.minute
        );
        if here.offset != 0 {
            assert_ne!(
                date_label(secs),
                utc_label,
                "the label follows the OS time zone, never UTC"
            );
        }
        for secs in [0, secs] {
            let label = date_label(secs);
            assert_eq!(label.len(), 16, "{label} is not YYYY-MM-DD HH:MM");
            assert_eq!(&label[10..11], " ");
            assert_eq!(&label[13..14], ":");
        }
    }
}
