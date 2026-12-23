//! Folder listing and bookmarks. Card S1.
use crate::sorting::{sort_files, sort_folders};
use crate::types::{Entry, Kind, Sort};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

const IMAGE_EXT: &[&str] = &["jpg", "jpeg", "png", "webp", "heic", "heif", "gif", "bmp"];
const VIDEO_EXT: &[&str] = &["mp4", "mov", "mkv", "webm", "m4v"];

/// Subfolders and media files directly inside `dir`.
pub fn list(dir: &Path, sort: Sort) -> io::Result<(Vec<PathBuf>, Vec<Entry>)> {
    let (folders, mut entries) = list_full(dir, sort)?;
    entries.retain(|e| e.kind != Kind::Other);
    let paths = folders.iter().map(|e| e.path.to_path_buf()).collect();
    Ok((paths, entries))
}

/// Every file and folder directly inside `dir`, as entries. Folders come first in natural
/// name order. A folder entry has `Kind::Folder`, `size` 0, and the folder's own mtime in both
/// `mtime` and `taken`. A file that is neither a photo nor a video has `Kind::Other`.
pub fn list_full(dir: &Path, sort: Sort) -> io::Result<(Vec<Entry>, Vec<Entry>)> {
    list_with(dir, sort, false)
}

/// `list_full`, with names that start with a dot when `hidden` is true.
pub fn list_with(dir: &Path, sort: Sort, hidden: bool) -> io::Result<(Vec<Entry>, Vec<Entry>)> {
    let mut folders = Vec::new();
    let mut entries = Vec::new();

    for item in fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name();
        let name = name.to_string_lossy();
        if !hidden && name.starts_with('.') {
            continue;
        }
        let path = item.path();
        // Follows links. A broken link, or a file deleted meanwhile, is left out.
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let created = created_of(&meta);

        if meta.is_dir() {
            folders.push(Entry {
                path: Arc::from(path.as_path()),
                name: Arc::from(&*name),
                kind: Kind::Folder,
                mtime,
                taken: mtime,
                size: 0,
                created,
            });
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        entries.push(Entry {
            path: Arc::from(path.as_path()),
            name: Arc::from(&*name),
            kind: kind_of(&name).unwrap_or(Kind::Other),
            mtime,
            taken: taken_from_name(&name).unwrap_or(mtime),
            size: meta.len(),
            created,
        });
    }

    sort_folders(&mut folders, sort);
    sort_files(&mut entries, sort);

    Ok((folders, entries))
}

/// Seconds since the epoch when the file system records a creation time.
fn created_of(meta: &fs::Metadata) -> Option<i64> {
    meta.created()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
}

/// What a listing shows: the folders when they are shown, then the files.
pub fn shown_entries(show_folders: bool, folders: Vec<Entry>, files: Vec<Entry>) -> Vec<Entry> {
    if show_folders {
        let mut shown = folders;
        shown.extend(files);
        shown
    } else {
        files
    }
}

/// Label and folder for each usable line of a GTK bookmarks file, without touching any folder.
///
/// A folder on an automounted drive that is not connected can block for many seconds in
/// `is_dir`, so this runs before the first frame and `missing_bookmark` runs after it.
pub fn parse_bookmarks(file: &Path) -> Vec<(String, PathBuf)> {
    let Ok(text) = fs::read_to_string(file) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() {
            continue;
        }
        let (uri, label) = match line.split_once(' ') {
            Some((uri, label)) => (uri, label.trim()),
            None => (line.trim(), ""),
        };
        let Some(rest) = uri.strip_prefix("file:") else {
            continue;
        };
        // `file:///path` and `file:/path` both name a local path.
        let encoded = rest.strip_prefix("//").unwrap_or(rest);
        let decoded = String::from_utf8_lossy(&percent_decode(encoded.as_bytes())).into_owned();
        let path = PathBuf::from(decoded);
        let label = if label.is_empty() {
            name_of(&path).to_string()
        } else {
            label.to_string()
        };
        out.push((label, path));
    }
    out
}

