//! Startup, command line, window wiring and snapshot scenes. Card S7.

mod bench;

use fondly::fsmodel;
use fondly::keys;
use fondly::loader::{self, Loader, Outcome};
use fondly::details;
use fondly::listing::{self, Column, DEFAULT_COLUMNS, Layout, Prefs};
use fondly::naming::{Naming, NewKind};
use fondly::pick::{self, Pick, PickMode};
use fondly::pick_state;
use fondly::state::State;
use fondly::thumbs;
use fondly::types::{Action, Entry, Kind, Screen, Slot, Sort, Tier, Want};
use fondly::ui::{grid, naming, pickbar, theme, viewer};
use fondly::zoom::{self, View};
use rune::{App, AppHandle, AppSpec, Color, Cx, El, Tx, col, el, row, spacer, text};
use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

const USAGE: &str = "\
usage: fondly [PATH]         open a folder, a photo, or the current folder
       fondly --cache DIR    write previews for DIR and all its subfolders
                             (FONDLY_PROGRESS=1 prints one line per file)
       fondly --pick open|save|dir --out FILE [--multiple] [--dir DIR]
              [--name NAME] [--title TEXT] [--accept TEXT]
              [--filter 'LABEL<TAB>GLOB;GLOB']... [--filter-index N]
                             choose files for another app
       fondly --help         print this help";

#[derive(Debug, PartialEq)]
enum Mode {
    Open {
        path: Option<PathBuf>,
        rune_args: Vec<String>,
    },
    Cache {
        dir: PathBuf,
    },
    Help,
}

fn main() {
    let boot = Instant::now();
    clear_terminal_startup_id();
    let bench = std::env::var("FONDLY_BENCH").is_ok_and(|v| v == "1");
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--pick") {
        match pick::parse(&args[1..]) {
            Ok(pick) => return run_pick(pick, boot, bench),
            Err(err) => {
                eprintln!("fondly: {err}");
                eprintln!("{USAGE}");
                std::process::exit(2);
            }
        }
    }
    let mode = match parse_args(std::env::args().skip(1).collect()) {
        Ok(mode) => mode,
        Err(err) => {
            eprintln!("fondly: {err}");
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    match mode {
        Mode::Help => println!("{USAGE}"),
        Mode::Cache { dir } => std::process::exit(run_cache(&dir)),
        Mode::Open { path, rune_args } => run_app(path, rune_args, None, boot, bench),
    }
}

/// Terminals pass on a stale value, and i3 then opens the window behind the current tab, where
/// Rune draws nothing.
fn clear_terminal_startup_id() {
    if std::io::stdin().is_terminal() {
        // SAFETY: main has not started a thread yet.
        unsafe { std::env::remove_var("DESKTOP_STARTUP_ID") };
    }
}

/// `fondly [PATH] [RUNE FLAGS]`, `fondly --cache DIR`, or `fondly --help`.
fn parse_args(args: Vec<String>) -> Result<Mode, String> {
    if args
        .first()
        .is_some_and(|a| a.as_str() == "--help" || a.as_str() == "-h")
    {
        return Ok(Mode::Help);
    }
    if let Some(dir) = cache_arg(&args)? {
        return Ok(Mode::Cache { dir });
    }
    // A path comes before Rune's own flags; everything from the first flag on is Rune's.
    let split = args
        .iter()
        .position(|a| a.starts_with('-'))
        .unwrap_or(args.len());
    let before = &args[..split];
    if before.len() > 1 {
        return Err(format!("unexpected argument `{}`", before[1]));
    }
    let path = before.first().map(PathBuf::from);
    let rune_args = args[split..].to_vec();
    Ok(Mode::Open { path, rune_args })
}

fn cache_arg(args: &[String]) -> Result<Option<PathBuf>, String> {
    let Some(at) = args.iter().position(|a| a.as_str() == "--cache") else {
        return Ok(None);
    };
    if at != 0 {
        return Err("--cache must be the first and only flag".to_string());
    }
    if args.len() != 2 {
        return Err("--cache needs exactly one folder".to_string());
    }
    Ok(Some(PathBuf::from(&args[1])))
}

struct Startup {
    dir: PathBuf,
    root: Option<PathBuf>,
    file: Option<PathBuf>,
    screen: Screen,
    entries: Vec<Entry>,
    selected: usize,
    subdirs: Vec<PathBuf>,
}

/// The view choices a window starts with when none are saved.
fn default_prefs(picking: bool) -> Prefs {
    Prefs {
        layout: if picking { Layout::List } else { Layout::Grid },
        thumbs: true,
        sort: if picking {
            Sort::ModifiedDesc
        } else {
            Sort::DateDesc
        },
        columns: DEFAULT_COLUMNS.to_vec(),
    }
}

/// `$XDG_STATE_HOME/fondly/view`, or `picker-view` for a picker.
fn prefs_file(picking: bool) -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|home| home.join(".local/state")))?;
    let name = if picking { "picker-view" } else { "view" };
    Some(state.join("fondly").join(name))
}

