//! What an app asked the picker for: arguments, filters and the answer. Card `pick-core`.
use crate::types::{Entry, Kind};
use std::ffi::OsString;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PickMode {
    Open,
    Save,
    Dir,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Filter {
    pub label: String,
    pub globs: Vec<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Pick {
    pub mode: PickMode,
    pub multiple: bool,
    pub out: PathBuf,
    pub dir: Option<PathBuf>,
    pub name: String,
    pub title: String,
    pub accept: String,
    pub filters: Vec<Filter>,
    /// The chosen entry of `filters`.
    pub filter: Option<usize>,
    /// The file a Save would replace, while the picker asks about it.
    pub overwrite: Option<PathBuf>,
}

/// Reads the arguments after `--pick`: the mode, then the flags.
pub fn parse(args: &[OsString]) -> Result<Pick, String> {
    let mut mode = None;
    let mut multiple = false;
    let mut out = None;
    let mut dir = None;
    let mut name = String::new();
    let mut title = None;
    let mut accept = None;
    let mut filters: Vec<Filter> = Vec::new();
    let mut filter_index = None;

    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let flag = arg.to_str().unwrap_or_default();
        match flag {
            "--out" => out = Some(PathBuf::from(value(args, &mut i, "--out")?)),
            "--dir" => dir = Some(PathBuf::from(value(args, &mut i, "--dir")?)),
            "--multiple" => multiple = true,
            "--name" => name = text(&value(args, &mut i, "--name")?, "--name")?,
            "--title" => title = Some(text(&value(args, &mut i, "--title")?, "--title")?),
            "--accept" => accept = Some(text(&value(args, &mut i, "--accept")?, "--accept")?),
            "--filter" => filters.push(parse_filter(&value(args, &mut i, "--filter")?)?),
            "--filter-index" => {
                let value = value(args, &mut i, "--filter-index")?;
                let value = text(&value, "--filter-index")?;
                filter_index = Some(
                    value
                        .parse::<usize>()
                        .map_err(|_| format!("--filter-index `{value}` is not a number"))?,
                );
            }
            "--mode" => mode = Some(parse_mode(&value(args, &mut i, "--mode")?)?),
            flag if flag.starts_with('-') => return Err(format!("unknown flag `{flag}`")),
            _ if mode.is_none() => mode = Some(parse_mode(arg)?),
            _ => return Err(format!("unexpected argument `{}`", arg.to_string_lossy())),
        }
        i += 1;
    }

    let mode = mode.ok_or_else(|| "expected open, save or dir".to_string())?;
    let out = out.ok_or_else(|| "--out is required".to_string())?;
    let (default_title, default_accept) = match mode {
        PickMode::Open => ("Open", "Open"),
        PickMode::Save => ("Save", "Save"),
        PickMode::Dir => ("Choose a folder", "Select"),
    };
    let title = title.unwrap_or_else(|| default_title.to_string());
    let accept = accept.unwrap_or_else(|| default_accept.to_string());
    let filter = match filter_index {
        Some(index) if index >= filters.len() => {
            return Err(format!(
                "--filter-index {index} is out of range, there are {} filters",
                filters.len()
            ));
        }
        Some(index) => Some(index),
        None if filters.is_empty() => None,
        None => Some(0),
    };
    Ok(Pick {
        mode,
        multiple,
        out,
        dir,
        name,
        title,
        accept,
        filters,
        filter,
        overwrite: None,
    })
}

/// The value of the flag at `at`, and moves `at` onto it.
fn value(args: &[OsString], at: &mut usize, flag: &str) -> Result<OsString, String> {
    *at += 1;
    args.get(*at)
        .cloned()
        .ok_or_else(|| format!("{flag} needs a value"))
}

/// A flag value that is text, not a path.
fn text(value: &OsString, flag: &str) -> Result<String, String> {
    value
        .to_str()
        .map(str::to_string)
        .ok_or_else(|| format!("{flag} must be valid UTF-8"))
}

fn parse_mode(value: &OsString) -> Result<PickMode, String> {
    match value.to_str() {
        Some("open") => Ok(PickMode::Open),
        Some("save") => Ok(PickMode::Save),
        Some("dir") => Ok(PickMode::Dir),
        _ => Err(format!(
            "`{}` is not open, save or dir",
            value.to_string_lossy()
        )),
    }
}

/// `LABEL<TAB>GLOB;GLOB`, as the portal passes it.
fn parse_filter(value: &OsString) -> Result<Filter, String> {
    let raw = text(value, "--filter")?;
    let (label, globs) = raw
        .split_once('\t')
        .ok_or_else(|| format!("--filter `{raw}` needs a label and a tab"))?;
    Ok(Filter {
        label: label.to_string(),
        globs: globs
            .split(';')
            .filter(|glob| !glob.is_empty())
            .map(str::to_string)
            .collect(),
    })
}

/// Ignores case. Knows `*`, `?` and `[set]`.
pub fn glob_match(glob: &str, name: &str) -> bool {
    let glob: Vec<char> = glob.chars().map(lower).collect();
    let name: Vec<char> = name.chars().map(lower).collect();
    matches(&glob, &name)
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn matches(glob: &[char], name: &[char]) -> bool {
    let Some(&first) = glob.first() else {
        return name.is_empty();
    };
    match first {
        '*' => {
            let rest = &glob[glob.iter().take_while(|&&c| c == '*').count()..];
            (0..=name.len()).any(|skip| matches(rest, &name[skip..]))
        }
        '?' => !name.is_empty() && matches(&glob[1..], &name[1..]),
        '[' => {
            let Some(close) = glob.iter().position(|&c| c == ']') else {
                return name.first().is_some_and(|&c| c == '[') && matches(&glob[1..], &name[1..]);
            };
            let mut set = &glob[1..close];
            let negated = matches!(set.first(), Some('!' | '^'));
            if negated {
                set = &set[1..];
            }
            name.first().is_some_and(|&c| in_set(set, c) != negated)
                && matches(&glob[close + 1..], &name[1..])
        }
        c => name.first().is_some_and(|&n| n == c) && matches(&glob[1..], &name[1..]),
    }
}

/// A `[set]` body: characters and `A-Z` ranges.
fn in_set(set: &[char], c: char) -> bool {
    let mut i = 0;
    while i < set.len() {
        if i + 2 < set.len() && set[i + 1] == '-' {
            if set[i] <= c && c <= set[i + 2] {
                return true;
            }
            i += 3;
        } else {
            if set[i] == c {
                return true;
            }
            i += 1;
        }
    }
    false
}

/// Whether the picker lists `entry`.
pub fn shows(pick: &Pick, entry: &Entry) -> bool {
    if entry.kind == Kind::Folder {
        return true;
    }
    if pick.mode == PickMode::Dir {
        return false;
    }
    let Some(filter) = pick.filter.and_then(|index| pick.filters.get(index)) else {
        return true;
    };
    filter.globs.is_empty() || filter.globs.iter().any(|glob| glob_match(glob, &entry.name))
}

/// Writes the answer to `pick.out`, through a temporary file beside it.
pub fn write_result(pick: &Pick, paths: &[PathBuf]) -> std::io::Result<()> {
    let mut temp = pick.out.clone().into_os_string();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    let mut bytes = Vec::new();
    match pick.filter {
        Some(index) => bytes.extend_from_slice(index.to_string().as_bytes()),
        None => bytes.push(b'-'),
    }
    bytes.push(b'\n');
    for path in paths {
        bytes.extend_from_slice(path.as_os_str().as_bytes());
        bytes.push(0);
    }
    if let Err(error) = std::fs::write(&temp, &bytes) {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }
    std::fs::rename(&temp, &pick.out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Kind;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::ffi::OsStringExt;
    use std::path::Path;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let mut p = std::env::temp_dir();
            p.push(format!("fondly-pick-{}-{tag}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).expect("create temp dir");
            TempDir(p)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    fn entry(name: &str, kind: Kind) -> Entry {
        Entry {
            path: Arc::from(PathBuf::from(name)),
            name: Arc::from(name),
            kind,
            mtime: 0,
            taken: 0,
            size: 0,
            created: None,
        }
    }

    fn filter(label: &str, globs: &[&str]) -> Filter {
        Filter {
            label: label.to_string(),
            globs: globs.iter().map(|g| g.to_string()).collect(),
        }
    }

    fn mode_arg(mode: PickMode) -> &'static str {
        match mode {
            PickMode::Open => "open",
            PickMode::Save => "save",
            PickMode::Dir => "dir",
        }
    }

    fn pick(mode: PickMode, filter: Option<usize>, filters: Vec<Filter>) -> Pick {
        Pick {
            mode,
            multiple: false,
            out: PathBuf::from("/tmp/fondly-pick/answer"),
            dir: None,
            name: String::new(),
            title: String::new(),
            accept: String::new(),
            filters,
            filter,
            overwrite: None,
        }
    }

    #[test]
    fn parses_a_full_command() {
        let got = parse(&args(&[
            "save",
            "--out",
            "/tmp/answer",
            "--multiple",
            "--dir",
            "/tmp/photos",
            "--name",
            "note.txt",
            "--title",
            "Save note",
            "--accept",
            "Write",
            "--filter",
            "Images\t*.jpg;*.png",
            "--filter",
            "Text\t*.txt;*.md",
            "--filter-index",
            "1",
        ]))
        .expect("full command parses");
        assert_eq!(got.mode, PickMode::Save);
        assert!(got.multiple);
        assert_eq!(got.out, PathBuf::from("/tmp/answer"));
        assert_eq!(got.dir, Some(PathBuf::from("/tmp/photos")));
        assert_eq!(got.name, "note.txt");
        assert_eq!(got.title, "Save note");
        assert_eq!(got.accept, "Write");
        assert_eq!(
            got.filters,
            vec![
                filter("Images", &["*.jpg", "*.png"]),
                filter("Text", &["*.txt", "*.md"]),
            ]
        );
        assert_eq!(got.filter, Some(1));
        assert_eq!(got.overwrite, None);
    }

    #[test]
    fn defaults_follow_the_mode() {
        for (mode, title, accept) in [
            (PickMode::Open, "Open", "Open"),
            (PickMode::Save, "Save", "Save"),
            (PickMode::Dir, "Choose a folder", "Select"),
        ] {
            let mut got = parse(&args(&[mode_arg(mode), "--out", "/tmp/answer"])).expect("mode parses");
            assert_eq!(got.mode, mode);
            assert_eq!(got.title, title);
            assert_eq!(got.accept, accept);
            assert!(!got.multiple);
            assert_eq!(got.dir, None);
            assert_eq!(got.name, "");
            assert_eq!(got.filters, Vec::new());
            assert_eq!(got.filter, None);

            got = parse(&args(&[
                mode_arg(mode),
                "--out",
                "/tmp/answer",
                "--filter",
                "All\t*",
            ]))
            .expect("filter defaults to the first one");
            assert_eq!(got.filter, Some(0));
        }
    }

    #[test]
    fn out_is_required() {
        for args in [args(&["open"]), args(&["open", "--multiple"]), args(&["open", "--out"])] {
            let err = parse(&args).expect_err("a missing --out is an error");
            assert!(err.contains("--out"), "{err}");
        }
    }

    #[test]
    fn bad_arguments_are_errors() {
        for bad in [
            args(&["move", "--out", "/tmp/answer"]),
            args(&["open", "--out", "/tmp/answer", "--bogus"]),
            args(&["open", "--out", "/tmp/answer", "extra"]),
            args(&["open", "--out", "/tmp/answer", "--filter", "no tab"]),
            args(&["open", "--out", "/tmp/answer", "--filter-index", "many"]),
        ] {
            assert!(parse(&bad).is_err(), "{bad:?} is rejected");
        }
        let bad_index = parse(&args(&[
            "open",
            "--out",
            "/tmp/answer",
            "--filter",
            "All\t*",
            "--filter-index",
            "2",
        ]))
        .expect_err("an out-of-range index is an error");
        assert!(bad_index.contains("--filter-index"), "{bad_index}");
    }

    #[test]
    fn glob_cases() {
        assert!(glob_match("*.zip", "A.ZIP"));
        assert!(glob_match("*.[Zz][Ii][Pp]", "a.zip"));
        assert!(glob_match("*", "Makefile"));
        assert!(glob_match("*.JPEG", "holiday.jpeg"));
        assert!(glob_match("photo-?.jpg", "photo-1.jpg"));
        assert!(glob_match("[abc].txt", "b.txt"));
        assert!(!glob_match("*.zip", "a.txt"));
        assert!(!glob_match("*.zip", "a.zip.txt"));
        assert!(!glob_match("photo-?.jpg", "photo-10.jpg"));
        assert!(!glob_match("[abc].txt", "d.txt"));
        assert!(!glob_match("*.zip", "zip"));
    }

    #[test]
    fn folders_always_show() {
        let folders = vec![filter("Zip", &["*.zip"])];
        let mut dir = pick(PickMode::Dir, None, Vec::new());
        assert!(shows(&dir, &entry("folder", Kind::Folder)));
        assert!(!shows(&dir, &entry("a.zip", Kind::Other)));
        assert!(!shows(&dir, &entry("a.jpg", Kind::Image)));

        let open = pick(PickMode::Open, Some(0), folders.clone());
        assert!(shows(&open, &entry("folder", Kind::Folder)));
        assert!(shows(&open, &entry("a.zip", Kind::Other)));
        assert!(!shows(&open, &entry("a.txt", Kind::Other)));

        let unfiltered = pick(PickMode::Open, None, Vec::new());
        assert!(shows(&unfiltered, &entry("a.txt", Kind::Other)));

        dir.filters = folders;
        assert!(shows(&dir, &entry("folder", Kind::Folder)));
    }

    #[test]
    fn result_file_format() {
        let tmp = TempDir::new("result");
        let out = tmp.path().join("answer");
        let mut pick = pick(PickMode::Open, Some(2), Vec::new());
        pick.out = out.clone();
        let newline = tmp.path().join("line\nbreak.txt");
        let raw = PathBuf::from(OsString::from_vec(b"bad-\xff.txt".to_vec()));

        write_result(&pick, &[newline.clone(), raw.clone()]).expect("write the answer");
        let mut want = b"2\n".to_vec();
        want.extend_from_slice(newline.as_os_str().as_bytes());
        want.push(0);
        want.extend_from_slice(raw.as_os_str().as_bytes());
        want.push(0);
        assert_eq!(std::fs::read(&out).expect("read the answer"), want);
        assert!(!tmp.path().join("answer.tmp").exists());

        pick.filter = None;
        write_result(&pick, &[]).expect("write an empty answer");
        assert_eq!(std::fs::read(&out).expect("read the answer"), b"-\n");
    }
}