/// True when the bookmark's folder cannot be entered.
///
/// Only call this off the UI thread: `is_dir` on an automounted drive that is not connected
/// blocks in the kernel until the mount times out.
pub fn missing_bookmark(dir: &Path) -> bool {
    !dir.is_dir()
}

/// Label and folder for each usable line of a GTK bookmarks file whose folder exists.
pub fn bookmarks(file: &Path) -> Vec<(String, PathBuf)> {
    parse_bookmarks(file)
        .into_iter()
        .filter(|(_, dir)| !missing_bookmark(dir))
        .collect()
}

fn name_of(path: &Path) -> &str {
    path.file_name().and_then(|n| n.to_str()).unwrap_or("")
}

fn kind_of(name: &str) -> Option<Kind> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    if IMAGE_EXT.contains(&ext.as_str()) {
        Some(Kind::Image)
    } else if VIDEO_EXT.contains(&ext.as_str()) {
        Some(Kind::Video)
    } else {
        None
    }
}

fn percent_decode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// The date in a filename as seconds since the epoch, UTC. `None` if absent or impossible.
///
/// Accepts `20YYMMDD`, then optionally `HHMMSS`, with an optional one of `-`, `_`, space
/// or `.` between each part.
fn taken_from_name(name: &str) -> Option<i64> {
    let b = name.as_bytes();
    for start in 0..b.len() {
        if start > 0 && b[start - 1].is_ascii_digit() {
            continue;
        }
        if let Some(t) = taken_at(b, start) {
            return Some(t);
        }
    }
    None
}

fn taken_at(b: &[u8], start: usize) -> Option<i64> {
    let mut i = start;
    let year = number(b, &mut i, 4)?;
    if !(2000..=2099).contains(&year) {
        return None;
    }
    skip_sep(b, &mut i);
    let month = number(b, &mut i, 2)?;
    skip_sep(b, &mut i);
    let day = number(b, &mut i, 2)?;
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    let days = days_from_civil(year, month, day);

    let mut j = i;
    skip_sep(b, &mut j);
    let time = (|| {
        let hour = number(b, &mut j, 2)?;
        skip_sep(b, &mut j);
        let min = number(b, &mut j, 2)?;
        skip_sep(b, &mut j);
        let sec = number(b, &mut j, 2)?;
        if hour > 23 || min > 59 || sec > 59 {
            return None;
        }
        Some(hour * 3600 + min * 60 + sec)
    })();

    match time {
        Some(secs) => Some(days * 86_400 + secs),
        // A bare date is only a date if it is not the start of a longer number.
        None => {
            if i < b.len() && b[i].is_ascii_digit() {
                None
            } else {
                Some(days * 86_400)
            }
        }
    }
}

fn skip_sep(b: &[u8], i: &mut usize) {
    if *i < b.len() && matches!(b[*i], b'-' | b'_' | b' ' | b'.') {
        *i += 1;
    }
}