/// The folder a picker opens on: the asked one, else Downloads, else home.
fn pick_dir(asked: Option<&Path>, home: &Path) -> PathBuf {
    asked
        .map(Path::to_path_buf)
        .into_iter()
        .chain([home.join("Downloads"), home.to_path_buf()])
        .find(|dir| std::fs::read_dir(dir).is_ok())
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn run_pick(pick: Pick, boot: Instant, bench: bool) {
    let dir = pick_dir(pick.dir.as_deref(), &home_dir().unwrap_or_default());
    run_app(Some(dir), Vec::new(), Some(pick), boot, bench);
}

/// What the first frame shows. A folder opens the grid; a file opens the viewer on it with its
/// folder loaded; no path opens the current folder.
fn startup(path: Option<&Path>, sort: Sort) -> Result<Startup, String> {
    let cwd =
        std::env::current_dir().map_err(|e| format!("cannot read the current folder: {e}"))?;
    let (dir, file) = match path {
        None => (cwd, None),
        Some(given) => {
            let meta = std::fs::metadata(given).map_err(|e| format!("{}: {e}", given.display()))?;
            let absolute =
                std::fs::canonicalize(given).map_err(|e| format!("{}: {e}", given.display()))?;
            if meta.is_dir() {
                (absolute, None)
            } else {
                // Keep the given file name so it still matches an entry in its folder.
                let name = given
                    .file_name()
                    .map(|name| name.to_os_string())
                    .ok_or_else(|| format!("{}: not a file name", given.display()))?;
                let dir = absolute.parent().map(Path::to_path_buf).unwrap_or(cwd);
                let file = dir.join(name);
                (dir, Some(file))
            }
        }
    };
    let root = path.map(|_| dir.clone());
    let (folders, files) =
        fsmodel::list_full(&dir, sort).map_err(|e| format!("{}: {e}", dir.display()))?;
    let subdirs = folders.iter().map(|e| e.path.to_path_buf()).collect();
    let entries = fsmodel::shown_entries(true, folders, files);
    let mut selected = 0;
    let mut screen = Screen::Grid;
    if let Some(file) = &file
        && let Some(index) = entries
            .iter()
            .position(|entry| entry.path.as_ref() == file.as_path())
    {
        selected = index;
        if entries[index].kind != Kind::Other {
            screen = Screen::Viewer;
        }
    }
    Ok(Startup {
        dir,
        root,
        file,
        screen,
        entries,
        selected,
        subdirs,
    })
}

/// Subfolders are cached on their own only at or below a folder given on the command line or a
/// bookmark, and never from the home folder or `/`.
fn deep_enough(
    dir: &Path,
    root: Option<&Path>,
    bookmarks: &[PathBuf],
    home: Option<&Path>,
) -> bool {
    if dir == Path::new("/") {
        return false;
    }
    if home.is_some_and(|home| home == dir) {
        return false;
    }
    let inside = |base: &Path| dir == base || dir.starts_with(base);
    root.is_some_and(inside) || bookmarks.iter().any(|base| inside(base))
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// `~/.config/gtk-3.0/bookmarks`, or the same under `XDG_CONFIG_HOME`.
fn bookmark_file() -> PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|home| home.join(".config")));
    config.unwrap_or_default().join("gtk-3.0").join("bookmarks")
}

#[derive(Default)]
struct CacheCounts {
    made: usize,
    cached: usize,
    empty: usize,
    no_preview: Vec<(PathBuf, String)>,
}

impl CacheCounts {
    fn record(&mut self, path: &Path, outcome: Outcome) {
        match outcome {
            Outcome::Made => self.made += 1,
            Outcome::Cached => self.cached += 1,
            Outcome::Empty => self.empty += 1,
            Outcome::NoPreview(why) => self.no_preview.push((path.to_path_buf(), why)),
        }
    }
}

/// Caches `dir` and every subfolder, then prints the counts. No window and no window state.
fn run_cache(dir: &Path) -> i32 {
    if !dir.is_dir() {
        eprintln!("fondly: {}: not a folder", dir.display());
        return 2;
    }
    let root = thumbs::cache_root();
    let counts = Mutex::new(CacheCounts::default());
    let progress = std::env::var_os("FONDLY_PROGRESS").is_some();
    {
        let counts = &counts;
        loader::cache_tree(&root, dir, usize::MAX, &|path, outcome| {
            let mut counts = counts.lock().unwrap_or_else(|e| e.into_inner());
            counts.record(path, outcome);
            // One line per file, so a script can show a percentage.
            if progress {
                eprintln!("file");
            }
            true
        });
    }
    let counts = counts.into_inner().unwrap_or_else(|e| e.into_inner());
    println!("made: {}", counts.made);
    println!("already cached: {}", counts.cached);
    println!("empty files: {}", counts.empty);
    println!("no preview: {}", counts.no_preview.len());
    for (path, why) in &counts.no_preview {
        println!("no preview: {}: {why}", path.display());
    }
    if counts.no_preview.is_empty() { 0 } else { 1 }
}

/// Opens the window on the folder or file in `path`. Bad paths exit 2 before Rune starts.
fn run_app(
    path: Option<PathBuf>,
    rune_args: Vec<String>,
    pick: Option<Pick>,
    boot: Instant,
    bench: bool,
) {
    let picking = pick.is_some();
    let prefs_file = prefs_file(picking);
    let prefs = match &prefs_file {
        Some(file) => listing::load_prefs(file, default_prefs(picking)),
        None => default_prefs(picking),
    };
    let title = pick
        .as_ref()
        .map_or_else(|| "Fondly".to_string(), |pick| pick.title.clone());
    let start = match startup(path.as_deref(), prefs.sort) {
        Ok(start) => start,
        Err(err) => {
            eprintln!("fondly: {err}");
            std::process::exit(2);
        }
    };
    rune::set_app_id(if picking { "fondly-picker" } else { "fondly" });
    if bench {
        bench::set_boot(boot);
    }
    let spec = AppSpec::<State> {
        scenes: scenes(),
        min_size: Some((520.0, 380.0)),
        poll: bench.then_some(bench::poll),
        ..AppSpec::without_init(title, (1200.0, 800.0), view)
    };
    let app = App::new(spec);
    let handle = app.handle();
    app.init(move || {
        let Startup {
            dir,
            root,
            file,
            screen,
            entries,
            selected,
            subdirs,
        } = start;
        let mut state = State::new(dir.clone());
        state.root = root;
        state.screen = screen;
        state.selected = selected;
        state.entries = entries;
        state.subdirs = subdirs;
        state.set_prefs(prefs);
        state.prefs_file = prefs_file;
        if let Some(pick) = pick {
            state.root = None;
            pick_state::begin(&mut state, pick);
            // The first listing did not know the filters.
            state.apply(Action::Rescan, &mut Tx::default());
        }
        // Parsing only: a bookmarked folder on a missing automount must not hold up the window.
        let bookmarks = fsmodel::parse_bookmarks(&bookmark_file());
        state.bookmarks = bookmarks.clone();
        let folders: Vec<PathBuf> = bookmarks.iter().map(|(_, dir)| dir.clone()).collect();
        let deep = deep_enough(&dir, state.root.as_deref(), &folders, home_dir().as_deref());
        state.details_worker = Some(details::Worker::start(handle.clone()));
        let loader = Loader::start(handle.clone());
        loader.fill(state.dir.clone(), deep);
        state.loader = Some(loader);
        if let Some(file) = &file
            && !state.entries.iter().any(|e| e.path.as_ref() == file.as_path())
        {
            state.error = Some(format!("{}: not in this folder's list", file.display()));
        }
        state.request();
        check_bookmarks(handle, bookmarks);
        state
    })
    .args(rune_args)
    .on_key_capture(keys::on_key)
    .run();
}

/// Drops only the bookmark whose folder is `dead`, so a scene's made-up bookmarks survive.
fn forget_bookmark(state: &mut State, dead: &Path) {
    state.bookmarks.retain(|(_, folder)| folder != dead);
}

/// Checks each bookmark's folder one at a time, off the UI thread, and removes the missing ones
/// as they are found, so one dead drive does not hold back the rest. The thread is never joined,
/// so a folder blocked in the kernel cannot delay exit either.
fn check_bookmarks(handle: AppHandle<State>, bookmarks: Vec<(String, PathBuf)>) {
    if bookmarks.is_empty() {
        return;
    }
    let _ = std::thread::spawn(move || {
        for (_label, folder) in bookmarks {
            if !fsmodel::missing_bookmark(&folder) {
                continue;
            }
            let dead = folder;
            handle.update(move |state, _tx| forget_bookmark(state, &dead));
        }
    });
}

/// One screen with the dialog and error over it. Each screen draws its own sidebar and chrome.
fn view(s: &State, cx: &mut Cx<State>) -> El {
    let screen = match s.screen {
        Screen::Grid => grid::view(s, cx),
        Screen::Viewer => viewer::view(s, cx),
    };
    let mut root = el().w_full().h_full().fill(theme::bg()).child(screen);
    if let Some(paths) = &s.confirm_delete {
        root = root.child(confirm_dialog(paths));
    }
    if let Some(open) = &s.naming {
        root = root.child(naming::dialog(s, open));
    }
    if let Some(path) = s.pick.as_ref().and_then(|pick| pick.overwrite.as_ref()) {
        root = root.child(pickbar::overwrite_dialog(path));
    }
    if let Some(error) = &s.error {
        root = root.child(error_toast(error));
    }
    root.on_window_focus(|s: &mut State, focused: bool, tx: &mut Tx| {
        // A scene opens its menu before the window reports focus, and a focus rescan would
        // close it before the snapshot frame. A menu stays open until Esc or a press closes it.
        if focused && s.menu.is_none() {
            s.apply(Action::Rescan, tx);
        }
    })
}

/// The file name the dialog names, or the whole path when it has no final component.
fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Asks before moving the files in `confirm_delete` to Trash. Cancel has the focus.
fn confirm_dialog(paths: &[Arc<Path>]) -> El {
    let (name, plural) = match paths {
        [one] => (file_label(one), false),
        many => (format!("{} files", many.len()), true),
    };
    let cancel = row()
        .key("confirm-cancel")
        .role("button")
        .label("Cancel")
        .focusable(true)
        .autofocus()
        .h(28.0)
        .px(12.0)
        .radius(theme::RADIUS)
        .center_y()
        .fill(theme::raised())
        .focus_ring(2.0, 1.0, theme::accent())
        .on_press(|s: &mut State, tx: &mut Tx| s.apply(Action::CancelDelete, tx))
        .child(text("Cancel").color(theme::text()));
    let delete = row()
        .key("confirm-delete")
        .role("button")
        .label("Delete")
        .focusable(true)
        .h(28.0)
        .px(12.0)
        .radius(theme::RADIUS)
        .center_y()
        .fill(theme::accent())
        .focus_ring(2.0, 1.0, theme::accent())
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.apply(Action::ConfirmDelete, tx);
            tx.instant();
        })
        .child(text("Delete").color(theme::text()));
    let dialog = col()
        .key("confirm-dialog")
        .role("dialog")
        .label("Move to Trash?")
        .modal_tx(true, |s: &mut State, tx: &mut Tx| {
            s.apply(Action::CancelDelete, tx);
            tx.instant();
        })
        .w(360.0)
        .padding(18.0)
        .gap(12.0)
        .radius(theme::RADIUS)
        .fill(theme::surface())
        .border(1.0, theme::border())
        .child(text("Move to Trash?").color(theme::text()))
        .child(text(name).color(theme::text()))
        .child(
            text(if plural {
                "They will be moved to Trash."
            } else {
                "This file will be moved to Trash."
            })
            .color(theme::muted()),
        )
        .child(row().gap(8.0).child(spacer()).child(cancel).child(delete));
    el().key("confirm-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color::BLACK.alpha(0.45))
        .center()
        .child(dialog)
}

/// The last error, over either screen, until the next action replaces it.
fn error_toast(error: &str) -> El {
    el().key("error-toast")
        .role("alert")
        .label(error)
        .pin(None, None, Some(16.0), Some(16.0))
        .max_w(420.0)
        .padding(12.0)
        .radius(theme::RADIUS)
        .fill(theme::raised())
        .border(1.0, theme::border())
        .child(text(error).color(theme::text()))
}

/// The generated fixtures every scene draws. Never a real photo folder.
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// The generated album folders the folder scenes draw: four albums of photos and one with none.
fn albums() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/albums")
}

/// The two made-up bookmarks every scene shows, so no snapshot ever shows the user's own.
fn scene_bookmarks() -> Vec<(String, PathBuf)> {
    let base = fixtures();
    vec![
        ("Photos".to_string(), base.join("Photos")),
        ("Trips".to_string(), base.join("Trips")),
    ]
}

/// A fresh empty folder for the `empty` scene: a focus rescan lists it and stays empty.
fn empty_scene_dir() -> PathBuf {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "fondly-empty-scene-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("create an empty folder for the scene");
    dir
}

fn fill_from_disk(s: &mut State, dir: PathBuf) {
    s.sort = Sort::DateDesc;
    let (folders, files) =
        fsmodel::list_full(&dir, s.sort).expect("the fixtures folder is readable");
    s.subdirs = folders.iter().map(|e| e.path.to_path_buf()).collect();
    s.entries = fsmodel::shown_entries(s.show_folders, folders, files);
    s.dir = dir;
    s.bookmarks = scene_bookmarks();
    s.selected = 0;
    s.screen = Screen::Grid;
    s.cell = zoom::DEFAULT_CELL;
    s.view = View::default();
    s.confirm_delete = None;
    s.error = None;
    // A snapshot must not depend on, or change, the user's own choices.
    s.prefs_file = None;
    s.layout = Layout::Grid;
    s.list_thumbs = true;
    s.columns = DEFAULT_COLUMNS.to_vec();
}