fn number(b: &[u8], i: &mut usize, len: usize) -> Option<i64> {
    if *i + len > b.len() || !b[*i..*i + len].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut value = 0i64;
    for &d in &b[*i..*i + len] {
        value = value * 10 + i64::from(d - b'0');
    }
    *i += len;
    Some(value)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Kind;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let mut p = std::env::temp_dir();
            p.push(format!("fondly-s1-{}-{}-{}", std::process::id(), tag, n));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).expect("create temp dir");
            TempDir(p)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn file(&self, name: &str, bytes: usize) -> PathBuf {
            let p = self.0.join(name);
            fs::write(&p, vec![0u8; bytes]).expect("write temp file");
            p
        }

        fn dir(&self, name: &str) -> PathBuf {
            let p = self.0.join(name);
            fs::create_dir_all(&p).expect("create temp dir");
            p
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| &*e.name).collect()
    }

    fn one(entries: &[Entry], name: &str) -> Entry {
        entries
            .iter()
            .find(|e| &*e.name == name)
            .unwrap_or_else(|| panic!("{name} missing from {:?}", names(entries)))
            .clone()
    }

    #[test]
    fn filename_date_beats_mtime() {
        let tmp = TempDir::new("date");
        tmp.file("20230615_120000.jpg", 4);
        tmp.file("2023-06-15 12-00-00.jpg", 4);
        tmp.file("IMG_20230615120000.png", 4);
        let (_, entries) = list(tmp.path(), Sort::NameAsc).expect("list");

        // 2023-06-15T12:00:00Z
        let want = 1_686_830_400;
        for name in [
            "20230615_120000.jpg",
            "2023-06-15 12-00-00.jpg",
            "IMG_20230615120000.png",
        ] {
            let e = one(&entries, name);
            assert_eq!(e.taken, want, "{name} taken");
            assert_ne!(e.taken, e.mtime, "{name} should ignore mtime");
        }
    }

    #[test]
    fn impossible_filename_date_falls_back_to_mtime() {
        let tmp = TempDir::new("impossible");
        tmp.file("20251345_235959.jpg", 4);
        tmp.file("20230229_120000.jpg", 4);
        let (_, entries) = list(tmp.path(), Sort::NameAsc).expect("list");
        for name in ["20251345_235959.jpg", "20230229_120000.jpg"] {
            let e = one(&entries, name);
            assert_eq!(e.taken, e.mtime, "{name} taken should be mtime");
        }
    }

    #[test]
    fn mixed_case_extensions() {
        let tmp = TempDir::new("ext");
        tmp.file("a.JPG", 3);
        tmp.file("b.JpEg", 3);
        tmp.file("c.Mp4", 3);
        tmp.file("d.HeIf", 3);
        tmp.file("e.MOV", 3);
        tmp.file("notes.txt", 3);
        tmp.file(".hidden.jpg", 3);
        tmp.dir("folder.jpg");
        let (folders, entries) = list(tmp.path(), Sort::NameAsc).expect("list");

        assert_eq!(
            names(&entries),
            ["a.JPG", "b.JpEg", "c.Mp4", "d.HeIf", "e.MOV"]
        );
        assert_eq!(one(&entries, "a.JPG").kind, Kind::Image);
        assert_eq!(one(&entries, "b.JpEg").kind, Kind::Image);
        assert_eq!(one(&entries, "c.Mp4").kind, Kind::Video);
        assert_eq!(one(&entries, "d.HeIf").kind, Kind::Image);
        assert_eq!(one(&entries, "e.MOV").kind, Kind::Video);
        assert_eq!(folders.len(), 1, "only the directory is a subfolder");
        assert!(folders[0].ends_with("folder.jpg"));
        assert_eq!(one(&entries, "a.JPG").size, 3);
    }

    #[test]
    fn number_order() {
        let tmp = TempDir::new("order");
        for name in ["10.jpg", "2.jpg", "1.jpg", "100.jpg", "2a.jpg"] {
            tmp.file(name, 1);
        }
        let (_, entries) = list(tmp.path(), Sort::NameAsc).expect("list");
        assert_eq!(
            names(&entries),
            ["1.jpg", "2.jpg", "2a.jpg", "10.jpg", "100.jpg"]
        );
    }

    #[test]
    fn folder_name_with_trailing_space() {
        let tmp = TempDir::new("space");
        let inner = tmp.dir("Spring Trip ");
        fs::write(inner.join("a.jpg"), vec![0u8; 1]).expect("write");
        let (folders, _entries) = list(tmp.path(), Sort::NameAsc).expect("list");
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].file_name().unwrap(), "Spring Trip ");

        let (_, inner_entries) = list(&inner, Sort::NameAsc).expect("list inner");
        assert_eq!(names(&inner_entries), ["a.jpg"]);
    }

    #[test]
    fn missing_directory_is_an_error() {
        let tmp = TempDir::new("missing");
        let gone = tmp.path().join("nope");
        assert!(list(&gone, Sort::NameAsc).is_err());
        assert!(bookmarks(&gone).is_empty());
    }

    #[test]
    fn date_desc_sorts_newest_first() {
        let tmp = TempDir::new("desc");
        tmp.file("a_20230101_000000.jpg", 1);
        tmp.file("b_20240101_000000.jpg", 1);
        tmp.file("c_20220101_000000.jpg", 1);
        tmp.file("d_20230101_000000_2.jpg", 1);
        tmp.file("d_20230101_000000_10.jpg", 1);
        let (_, entries) = list(tmp.path(), Sort::DateDesc).expect("list");
        assert_eq!(
            names(&entries),
            [
                "b_20240101_000000.jpg",
                "a_20230101_000000.jpg",
                "d_20230101_000000_2.jpg",
                "d_20230101_000000_10.jpg",
                "c_20220101_000000.jpg",
            ]
        );
    }

    fn set_dir_mtime(path: &Path, secs: u64) {
        let f = fs::File::open(path).expect("open temp dir");
        let t = UNIX_EPOCH + std::time::Duration::from_secs(secs);
        f.set_times(fs::FileTimes::new().set_modified(t))
            .expect("set dir mtime");
    }

    #[test]
    fn list_folder_entries_come_first_in_natural_order() {
        let tmp = TempDir::new("folders-order");
        tmp.dir("10");
        tmp.dir("2");
        tmp.file("a.jpg", 1);
        for sort in [Sort::NameAsc, Sort::DateDesc] {
            let (folders, files) = list_full(tmp.path(), sort).expect("list_full");
            // Natural order, the order the folder tile list and the sidebar both use.
            assert_eq!(names(&folders), ["2", "10"], "{sort:?} folder order");
            assert_eq!(names(&files), ["a.jpg"], "{sort:?} files");
            let shown = shown_entries(true, folders.clone(), files.clone());
            assert_eq!(
                names(&shown),
                ["2", "10", "a.jpg"],
                "{sort:?} folders lead the grid"
            );
        }
    }

    #[test]
    fn list_folder_entry_has_kind_size_and_mtime() {
        let tmp = TempDir::new("folder-meta");
        let album = tmp.dir("album");
        fs::write(album.join("a.jpg"), vec![0u8; 3]).expect("write");
        set_dir_mtime(&album, 1_600_000_100);

        let (folders, _) = list_full(tmp.path(), Sort::NameAsc).expect("list_full");
        let e = one(&folders, "album");
        assert_eq!(e.kind, Kind::Folder);
        assert_eq!(e.size, 0, "a folder has no size of its own");
        assert_eq!(e.mtime, 1_600_000_100, "the folder's own mtime");
        assert_eq!(e.taken, e.mtime, "folders do not take dates from names");
        assert_eq!(e.path, Arc::from(album.as_path()));
    }

    #[test]
    fn list_folder_named_like_a_photo_is_still_a_folder() {
        let tmp = TempDir::new("folder-photo-name");
        tmp.dir("photo.jpg");
        tmp.file("photo.png", 2);

        let (folders, files) = list_full(tmp.path(), Sort::NameAsc).expect("list_full");
        assert_eq!(names(&folders), ["photo.jpg"]);
        assert_eq!(one(&folders, "photo.jpg").kind, Kind::Folder);
        assert_eq!(names(&files), ["photo.png"]);
    }

    #[test]
    fn list_folder_paths_match_the_full_listing() {
        let tmp = TempDir::new("folder-paths");
        let alpha = tmp.dir("Alpha");
        let beta = tmp.dir("beta");
        tmp.file("1.jpg", 1);

        for sort in [Sort::NameAsc, Sort::DateDesc] {
            let (folders, files) = list_full(tmp.path(), sort).expect("list_full");
            let (paths, listed) = list(tmp.path(), sort).expect("list");
            let want: Vec<PathBuf> = folders.iter().map(|e| e.path.to_path_buf()).collect();
            assert_eq!(paths, want, "{sort:?} subfolder paths");
            assert_eq!(names(&listed), names(&files), "{sort:?} files");
            assert_eq!(paths.len(), 2);
            assert!(paths.contains(&alpha) && paths.contains(&beta));
        }
    }

    #[test]
    fn bookmarks_decode_and_skip() {
        let tmp = TempDir::new("bookmarks");
        let pictures = tmp.dir("Spring Trip ");
        let plain = tmp.dir("Plain");
        let book = tmp.path().join("bookmarks");
        let body = format!(
            "file://{pct} Label\n\
             file://{plain}\n\
             smb://server/share Network\n\
             file://{gone} Gone\n",
            pct = pictures.display().to_string().replace(' ', "%20"),
            plain = plain.display(),
            gone = tmp.path().join("missing").display(),
        );
        fs::write(&book, body).expect("write bookmarks");

        let found = bookmarks(&book);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].0, "Label");
        assert_eq!(found[0].1, pictures);
        assert_eq!(found[1].0, "Plain");
        assert_eq!(found[1].1, plain);
    }

    #[test]
    fn parsing_keeps_a_bookmark_whose_folder_is_missing() {
        let tmp = TempDir::new("parse");
        let book = tmp.path().join("bookmarks");
        let gone = tmp.path().join("Gone");
        fs::write(&book, format!("file://{} Gone\n", gone.display())).expect("write bookmarks");

        // Parsing touches no bookmarked folder, so it still returns this one.
        let parsed = parse_bookmarks(&book);
        assert_eq!(parsed.len(), 1, "{parsed:?}");
        assert_eq!(parsed[0].0, "Gone");
        assert_eq!(parsed[0].1, gone);
        assert!(missing_bookmark(&gone), "the check is what drops it");
        assert!(!missing_bookmark(tmp.path()));
    }

    #[test]
    fn sort_by_size_largest_first_and_smallest_last() {
        let tmp = TempDir::new("sort-size");
        tmp.file("a.jpg", 30);
        tmp.file("b.jpg", 10);
        tmp.file("c.jpg", 20);
        tmp.file("d.jpg", 20);

        let (_, desc) = list(tmp.path(), Sort::SizeDesc).expect("size desc");
        assert_eq!(names(&desc), ["a.jpg", "c.jpg", "d.jpg", "b.jpg"]);

        let (_, asc) = list(tmp.path(), Sort::SizeAsc).expect("size asc");
        assert_eq!(names(&asc), ["b.jpg", "c.jpg", "d.jpg", "a.jpg"]);
    }

    #[test]
    fn sort_by_type_images_before_videos_then_extension() {
        let tmp = TempDir::new("sort-type");
        tmp.file("b.mp4", 1);
        tmp.file("z.jpg", 1);
        tmp.file("y.png", 1);
        tmp.file("a.PNG", 1);

        let (_, asc) = list(tmp.path(), Sort::TypeAsc).expect("type asc");
        assert_eq!(names(&asc), ["z.jpg", "a.PNG", "y.png", "b.mp4"]);

        // Kind and extension reverse; the name stays ascending.
        let (_, desc) = list(tmp.path(), Sort::TypeDesc).expect("type desc");
        assert_eq!(names(&desc), ["b.mp4", "a.PNG", "y.png", "z.jpg"]);
    }

    #[test]
    fn list_full_shows_every_file_type() {
        let tmp = TempDir::new("every-type");
        tmp.file("a.jpg", 1);
        tmp.file("b.zip", 1);
        tmp.file("c.md", 1);
        tmp.file("Makefile", 1);
        let (folders, entries) = list_full(tmp.path(), Sort::NameAsc).expect("list_full");

        assert!(folders.is_empty());
        assert_eq!(names(&entries), ["Makefile", "a.jpg", "b.zip", "c.md"]);
        assert_eq!(one(&entries, "a.jpg").kind, Kind::Image);
        assert_eq!(one(&entries, "b.zip").kind, Kind::Other);
        assert_eq!(one(&entries, "c.md").kind, Kind::Other);
        assert_eq!(one(&entries, "Makefile").kind, Kind::Other);
    }

    #[test]
    fn links_are_listed_as_what_they_point_to() {
        let tmp = TempDir::new("links");
        tmp.dir("album");
        tmp.file("a.jpg", 1);
        let link = |to: &str, name: &str| {
            std::os::unix::fs::symlink(tmp.path().join(to), tmp.path().join(name)).unwrap()
        };
        link("album", "z-album");
        link("a.jpg", "b.jpg");
        link("gone", "broken");
        let (folders, entries) = list_full(tmp.path(), Sort::NameAsc).expect("list_full");
        assert_eq!(names(&folders), ["album", "z-album"]);
        assert_eq!(names(&entries), ["a.jpg", "b.jpg"], "a broken link is left out");
    }

    #[test]
    fn list_stays_media_only() {
        let tmp = TempDir::new("media-only");
        tmp.dir("album");
        tmp.file("a.jpg", 1);
        tmp.file("b.zip", 1);
        tmp.file("c.md", 1);
        tmp.file("Makefile", 1);
        let (folders, entries) = list(tmp.path(), Sort::NameAsc).expect("list");

        let basenames: Vec<String> = folders
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(basenames, ["album"], "the subfolder still lists");
        assert_eq!(names(&entries), ["a.jpg"], "only the photo reaches the mosaic list");
        assert!(entries.iter().all(|e| e.kind != Kind::Other));
    }

    #[test]
    fn hidden_files_show_only_when_asked() {
        let tmp = TempDir::new("hidden");
        tmp.dir(".config");
        tmp.file(".env", 1);
        tmp.file(".secret.jpg", 1);
        tmp.file("a.jpg", 1);

        let (folders, entries) = list_with(tmp.path(), Sort::NameAsc, false).expect("list_with");
        assert_eq!(names(&folders), Vec::<&str>::new());
        assert_eq!(names(&entries), ["a.jpg"]);

        let (folders, entries) = list_with(tmp.path(), Sort::NameAsc, true).expect("hidden list");
        assert_eq!(names(&folders), [".config"]);
        assert_eq!(names(&entries), [".env", ".secret.jpg", "a.jpg"]);
        assert_eq!(one(&entries, ".env").kind, Kind::Other);
        assert_eq!(one(&entries, ".secret.jpg").kind, Kind::Image);
    }

    #[test]
    fn created_date_is_read() {
        let tmp = TempDir::new("created");
        tmp.file("a.jpg", 1);
        let (_, entries) = list_full(tmp.path(), Sort::NameAsc).expect("list_full");
        let e = one(&entries, "a.jpg");
        let created = e
            .created
            .expect("this file system records a creation date");
        assert!(created > 0, "created is seconds since the epoch");
        assert!(
            (created - e.mtime).abs() <= 2,
            "created {created} is about mtime {}",
            e.mtime
        );
    }

    #[test]
    fn sort_by_name_backwards() {
        let tmp = TempDir::new("sort-name");
        for name in ["10.jpg", "2.jpg", "1.jpg"] {
            tmp.file(name, 1);
        }
        let (_, asc) = list(tmp.path(), Sort::NameAsc).expect("name asc");
        assert_eq!(names(&asc), ["1.jpg", "2.jpg", "10.jpg"]);
        let (_, desc) = list(tmp.path(), Sort::NameDesc).expect("name desc");
        assert_eq!(names(&desc), ["10.jpg", "2.jpg", "1.jpg"], "natural order, reversed");
    }
}