/// A snapshot gets one frame, so decode the fixtures now instead of waiting for the loader.
fn decode_fixture(path: &Path, kind: Kind, side: u32) -> Option<Slot> {
    let decoded = match kind {
        Kind::Image => std::fs::read(path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| thumbs::decode(path, &bytes, side)),
        Kind::Video => thumbs::video_frame(path, side),
        Kind::Other => return None,
        // The loader raises every thumbnail tier to XLarge and caps a mosaic at 1024, so a folder
        // tile is at least 512 px even when the grid asks for a 256 px slot.
        Kind::Folder => {
            let side = side.clamp(Tier::XLarge as u32, 1024);
            loader::folder_thumbnail(
                path,
                side,
                &|_: &Path, _: i64, _: Tier| None,
                // Fixtures are tiny, so reading a whole sample here is safe; the app never does.
                &|sample: &Path| {
                    std::fs::read(sample)
                        .ok()
                        .and_then(|bytes| thumbs::decode(sample, &bytes, side).ok())
                },
            )
        }
    };
    Some(match decoded {
        Ok((w, h, rgba)) => Slot::Ready(rune::Pixels::from_rgba(w, h, rgba)),
        Err(why) => Slot::Failed(why.into()),
    })
}

/// The side length `want` stands for.
fn want_side(want: Want) -> u32 {
    match want {
        Want::Thumb(tier) => tier as u32,
        Want::Px(px) => px,
    }
}

/// Fills one fixture's slot for `want` so a one-frame snapshot is never blank.
fn preload_one(s: &mut State, at: usize, want: Want) {
    let entry = &s.entries[at];
    let key = (entry.path.clone(), want);
    if let Some(slot) = decode_fixture(&entry.path, entry.kind, want_side(want)) {
        s.slots.insert(key, slot);
    }
}

/// Fills every fixture's slot for the screen so a one-frame snapshot is never blank.
fn preload_scene(s: &mut State, want: Want) {
    for at in 0..s.entries.len() {
        preload_one(s, at, want);
    }
}

/// The entry index the viewer draws, when there is one.
fn selected_index(s: &State) -> Option<usize> {
    (!s.entries.is_empty()).then(|| s.selected.min(s.entries.len() - 1))
}

/// The selected fixture and its two neighbours at `want`, the windows `State::jobs` asks for
/// in the viewer.
fn preload_viewer(s: &mut State, want: Want) {
    let Some(current) = selected_index(s) else {
        return;
    };
    let at = [
        Some(current),
        s.neighbour(current, -1),
        s.neighbour(current, 1),
    ];
    for index in at.into_iter().flatten() {
        preload_one(s, index, want);
    }
}

/// Only the selected fixture, for the full-size window a zoomed viewer asks for.
fn preload_selected(s: &mut State, want: Want) {
    if let Some(current) = selected_index(s) {
        preload_one(s, current, want);
    }
}

/// The same want `State::jobs` asks for in the viewer, before its first layout.
fn viewer_want(s: &State) -> Want {
    let longest = s.win[0].max(s.win[1]);
    Want::Px(((longest * s.scale).ceil() as u32).max(1))
}

fn scene_grid(s: &mut State) {
    fill_from_disk(s, fixtures());
    let want = zoom::want_for(s.cell, s.scale);
    preload_scene(s, want);
}

fn scene_grid_large(s: &mut State) {
    scene_grid(s);
    s.cell = zoom::DEFAULT_CELL * 1.6;
    let want = zoom::want_for(s.cell, s.scale);
    preload_scene(s, want);
}

fn scene_viewer(s: &mut State) {
    fill_from_disk(s, fixtures());
    // The default window size, which is what the first layout will report.
    s.win = [1200.0, 800.0];
    if let Some(at) = s.entries.iter().position(|e| e.kind == Kind::Image) {
        s.selected = at;
        s.screen = Screen::Viewer;
    }
    let want = viewer_want(s);
    preload_viewer(s, want);
}

fn scene_viewer_zoomed(s: &mut State) {
    scene_viewer(s);
    s.view.zoom = 2.0;
    preload_selected(s, Want::Px(8192));
}

fn scene_confirm_delete(s: &mut State) {
    scene_grid(s);
    s.confirm_delete = s.entries.first().map(|entry| vec![entry.path.clone()]);
}

fn scene_empty(s: &mut State) {
    scene_grid(s);
    // The window sends Rescan when it gains focus, so point at a folder that is really empty.
    s.dir = empty_scene_dir();
    s.entries.clear();
    s.subdirs.clear();
    s.selected = 0;
    s.visible = 0..0;
    s.slots.clear();
}

fn scene_grid_folders(s: &mut State) {
    fill_from_disk(s, albums());
    let want = zoom::want_for(s.cell, s.scale);
    preload_scene(s, want);
}

fn scene_grid_folders_hidden(s: &mut State) {
    scene_grid_folders(s);
    s.show_folders = false;
    let (folders, files) =
        fsmodel::list_full(&s.dir, s.sort).expect("the albums folder is readable");
    s.subdirs = folders.iter().map(|e| e.path.to_path_buf()).collect();
    s.entries = fsmodel::shown_entries(false, folders, files);
    s.selected = 0;
    // A hidden folder tile keeps no mosaic, so drop the slots the folders left behind.
    let shown = &s.entries;
    s.slots
        .retain(|(path, _), _| shown.iter().any(|entry| &entry.path == path));
}

/// The `grid` scene with three files marked, so a snapshot shows the mark rings.
fn scene_grid_marks(s: &mut State) {
    scene_grid(s);
    let mut tx = Tx::default();
    let files: Vec<usize> = s
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.kind != Kind::Folder)
        .map(|(at, _)| at)
        .take(3)
        .collect();
    for at in files {
        s.apply(Action::ToggleMark(at), &mut tx);
    }
}

/// The `grid` scene with the tile menu open on the third entry.
fn scene_context_menu(s: &mut State) {
    scene_grid(s);
    // A scene builds before the first layout, so it must say the window size itself, or
    // `menu_origin` clamps the menu into the corner of a zero-sized window.
    s.win = [1200.0, 800.0];
    let mut tx = Tx::default();
    s.apply(Action::OpenMenu(2, [300.0, 240.0]), &mut tx);
}

/// A folder made for `explorer-showcase`: two albums to draw mosaics and five loose photos, so
/// one window shows folder tiles, marks, the tile menu and the status bar together.
fn showcase_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("fondly-photos");
    let _ = std::fs::remove_dir_all(&dir);
    let copies = [
        ("trip/01.jpg", "gradient.jpg"),
        ("trip/02.jpg", "orientation6.jpg"),
        ("trip/03.png", "gradient.png"),
        ("trip/04.webp", "gradient.webp"),
        ("trip/05.jpg", "heic-named.jpg"),
        ("family/01.jpg", "embedded-preview.jpg"),
        ("gradient.webp", "gradient.webp"),
        ("heic-named.jpg", "heic-named.jpg"),
        ("truncated.jpg", "truncated.jpg"),
        ("one-keyframe.mp4", "one-keyframe.mp4"),
        ("empty.jpg", "empty.jpg"),
    ];
    for (to, from) in copies {
        let path = dir.join(to);
        std::fs::create_dir_all(path.parent().expect("a file has a folder"))
            .expect("create a showcase folder");
        std::fs::copy(fixtures().join(from), &path).expect("copy a fixture");
    }
    dir
}

/// The grid at its fullest: folder tiles with mosaics, two marked photos, the tile menu open
/// and the status bar counting everything.
fn scene_explorer_showcase(s: &mut State) {
    fill_from_disk(s, showcase_dir());
    // A scene builds before the first layout, so it must say the window size itself.
    s.win = [1200.0, 800.0];
    let want = zoom::want_for(s.cell, s.scale);
    preload_scene(s, want);
    let mut tx = Tx::default();
    for name in ["gradient.webp", "heic-named.jpg", "one-keyframe.mp4"] {
        if let Some(at) = s.entries.iter().position(|entry| &*entry.name == name) {
            s.apply(Action::ToggleMark(at), &mut tx);
        }
    }
    // The menu opens on a file, so it shows both rows, and sits clear of the marked tiles.
    if let Some(at) = s.entries.iter().position(|entry| &*entry.name == "truncated.jpg") {
        s.apply(Action::OpenMenu(at, [880.0, 430.0]), &mut tx);
    }
}

fn scene_list(s: &mut State) {
    fill_from_disk(s, showcase_dir());
    std::fs::write(s.dir.join("notes.md"), "notes").expect("write a showcase file");
    std::fs::write(s.dir.join("cards.zip"), [0u8; 4096]).expect("write a showcase file");
    let dir = s.dir.clone();
    fill_from_disk(s, dir);
    s.win = [1200.0, 800.0];
    s.layout = Layout::List;
    s.columns.extend([Column::Length, Column::Items]);
    preload_scene(s, Want::Thumb(Tier::Normal));
}

fn scene_list_plain(s: &mut State) {
    scene_list(s);
    s.columns = DEFAULT_COLUMNS.to_vec();
    s.list_thumbs = false;
}

fn scene_new_file(s: &mut State) {
    scene_grid(s);
    s.name_edit = rune::TextEdit::new("notes.md");
    s.naming = Some(Naming {
        kind: NewKind::File,
        error: None,
    });
}

/// A picker as an app would ask for it. Nothing accepts in a snapshot, so `out` is never written.
fn scene_pick(s: &mut State, mode: PickMode) {
    scene_list(s);
    s.columns = DEFAULT_COLUMNS.to_vec();
    let save = mode == PickMode::Save;
    pick_state::begin(
        s,
        Pick {
            mode,
            multiple: !save,
            out: s.dir.join("answer"),
            dir: Some(s.dir.clone()),
            name: if save { "cards-1.0.0.zip" } else { "" }.to_string(),
            title: if save { "Save" } else { "Open" }.to_string(),
            accept: if save { "Save" } else { "Open" }.to_string(),
            filters: vec![pick::Filter {
                label: "All files".to_string(),
                globs: vec!["*".to_string()],
            }],
            filter: Some(0),
            overwrite: None,
        },
    );
}

fn scene_pick_open(s: &mut State) {
    scene_pick(s, PickMode::Open);
}

fn scene_pick_save(s: &mut State) {
    scene_pick(s, PickMode::Save);
}

type Scene = (&'static str, fn(&mut State));

static SCENES: &[Scene] = &[
    ("grid", scene_grid),
    ("grid-large", scene_grid_large),
    ("viewer", scene_viewer),
    ("viewer-zoomed", scene_viewer_zoomed),
    ("confirm-delete", scene_confirm_delete),
    ("empty", scene_empty),
    ("grid-folders", scene_grid_folders),
    ("grid-folders-hidden", scene_grid_folders_hidden),
    ("grid-marks", scene_grid_marks),
    ("context-menu", scene_context_menu),
    ("explorer-showcase", scene_explorer_showcase),
    ("list", scene_list),
    ("list-plain", scene_list_plain),
    ("new-file", scene_new_file),
    ("pick-open", scene_pick_open),
    ("pick-save", scene_pick_save),
];

fn scenes() -> &'static [Scene] {
    SCENES
}

#[cfg(test)]
mod tests {
    use super::*;
    use fondly::loader::Outcome;
    use fondly::state::State;
    use fondly::types::{Kind, Screen};
    use rune::{Env, Runtime};
    use std::path::{Path, PathBuf};

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
    }

    #[test]
    fn args_without_a_path_open_the_current_folder() {
        let mode = parse_args(Vec::new()).unwrap();
        assert_eq!(
            mode,
            Mode::Open {
                path: None,
                rune_args: Vec::new()
            }
        );
    }

    #[test]
    fn args_take_one_path() {
        let mode = parse_args(vec!["/tmp/photos".into()]).unwrap();
        assert_eq!(
            mode,
            Mode::Open {
                path: Some(PathBuf::from("/tmp/photos")),
                rune_args: Vec::new()
            }
        );
    }

    #[test]
    fn rune_flags_are_passed_through_untouched() {
        let flags = vec![
            "--snap".to_string(),
            "grid.png".to_string(),
            "--scene".to_string(),
            "grid".to_string(),
        ];
        let mode = parse_args(flags.clone()).unwrap();
        assert_eq!(
            mode,
            Mode::Open {
                path: None,
                rune_args: flags
            }
        );
    }

    #[test]
    fn a_path_may_come_before_rune_flags() {
        let mode = parse_args(vec![
            "/tmp/photos".into(),
            "--snap".into(),
            "grid.png".into(),
        ])
        .unwrap();
        assert_eq!(
            mode,
            Mode::Open {
                path: Some(PathBuf::from("/tmp/photos")),
                rune_args: vec!["--snap".into(), "grid.png".into()]
            }
        );
    }

    #[test]
    fn cache_mode_takes_a_folder() {
        let mode = parse_args(vec!["--cache".into(), "/tmp/photos".into()]).unwrap();
        assert_eq!(
            mode,
            Mode::Cache {
                dir: PathBuf::from("/tmp/photos")
            }
        );
    }

    #[test]
    fn cache_mode_requires_a_folder() {
        assert!(parse_args(vec!["--cache".into()]).is_err());
    }

    #[test]
    fn cache_mode_rejects_a_path_next_to_it() {
        assert!(parse_args(vec!["/tmp/a".into(), "--cache".into(), "/tmp/b".into()]).is_err());
    }

    #[test]
    fn two_paths_are_an_error() {
        assert!(parse_args(vec!["/tmp/a".into(), "/tmp/b".into()]).is_err());
    }

    #[test]
    fn help_is_its_own_mode() {
        assert_eq!(parse_args(vec!["--help".into()]).unwrap(), Mode::Help);
    }

    #[test]
    fn cache_counts_keep_each_outcome_apart() {
        let mut counts = CacheCounts::default();
        counts.record(Path::new("/tmp/a.jpg"), Outcome::Made);
        counts.record(Path::new("/tmp/b.jpg"), Outcome::Cached);
        counts.record(Path::new("/tmp/c.jpg"), Outcome::Empty);
        counts.record(
            Path::new("/tmp/d.jpg"),
            Outcome::NoPreview("bad bytes".into()),
        );
        assert_eq!(counts.made, 1);
        assert_eq!(counts.cached, 1);
        assert_eq!(counts.empty, 1);
        assert_eq!(counts.no_preview.len(), 1);
        assert_eq!(counts.no_preview[0].0, PathBuf::from("/tmp/d.jpg"));
        assert_eq!(counts.no_preview[0].1, "bad bytes");
    }

    #[test]
    fn albums_fixture_has_four_folders_and_no_loose_photos() {
        let (folders, loose) = fsmodel::list_full(&albums(), Sort::DateDesc).unwrap();
        assert!(
            loose.is_empty(),
            "albums has no loose photos: {:?}",
            loose.iter().map(|e| &*e.name).collect::<Vec<_>>()
        );
        // Four albums hold photos and `none` is the fifth, with none to lend.
        let mut with_photos = Vec::new();
        for folder in &folders {
            let (_, photos) = fsmodel::list_full(&folder.path, Sort::DateDesc).unwrap();
            if !photos.is_empty() {
                with_photos.push((folder.name.to_string(), photos.len()));
            }
        }
        assert_eq!(
            with_photos,
            [
                ("five".to_string(), 5),
                ("one".to_string(), 1),
                ("pair".to_string(), 2),
                ("trio".to_string(), 3),
            ]
        );
        assert_eq!(folders.len(), 5);
    }

    #[test]
    fn albums_none_lists_no_photos() {
        let dir = albums().join("none");
        let image = loader::folder_thumbnail(&dir, 512, &|_, _, _| None, &|_| None);
        assert_eq!(image, Err("No photos".to_string()));
        let slot = decode_fixture(&dir, Kind::Folder, 512);
        let Some(Slot::Failed(why)) = slot else {
            panic!("a folder with no photos is not a tile image");
        };
        assert_eq!(&*why, "No photos");
    }

    #[test]
    fn albums_folder_scene_composes_mosaics() {
        let mut state = State::new(std::env::temp_dir());
        scene_grid_folders(&mut state);
        assert_eq!(state.screen, Screen::Grid);
        assert_eq!(state.dir, albums());
        let want = zoom::want_for(state.cell, state.scale);
        let folders: Vec<&Entry> = state
            .entries
            .iter()
            .filter(|e| e.kind == Kind::Folder)
            .collect();
        assert_eq!(folders.len(), 5, "five album tiles lead the grid");
        for entry in folders {
            match state.slots.get(&(entry.path.clone(), want)) {
                Some(Slot::Ready(pixels)) => {
                    assert_eq!(pixels.size(), (512, 512), "{} is a mosaic", entry.name);
                }
                Some(Slot::Failed(why)) => {
                    // The empty album is the only tile with no photos to show.
                    assert_eq!(&*entry.name, "none");
                    assert_eq!(&**why, "No photos");
                }
                None => panic!("{} has no slot", entry.name),
            }
        }
    }

    #[test]
    fn albums_hidden_scene_shows_no_folders() {
        let mut state = State::new(std::env::temp_dir());
        scene_grid_folders_hidden(&mut state);
        assert_eq!(state.dir, albums());
        assert!(!state.show_folders);
        assert!(state.entries.iter().all(|e| e.kind != Kind::Folder));
        // The albums folder holds nothing but folders, so hiding them leaves an empty grid.
        assert!(state.entries.is_empty());
    }

    #[test]
    fn startup_lists_the_fixtures_folder() {
        let start = startup(Some(&fixtures()), Sort::DateDesc).unwrap();
        assert_eq!(start.dir, fixtures());
        assert_eq!(start.root.as_deref(), Some(fixtures().as_path()));
        assert_eq!(start.file, None);
        assert_eq!(start.screen, Screen::Grid);
        assert!(start.entries.len() >= 9);
        assert!(start.entries.iter().all(|e| e.path.starts_with(fixtures())));
        assert!(start.subdirs.is_empty());
    }

    #[test]
    fn a_relative_folder_is_made_absolute_before_listing() {
        let start = startup(Some(Path::new("tests/fixtures")), Sort::DateDesc).unwrap();
        let absolute = std::fs::canonicalize("tests/fixtures").unwrap();
        assert!(start.dir.is_absolute());
        assert_eq!(start.dir, absolute);
        assert!(start.entries.iter().all(|e| e.path.starts_with(&absolute)));
    }

    #[test]
    fn a_relative_dot_at_home_is_never_deep() {
        let start = startup(Some(Path::new(".")), Sort::DateDesc).unwrap();
        assert!(start.dir.is_absolute());
        // `fondly .` in the home folder must not cache the whole home folder.
        assert!(!deep_enough(
            &start.dir,
            Some(&start.dir),
            &[],
            Some(&start.dir)
        ));
        assert!(!deep_enough(
            Path::new("/"),
            Some(Path::new("/")),
            &[],
            None
        ));
    }

    #[test]
    fn a_relative_file_keeps_its_name() {
        let start = startup(Some(Path::new("tests/fixtures/embedded-preview.jpg")), Sort::DateDesc).unwrap();
        assert!(start.dir.is_absolute());
        let file = start.file.expect("the given file");
        assert_eq!(file.file_name().unwrap(), "embedded-preview.jpg");
        assert_eq!(file, start.dir.join("embedded-preview.jpg"));
        assert_eq!(start.entries[start.selected].path.as_ref(), file.as_path());
    }

    #[test]
    fn startup_without_a_path_has_no_root() {
        let start = startup(None, Sort::DateDesc).unwrap();
        assert_eq!(start.root, None);
        assert_eq!(start.file, None);
        assert_eq!(start.screen, Screen::Grid);
    }

    #[test]
    fn startup_opens_a_file_in_its_folder() {
        let path = fixtures().join("embedded-preview.jpg");
        let start = startup(Some(&path), Sort::DateDesc).unwrap();
        assert_eq!(start.dir, fixtures());
        assert_eq!(start.root.as_deref(), Some(fixtures().as_path()));
        assert_eq!(start.file.as_deref(), Some(path.as_path()));
        assert_eq!(start.screen, Screen::Viewer);
        assert_eq!(start.entries[start.selected].path.as_ref(), path.as_path());
    }

    #[test]
    fn startup_rejects_a_missing_path() {
        let missing =
            std::env::temp_dir().join(format!("fondly-s7-missing-{}", std::process::id()));
        assert!(startup(Some(&missing), Sort::DateDesc).is_err());
    }

    #[test]
    fn deep_fill_only_starts_below_a_given_root_or_bookmark() {
        let home = Path::new("/tmp/someones-home");
        let root = Path::new("/tmp/photos");
        let below = Path::new("/tmp/photos/2024");
        assert!(deep_enough(below, Some(root), &[], Some(home)));
        assert!(deep_enough(root, Some(root), &[], Some(home)));
        assert!(!deep_enough(
            Path::new("/tmp/other"),
            Some(root),
            &[],
            Some(home)
        ));
        assert!(!deep_enough(home, Some(home), &[], Some(home)));
        assert!(!deep_enough(Path::new("/"), Some(root), &[], Some(home)));
        assert!(deep_enough(
            below,
            None,
            &[PathBuf::from("/tmp/photos")],
            Some(home)
        ));
    }

    #[test]
    fn explorer_scene_list_is_complete() {
        // The ten scenes the explorer plan lists, with its two new ones last.
        let names: Vec<&str> = scenes().iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            [
                "grid",
                "grid-large",
                "viewer",
                "viewer-zoomed",
                "confirm-delete",
                "empty",
                "grid-folders",
                "grid-folders-hidden",
                "grid-marks",
                "context-menu",
                "explorer-showcase",
                "list",
                "list-plain",
                "new-file",
                "pick-open",
                "pick-save"
            ]
        );
    }

    #[test]
    fn explorer_showcase_scene_shows_folders_marks_and_menu() {
        let mut state = State::new(std::env::temp_dir());
        scene_explorer_showcase(&mut state);
        assert_eq!(state.screen, Screen::Grid);
        assert_eq!(
            state.win,
            [1200.0, 800.0],
            "the scene leaves the window size at its default"
        );
        let folders = state
            .entries
            .iter()
            .filter(|entry| entry.kind == Kind::Folder)
            .count();
        assert_eq!(folders, 2, "two folder tiles lead the grid");
        assert_eq!(state.marked.len(), 3, "three files are marked");
        let menu = state.menu.expect("the tile menu is open");
        assert!(
            state.entries[menu.at].kind != Kind::Folder,
            "the menu is on a file, so it has two rows"
        );
        assert!(
            state
                .entries
                .iter()
                .any(|entry| entry.kind == Kind::Video),
            "a video tile shows the play badge"
        );
    }

    #[test]
    fn explorer_scene_marks_three_fixtures() {
        let mut state = State::new(std::env::temp_dir());
        scene_grid_marks(&mut state);
        assert_eq!(state.marked.len(), 3, "three files are marked");
        for path in &state.marked {
            assert!(path.starts_with(fixtures()), "{path:?} is not a fixture");
            let entry = state
                .entries
                .iter()
                .find(|entry| &entry.path == path)
                .expect("a marked file is listed");
            assert_ne!(entry.kind, Kind::Folder, "{} is a folder", entry.name);
        }
    }

    #[test]
    fn the_context_menu_scene_opens_inside_the_window() {
        let mut state = State::new(std::env::temp_dir());
        scene_context_menu(&mut state);
        // The scene names its window before any layout, so the menu is not clamped to a corner.
        assert_eq!(
            state.win,
            [1200.0, 800.0],
            "the scene leaves the window size at its default"
        );
        let mut rt = Runtime::new(state, view, (1200.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        // A `--snap` run reports window focus, which rescans the folder. The scene's menu
        // must still be open on the frame that is captured.
        rt.window_focus(true);
        rt.frame(1.0 / 60.0);
        let menu = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("menu-open"))
            .expect("the scene mounts no menu-open row");
        assert!(
            (menu.rect[2] - 168.0).abs() < 0.5,
            "menu width {}",
            menu.rect[2]
        );
        assert!((menu.rect[0] - 300.0).abs() < 1.0, "menu x {}", menu.rect[0]);
        assert!((menu.rect[1] - 240.0).abs() < 1.0, "menu y {}", menu.rect[1]);
    }

    #[test]
    fn the_grid_scene_uses_the_generated_fixtures() {
        let mut state = State::new(std::env::temp_dir());
        scene_grid(&mut state);
        assert_eq!(state.screen, Screen::Grid);
        assert_eq!(state.dir, fixtures());
        assert!(state.entries.len() >= 9);
        assert!(state.entries.iter().all(|e| e.path.starts_with(fixtures())));
        assert!(state.entries.iter().any(|e| e.kind == Kind::Video));
        assert_eq!(state.confirm_delete, None);
        assert_eq!(state.error, None);
    }

    #[test]
    fn the_grid_scene_loads_every_non_empty_image() {
        let mut state = State::new(std::env::temp_dir());
        scene_grid(&mut state);
        let want = zoom::want_for(state.cell, state.scale);
        for entry in &state.entries {
            if entry.kind == Kind::Image && entry.size > 0 {
                assert!(
                    state.slots.contains_key(&(entry.path.clone(), want)),
                    "{} has no slot",
                    entry.name
                );
            }
        }
    }

    #[test]
    fn the_viewer_scene_loads_the_want_the_viewer_asks_for() {
        let mut state = State::new(std::env::temp_dir());
        scene_viewer(&mut state);
        let want = viewer_want(&state);
        assert!(!state.entries.is_empty());
        // The selected photo and its two neighbours, exactly as the viewer asks for them.
        for (at, entry) in state.entries.iter().enumerate() {
            let near = at == state.selected
                || [-1, 1].map(|step| state.neighbour(state.selected, step)).contains(&Some(at));
            assert_eq!(
                state.slots.contains_key(&(entry.path.clone(), want)),
                near,
                "{} at {at} must {}have a viewer slot",
                entry.name,
                if near { "" } else { "not " }
            );
        }
    }

    #[test]
    fn the_zoomed_viewer_scene_decodes_only_the_selected_photo_full_size() {
        let mut state = State::new(std::env::temp_dir());
        scene_viewer_zoomed(&mut state);
        assert!(!state.entries.is_empty());
        // One 8192 window for the selected photo, never for every fixture.
        for (at, entry) in state.entries.iter().enumerate() {
            assert_eq!(
                state
                    .slots
                    .contains_key(&(entry.path.clone(), Want::Px(8192))),
                at == state.selected,
                "{} at {at}: only the selected photo may be decoded at 8192",
                entry.name
            );
        }
    }

    #[test]
    fn the_confirm_dialog_names_the_file_not_the_folder() {
        let path = fixtures().join("embedded-preview.jpg");
        assert_eq!(file_label(&path), "embedded-preview.jpg");
        assert_eq!(file_label(Path::new("/")), "/");
    }

    #[test]
    fn the_large_grid_scene_has_bigger_cells() {
        let mut state = State::new(std::env::temp_dir());
        scene_grid_large(&mut state);
        assert!(state.cell > fondly::zoom::DEFAULT_CELL);
    }

    #[test]
    fn the_viewer_scenes_show_a_photo() {
        let mut viewer = State::new(std::env::temp_dir());
        scene_viewer(&mut viewer);
        assert_eq!(viewer.screen, Screen::Viewer);
        assert_eq!(viewer.entries[viewer.selected].kind, Kind::Image);

        let mut zoomed = State::new(std::env::temp_dir());
        scene_viewer_zoomed(&mut zoomed);
        assert_eq!(zoomed.screen, Screen::Viewer);
        assert!(zoomed.view.zoom > 1.0);
    }

    #[test]
    fn the_confirm_scene_asks_about_a_fixture() {
        let mut state = State::new(std::env::temp_dir());
        scene_confirm_delete(&mut state);
        assert_eq!(state.screen, Screen::Grid);
        let paths = state.confirm_delete.as_ref().expect("a file to delete");
        let path = paths.first().expect("a file to delete");
        assert!(path.starts_with(fixtures()));
    }

    #[test]
    fn the_empty_scene_has_no_entries() {
        let mut state = State::new(std::env::temp_dir());
        scene_empty(&mut state);
        assert!(state.dir.starts_with(std::env::temp_dir()));
        assert_ne!(state.dir, fixtures());
        assert!(state.entries.is_empty());
        assert!(state.subdirs.is_empty());
    }

    #[test]
    fn the_empty_scene_stays_empty_when_the_window_rescans() {
        let mut state = State::new(std::env::temp_dir());
        scene_empty(&mut state);
        // A window focus sends Rescan, which lists `dir` again.
        let mut tx = Tx::default();
        state.apply(Action::Rescan, &mut tx);
        assert!(
            state.entries.is_empty(),
            "{:?}",
            state
                .entries
                .iter()
                .map(|e| e.name.as_ref())
                .collect::<Vec<_>>()
        );
        assert_eq!(state.entries.len(), 0);
    }

    #[test]
    fn every_scene_shows_made_up_bookmarks() {
        for (name, scene) in scenes() {
            let mut state = State::new(std::env::temp_dir());
            scene(&mut state);
            let labels: Vec<&str> = state
                .bookmarks
                .iter()
                .map(|(label, _)| label.as_str())
                .collect();
            assert_eq!(labels, ["Photos", "Trips"], "scene {name}");
            assert!(
                state
                    .bookmarks
                    .iter()
                    .all(|(_, folder)| folder.starts_with(fixtures())),
                "scene {name}"
            );
        }
    }

    #[test]
    fn a_missing_bookmark_is_dropped_without_touching_the_scene_ones() {
        let mut state = State::new(std::env::temp_dir());
        state.bookmarks = scene_bookmarks();
        let dead = std::env::temp_dir().join("fondly-bookmark-that-is-gone");
        state.bookmarks.push(("Gone".into(), dead.clone()));
        forget_bookmark(&mut state, &dead);
        assert_eq!(state.bookmarks, scene_bookmarks());
    }

    #[test]
    fn missing_dir_falls_back() {
        let home = std::env::temp_dir().join(format!("fondly-pick-home-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let gone = home.join("gone");
        assert_eq!(pick_dir(Some(&gone), &home), home, "no Downloads folder yet");
        std::fs::create_dir_all(home.join("Downloads")).unwrap();
        assert_eq!(pick_dir(Some(&gone), &home), home.join("Downloads"));
        assert_eq!(pick_dir(None, &home), home.join("Downloads"));
        assert_eq!(pick_dir(Some(&home), &home), home);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
