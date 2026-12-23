# Fondly as the system file picker

Status: approved 2026-12-23. Owner: Kevin. Worker prompt: `prompts/file-picker-card.md`. Kevin approved
launching all 14 workers in parallel.

## Context

Kevin wants the Open and Save dialogs in Chrome and other apps to look and work like Fondly
instead of the GTK dialog. Fondly must therefore show every file type, not only photos, and must
be able to create a named file of any type (`.txt`, `.md`, no extension) or a named folder. Several
files must be selectable as in Windows Explorer: a box dragged from empty space, a checkbox on each
file, and `Ctrl`+click. This applies to the picker and the normal window.

**Outcome:** Chrome's "Save as" and "Upload" open a floating Fondly window. It returns the chosen
path to Chrome. If Fondly crashes, the old GTK dialog opens instead.

Files must also show as a list with details, with thumbnails that can be turned on or off and column
headers that sort.

### Facts checked on 2026-12-23

| Fact | Evidence |
|---|---|
| Chromium builds with D-Bus use the portal dialog. It needs FileChooser version 3 or later | Current `shell_dialog_linux.cc` and `select_file_dialog_linux_portal.cc` on Chromium `main` |
| This machine's portal reports FileChooser version 3 | `busctl --user introspect org.freedesktop.portal.Desktop …` |
| The GTK backend handles FileChooser today, as a "last-resort fallback" because i3 has no `portals.conf` | `journalctl --user -u xdg-desktop-portal` |
| Backend descriptions (`*.portal`) load only from `/usr/share/xdg-desktop-portal/portals`. Which backend to use is read from `~/.config` | Strings in `/usr/libexec/xdg-desktop-portal` 1.18.4; `man portals.conf` |
| System Python has `dbus-python` and `GLib`. `dbus-run-session`, `Xvfb` and `xdotool` are installed | Import test and `which` |
| Fondly hides non-media files and dotfiles | `kind_of` and `list_full` in `src/fsmodel.rs` |
| Branch `night/2026-12-22-explorer-features` is 33 commits ahead of `main`, 0 behind | `git log` |
| `Ctrl`+click and `Shift`+click marks exist, but a click on A then `Ctrl`+click on B marks only B | `toggle_mark` in `src/state.rs`; `clears_marked` drops marks on `Select` |
| There is no drag selection | No `on_drag` on tiles or the grid in `src/ui/grid.rs` |
| GIMP 2.10 links GTK2 and calls `gtk_file_chooser_dialog_new` directly, so it never asks the portal | `ldd`, `objdump -T` |

Not verified yet: that the installed Chrome build behaves as Chromium `main` does. The
live check at the end proves it.

### Scope

- **In:** Chrome, Electron apps, snaps and any other app that asks the portal.
- **Out:** dragging files out into another app, GIMP (Kevin chose to skip it), other apps that draw their own dialog, Print and
  AppChooser dialogs, renaming, copying and moving files.
- **Rule change:** `README.md` says Fondly never writes inside a photo folder. It becomes: "Fondly
  writes in a folder only when you create a file or folder, or confirm a move to Trash. It never
  overwrites a file." The app that asked for a Save writes that file, not Fondly.

## Design

```
Chrome -> xdg-desktop-portal -> fondly-portal (Python, D-Bus) -> fondly --pick … (window)
                                     | Fondly fails                    | writes result file
                                     v                                 v
                              GTK backend dialog                 uris back to Chrome
```

- **The bridge is a small Python D-Bus service.** Fondly gains no D-Bus or async dependency, and
  a picker crash cannot take the service down.
- **Result goes to a file, not stdout,** so library log lines cannot corrupt it. File present:
  accepted. Exit 0 with no file: cancelled. Any other exit with no file: forward to GTK.
- **Every file is a tile.** Non-media files use a new `Kind::Other`, drawn as a plain tile with the
  extension in large text. They sort among the media.
- **`fsmodel::list` stays media-only,** because folder mosaics call it. The grid uses `list_full`.

### Command contract

```
fondly --pick open|save|dir --out FILE [--multiple] [--dir DIR] [--name NAME]
       [--title TEXT] [--accept TEXT] [--filter 'LABEL<TAB>GLOB;GLOB']... [--filter-index N]
```

`--out` holds: line 1 is the chosen filter index, or `-`; then a newline; then the absolute paths,
each ended by a NUL byte. It is written to `FILE.tmp`, then renamed.

### Picker behaviour

| Input | Open | Save | Dir |
|---|---|---|---|
| Double-click or `Enter` on a folder | Enter it | Enter it | Enter it |
| Double-click or `Enter` on a file | Accept | Copy its name into the name field | Files are hidden |
| Accept button, `Ctrl+Enter` | Marked files, else the selected file | Folder + name; asks before replacing | Selected folder, else the current folder |
| `Space` on a photo | Preview in the viewer; `Esc` returns | Same | n/a |
| `Esc` in the grid, Cancel, closing the window | Cancel | Cancel | Cancel |

**Selecting several files**, in the normal window and in the picker with `--multiple`:

| Input | Result |
|---|---|
| Drag from empty space: a gap, the side margin, or below the last row | Draws a translucent box; every file it touches is marked, live |
| Drag that starts on a tile | No box; it stays a click |
| Click empty space | Clears the marks |
| Click a file's checkbox | Marks or unmarks that file and keeps the others |
| `Ctrl`+drag | Adds the box to the marks already there |
| Click A, then `Ctrl`+click B, C | A, B and C are marked; `Ctrl`+click again unmarks |
| `Shift`+click | Marks the range (unchanged) |
| `Esc` during a drag | Restores the marks from before the drag |

Without `--multiple`, the app accepts one file only, so there are no checkboxes or
drag box, and `Ctrl`+click selects one file. Delete is disabled in the picker. The bottom
bar holds the name field (Save only), the filter button, Cancel and the accept button. In Save the
name field has focus and its stem is selected.

**List view.** Rows with five columns, in this order: **Name**, **Ext**, **Modified**, **Created**,
**Size**. Folders come first.

Two more columns start off: **Length** (video and audio duration, `12:34` or `1:02:03`) and
**Items** (how many visible files and folders a folder holds). Right-click the header for a menu that
turns any column except Name on or off. Length and Items do not sort, because sorting would mean
reading every file in the folder first; their headers are muted.

| Control | Result |
|---|---|
| **List / Grid** button, `Ctrl+1` list, `Ctrl+2` grid | Switches the view; the selection stays |
| **Thumbnails** button, `Ctrl+T`, list only | On: 48 pt rows with a photo or video preview. Off: 28 pt rows with a small type icon, and no preview work |
| Click a column header | Sorts by it; a second click flips it. `▴` or `▾` marks the active column |

The picker starts in the list with thumbnails on. The normal window starts in the grid. Each
remembers its last view, thumbnail, sort and column choices in `$XDG_STATE_HOME/fondly/` (default
`~/.local/state/fondly/`), because every picker is a new process.

**Keys added everywhere:** `Ctrl+N` new file, `Ctrl+Shift+N` new folder, `Ctrl+H` show hidden files.

## Prior art

| Source | Borrow | Avoid |
|---|---|---|
| `boydaihungst/xdg-desktop-portal-termfilechooser` | A backend that runs an external picker and reads a result file | Using it directly: it is a C build with a terminal-first wrapper and no GTK fallback |
| `ashpd` `src/backend/file_chooser.rs` | Method and option names | The crate: it brings zbus and an async runtime into Fondly |
| `xdg-desktop-portal-gtk` (installed) | Fallback target, and the behaviour to match | Its UI |

Read for interface shape only. No code is copied, so no licence applies.

## Rules for every card

- Each card runs in its own worktree and branch, `swarm/<ID>`, made from the contracts commit.
- Edit only the card's files. No two cards share a file. The shared files (`src/types.rs`,
  `src/state.rs`, `src/keys.rs`, `src/main.rs`, `src/lib.rs`, `src/ui/mod.rs`, `src/ui/grid.rs`,
  `Cargo.toml`, `Cargo.lock`) belong to the orchestrator. If one must change, stop and report the
  exact change.
- Where a card below describes state fields, keys, top-bar buttons, scenes or anything else in a shared
  file, `contracts` has already added it. The text is there so you know how it behaves.
- **The stub in your file is the exact contract.** It is newer than the card text: where names,
  arguments or types differ, keep the stub's. Replace its body, not its signature. You may add private
  helpers. `src/state.rs` shows every field and how each action calls your functions.
- Other cards' functions are stubs in your worktree. A listed test that needs one is still written,
  marked `#[ignore = "needs <ID>"]`. The orchestrator removes the mark after the merge.
- Done-checks in a worktree cover the card's own module: `cargo test <module>`. Full test runs,
  clippy and snapshot scenes belong to the orchestrator at merge. Where a card's done-check below
  says more than that, the extra part is the orchestrator's.
- Look up Rune calls with `grep -n` in `docs/api-index.md` of the pinned checkout,
  `~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/893e5b5`. The text field pattern is
  `examples/launcher/src/views.rs:138` (`text_input(..).key(..).single_line().on_edit(..)`).
- Tests use temporary folders. Never open a window on the desktop.
- Existing tests stay green. Change one only when it asserts that non-media files are hidden, and
  name it in the report.
- Run cargo as `CARGO_BUILD_JOBS=2 nice cargo …`.

## Cards

**Orchestrator:** Claude Opus at `low` effort. It writes the contracts, launches, reviews, merges and
reports. **Workers:** 14 `opendesign/deepseek-v4.1-flash-eco` processes, one per card, started
together after the contracts commit.

| # | ID | Files it owns | Stubs it needs (tests ignored until merge) |
|---|---|---|---|
| 0 | `contracts` (orchestrator) | The shared files, plus a stub of every new Rust module below | none |
| 1 | `other-kind` | `src/fsmodel.rs`, `src/loader.rs` | `list-core` |
| 2 | `other-tiles` | `src/ui/tile.rs`, `src/ui/viewer.rs` | none |
| 3 | `multi-select` | `src/marquee.rs`, `src/ui/select.rs` | none |
| 4 | `list-core` | `src/listing.rs`, `src/sorting.rs`, `src/details.rs` | none |
| 5 | `list-ui` | `src/ui/list.rs` | `multi-select`, `list-core`, `other-tiles` |
| 6 | `new-item-core` | `src/naming.rs` | `other-kind` |
| 7 | `new-item-ui` | `src/ui/naming.rs` | `new-item-core` |
| 8 | `pick-core` | `src/pick.rs` | none |
| 9 | `pick-state` | `src/pick_state.rs` | `pick-core`, `new-item-core` |
| 10 | `pick-ui` | `src/ui/pickbar.rs` | `pick-core`, `pick-state` |
| 11 | `portal-bridge` | `packaging/fondly-portal`, `scripts/test_fondly_portal.py` | none; uses a stub picker |
| 12 | `portal-install` | `packaging/fondly.portal`, `packaging/fondly-portal.service.in`, `scripts/install.sh`, `README.md` | none |
| 13 | `desktop-config` | In a `linux-config` worktree: `dot_config/xdg-desktop-portal/i3-portals.conf`, `dot_config/i3/config.tmpl` | none |
| 14 | `portal-e2e` | `scripts/test_portal_chain.py` | `portal-bridge`, `portal-install` |

### Launch and merge

1. The orchestrator creates `feat/file-picker` from `night/2026-12-22-explorer-features`, does card
   0 and commits it. The contracts commit must pass `cargo test` and
   `cargo clippy -- -D warnings` before any worker starts.
2. Create 13 Fondly worktrees, `git worktree add .worktrees/<ID> -b swarm/<ID>`, and one in
   `linux-config`. Copy the built `target/debug` into each Rust worktree, so dependencies are not
   built again.
3. Start all 14 workers at once. This is above the `xqc-swarm` cap of 10 because Kevin asked for 14.
   This machine has 12 cores: on a 429, repeated connection resets, or a 1-minute load above 12,
   let running workers finish and hold further launches and retries to 5 at a time.
4. A worker that stops early gets one retry with the failure in `{{NOTE}}`. After that, the
   orchestrator finishes the card.
5. Merge into `feat/file-picker` one branch at a time: 4, 1, 2, 3, 5, 6, 7, 8, 9, 10, 11, 12, 14.
   Read each diff, reject edits outside the card's files, remove the `ignore` marks that are now
   satisfied, then run the full tests and clippy.
6. After the last merge, no `#[ignore = "needs` line is left. Take the snapshot scenes and look at
   each picture. Remove the worktrees and `swarm/*` branches.
7. Card 13 merges into `linux-config` `main` last, following **Going live**.

### 0. `contracts` (orchestrator)

- **Goal:** every shared file is final, so 14 cards never touch the same file.
- `src/types.rs`: `Kind::Other`; `Entry.created`; the new `Sort` and `SortKey` values; every new
  `Action`: `ToggleCheck`, `ClearMarks`, `SetLayout`, `ToggleThumbs`, `ToggleColumn`, `AskNew`, `ConfirmNew`,
  `CancelNew`, `ToggleHidden`, `PickAccept`, `PickCancel`, `PickOverwrite`, `PickFilter`,
  `PickPreview`.
- `src/state.rs`: the new fields, including `columns` and `details`; `neighbour` and viewer skipping, with their tests; `jobs()` rules
  for `Other` and for the list; the `Ctrl`+click fix. Each new action's arm is one call into the
  owning module, such as `naming::confirm(self, tx)` or `pick_state::accept(self, tx)`.
- `src/keys.rs`: all new keys, and the rules for the open name dialog and the `pick-name` field.
- `src/main.rs`: `--pick` parsing through `pick::parse`, `startup()` with `list_full`, the picker
  window, the dialogs over the screen, and every new snapshot scene.
- `src/ui/grid.rs`: calls to `tile::art`, `select::checkbox`, `select::wrap`, `list::view` and
  `pickbar::view`; the new top-bar buttons; `tile_events(el, i)`, the press, double-click and menu
  handlers that tiles and rows share. Tile drawing moves to `src/ui/tile.rs`.
- `src/sorting.rs`: the sort code moved out of `fsmodel.rs`, with today's behaviour.
- **Stubs:** every quoted signature exists, compiles and returns an inert value: an empty list,
  `false`, an empty element, or `Err("not built yet")`. No `todo!()`, so existing tests still run.
- Any signature the cards leave open is fixed here and written into this plan in the same commit.
- **Done-check:** `cargo test` prints `0 failed` and `cargo clippy -- -D warnings` exits 0.
- **Commit:** `feat: add file picker contracts`
- **Settled here:** both name fields are `rune::TextEdit` values in `State` (`name_edit`, `pick_name`),
  so `Naming` holds only `kind` and `error`. `marquee::Geo` carries the layout a drag needs, for tiles
  and rows. `PickKeep` closes the replace question. `OpenColumnMenu` opens the header menu that
  `list::column_menu` draws. `details::Worker` is the background thread and `details::wanted` is its
  testable half. Tiles and rows are a Rune `hover_group`, so a checkbox shows on hover with
  `group_opacity`. The picker's tile menu has no Trash row.

### 1. `other-kind`

- **Goal:** `list_full` returns every regular file.
- **Contract:** `list_full` gives `Kind::Other` to files that `kind_of` does
  not know. `list` keeps its signature and drops `Kind::Other`. Add
  `pub fn list_with(dir: &Path, sort: Sort, hidden: bool) -> io::Result<(Vec<Entry>, Vec<Entry>)>`;
  `list_full(dir, sort)` calls it with `false`. Both order results through `sorting::sort_files` and
  `sorting::sort_folders`. Fill `Entry.created` from `Metadata::created()`.
- **Loader:** the job queue drops `Other`; the `Walk` match returns `false` for it, as for `Folder`.
- **RED tests:** `list_full_shows_every_file_type` (`a.jpg`, `b.zip`, `c.md`, `Makefile`),
  `list_stays_media_only`, `hidden_files_show_only_when_asked`, `created_date_is_read`,
  `the_queue_drops_other_files`.
- **Done-check:** `cargo test --lib` prints `0 failed`.
- **Commit:** `feat: list every file type`

### 2. `other-tiles`

- **Goal:** a non-media file has a readable tile, and the viewer passes over it.
- **Contract:** `pub fn ext_label(name: &str) -> String` in `src/ui/tile.rs`: the uppercase extension, at
  most 5 characters, or `FILE` when there is none. The tile draws it centred in `theme::muted()`.
  `tile_error` never reports an empty `Other` file as an error. Viewer peeks use
  `State::neighbour`.
- **RED tests:** `ext_label_cases` (`a.md` gives `MD`, `Makefile` gives `FILE`, `.env` gives `FILE`,
  `x.numbers` gives `NUMBE`), `empty_text_file_is_not_an_error`,
  `peeks_skip_other_files`.
- **Done-check:** `cargo test` prints `0 failed` for every target.
- **Commit:** `feat(ui): draw tiles for every file type`

### 3. `multi-select`

- **Goal:** a drag box, checkboxes and `Ctrl`+click select several files, as in the table above.
- **Contract**, in `src/marquee.rs`; the UI parts go in `src/ui/select.rs`. Points are grid content points, before scrolling:
  ```rust
  pub struct Marquee { pub from: [f32; 2], pub to: [f32; 2], pub base: Vec<Arc<Path>> }
  /// Indices of tiles the box touches. `size` is the tile's width and height.
  pub fn hits(from: [f32; 2], to: [f32; 2], cols: usize, size: [f32; 2], gap: f32, len: usize) -> Vec<usize>;
  ```
  `hits` works out the row and column range by arithmetic, so off-screen tiles count and 5,000 files
  stay fast.
- **State** (the field exists already): `marquee: Option<Marquee>`. Functions on `&mut State`, in
  `src/marquee.rs`, `drag_begin(at, add: bool)`, `drag_to(at)` and
  `drag_end(escaped: bool)`. `base` holds the old marks when `Ctrl` is held, else nothing. Marks are
  `base` plus the files hit; folders are never marked. The last file hit becomes `selected`. Keep
  the marks from before the drag, to restore them when `escaped` is true.
- **`Ctrl`+click fix** (done in `contracts`; test it here): add `picked: bool`, set by a plain `Select` and cleared by a folder change.
  When `toggle_mark` runs with no marks and `picked` is true, it first marks the selected file. The
  tile selected by default when a folder opens is never added.
- **Drag box UI:** `El::on_drag` goes on one content wrapper inside the scroll view, never on tiles.
  Tiles keep their own press, so only empty space starts a box. The wrapper is at least as tall as
  the viewport, so the space below the last row works, and has a 24 pt margin on both sides, so a
  full grid still has a place to start. `grid_width` and the column count allow for the margin.
  Subtract the wrapper's padding from `drag.x` and `drag.y` to get content points. Start after 4 pt
  of travel; a shorter press clears the marks and closes the menu. Read `Ctrl` from
  `drag.press_mods`. Each move reveals the tile nearest the pointer, so dragging past an edge
  scrolls. Draw the box above the tiles: 1 pt `accent()` border, `accent().alpha(0.15)` fill.
- **Checkbox UI:** 20 pt, top left of each file tile, key `check-<index>`, role `checkbox`, label
  "Select NAME". It shows on hover, and on every file once any file is marked. Marked: `accent()`
  fill with a tick. Unmarked: `bg().alpha(0.6)` fill with a `border()` outline. A press applies
  `ToggleCheck(i)` and must not also press the tile. It does not trigger the `picked` rule, because
  it acts on that file only. Folders have
  no checkbox.
- **RED tests:** `hits_cases` (one tile, a gap only, reversed corners, last short row, past the end),
  `dragging_marks_every_file_in_the_box`, `ctrl_drag_adds_to_the_marks`,
  `escape_restores_the_old_marks`, `folders_are_not_marked_by_a_drag`,
  `click_then_ctrl_click_marks_both`, `the_default_selection_is_not_added`,
  `a_drag_from_a_tile_draws_no_box`,
  `a_drag_below_the_last_row_draws_a_box`, `clicking_empty_space_clears_the_marks`,
  `checkbox_marks_without_clearing_others`, `folders_have_no_checkbox`, `double_click_still_opens`.
- **Done-check:** `cargo test` prints `0 failed` for every target.
- **Commit:** `feat: select files with a drag box`

### 4. `list-core`

- **Goal:** the data the list needs, with no UI.
- **Contract**, in `src/listing.rs`:
  ```rust
  #[derive(Clone, Copy, PartialEq, Eq, Debug)]
  pub enum Layout { Grid, List }
  #[derive(Clone, Copy, PartialEq, Debug)]
  pub enum Column { Name, Ext, Modified, Created, Size, Length, Items }
  #[derive(Clone, PartialEq, Debug)]
  pub struct Prefs { pub layout: Layout, pub thumbs: bool, pub sort: Sort, pub columns: Vec<Column> }
  pub fn load_prefs(file: &Path, default: Prefs) -> Prefs;
  pub fn save_prefs(file: &Path, prefs: &Prefs) -> std::io::Result<()>;
  /// Lowercase extension without the dot: "jpg", "zip". Empty for folders and names without one.
  pub fn ext_text(entry: &Entry) -> String;
  /// Local time, "2026-12-23 15:01".
  pub fn date_label(seconds: i64) -> String;
  ```
  `Column` also derives `Eq`. Prefs are four `key=value` lines, written to a temporary file and renamed. A missing file, an
  unknown key or a bad value gives the default. `date_label` uses Rune's `LocalTime::at(unix_ms)`,
  so no dependency is added.
- **Length and Items**, in `src/details.rs`:
  ```rust
  pub enum Detail { Length(Option<u32>), Items(Option<usize>) } // None: could not be read
  /// Seconds, from `ffprobe`. Ends the process after 5 seconds.
  pub fn probe_length(path: &Path) -> Option<u32>;
  /// Entries whose name does not start with a dot.
  pub fn count_items(dir: &Path) -> Option<usize>;
  pub fn length_label(seconds: u32) -> String;
  /// Asks for the visible rows that `State.details` does not hold yet.
  pub fn request(s: &State);
  ```
  One background thread does the work, newest request first, and drops rows that have scrolled away.
  Results go to `State.details: HashMap<Arc<Path>, Detail>` through `AppHandle::update`. A folder
  change clears them. Nothing runs while both columns are off. Length covers videos and the
  extensions mp3, m4a, flac, wav, ogg and opus. A value that is loading or unreadable shows `–`.
  `ffprobe` gets the path as one argument after `-i`, never through a shell.
- **Created date:** `Entry.created` is `None` on file systems that do not record it. The list shows
  `–`.
- **Sorting**, in `src/sorting.rs`: `pub fn sort_files(files: &mut [Entry], sort: Sort)` and
  `pub fn sort_folders(folders: &mut [Entry], sort: Sort)`. Order the new `SortKey::Modified`, `Created` and `Ext`, each with an `Asc` and `Desc` `Sort`. `kind_rank`
  is Image 0, Video 1, Other 2, Folder 3.
  The old Date sort prefers a date in the file name, and the old Type sort puts photos before
  videos, so neither matches these columns. The grid keeps its four sort buttons. Dates start newest
  first and Ext starts A to Z; files with no created date or extension come last both ways. Folders
  stay first: `NameDesc` reverses them, the Modified and Created sorts order them by that date, and
  other sorts keep them in name order.
- **RED tests:** `prefs_round_trip`, `bad_prefs_give_the_default`, `ext_text_cases`, `length_label_cases`,
  `length_of_the_fixture_video`, `items_skip_dotfiles`, `columns_off_do_no_work`,
  `date_label_uses_local_time`, `modified_sort_ignores_the_name_date`,
  `ext_sort_ignores_the_media_kind`, `missing_created_dates_come_last`,
  `folders_follow_name_and_modified_sorts`.
- **Done-check:** `cargo test --lib` prints `0 failed`.
- **Commit:** `feat: add list details and saved view choices`

### 5. `list-ui`

- **Goal:** the list view works in both windows.
- **Contract:** `pub fn view(s: &State, grid_w: f32) -> El` in `src/ui/list.rs`, a virtual list with
  one entry per row. State has `layout: Layout`, `list_thumbs: bool` and `prefs_file:
  Option<PathBuf>` (`None` in tests); actions `SetLayout(Layout)` and `ToggleThumbs` save the prefs,
  as `SetSort` does. In the list `cols` is 1, so `Action::Row` moves one row.
  - Header, 28 pt, fixed above the rows: keys `col-name`, `col-ext`, `col-modified`, `col-created`,
    `col-size`. Titles are exactly Name, Ext, Modified, Created, Size.
    A click applies `SetSort`, using `flipped` and `default_for` as `sort_button` does. Name takes
    the spare width and is truncated in the middle; Ext is 64 pt, Modified and Created 140 pt each, Size 90 pt and
    right aligned, using `statusbar::human_size`. Folders show no size. Under 760 pt of list width,
    hide Created; under 560 pt, hide Ext too. Length and Items are 80 pt each, right aligned, keys
    `col-length` and `col-items`, after Size. They hide before Created when space is short.
  - Header right-click opens a menu, key `col-menu`, with a tick on each shown column. A press applies
    `ToggleColumn(Column)` and saves the prefs. Name has no row in the menu.
  - Thumbnails on: ask for `Tier::Normal` for visible rows only, with `best_slot` as the source.
    Off: `jobs()` returns nothing for the list, and rows show the folder, photo, video or file icon.
  - Rows reuse the tile's press, double-click, menu, checkbox, marked and selected behaviour. Use
    `grid::tile_events` and `select::checkbox`; do not copy them.
  - Drag box: `hits` with `cols` 1, the row size and gap 0. A drag may start on a row to the right
    of the Name cell, as in Windows; a press there without travel selects the row.
  - The top bar shows **List / Grid** and, in the list, **Thumbnails**. The list hides the sort
    buttons and zoom slider, because the headers sort and rows have fixed heights.
  - Prefs files: `view` for the normal window. Card `pick-ui` uses `picker-view`.
  - Snapshot scenes `list` and `list-plain`.
- **RED tests:** `header_click_sorts_then_flips`, `header_menu_turns_length_on`,
  `length_header_does_not_sort`, `default_columns_in_order`,
  `narrow_lists_hide_created_then_ext`, `thumbs_off_asks_for_no_previews`,
  `switching_view_keeps_the_selection`, `five_thousand_rows_mount_fewer_than_300`,
  `drag_right_of_the_name_marks_rows`, `double_click_a_row_opens_it`, `down_moves_one_row`.
- **Done-check:** `cargo test` prints `0 failed`, and `--scene list` and `--scene list-plain` with
  `--snap snapshots/<scene>.png` exit 0.
- **Commit:** `feat(ui): add a list view with sortable columns`

### 6. `new-item-core`

- **Goal:** create a named file or folder, never replacing anything.
- **Contract**, in `src/naming.rs`:
  ```rust
  #[derive(Clone, Copy, PartialEq, Eq, Debug)]
  pub enum NewKind { File, Folder }
  pub struct Naming { pub kind: NewKind, pub field: /* Rune's text field state type */, pub error: Option<String> }
  /// Trims nothing. Rejects "", ".", "..", any '/' or NUL, and names over 255 bytes.
  pub fn check_name(name: &str) -> Result<(), String>;
  pub fn create(dir: &Path, kind: NewKind, name: &str) -> Result<PathBuf, String>;
  ```
  Files use `OpenOptions::new().write(true).create_new(true)`; folders use `fs::create_dir`. An
  existing name gives `"NAME already exists"`.
- **State** (fields and keys exist already; the functions the actions call live here):
  `naming: Option<Naming>` and `show_hidden: bool`. Actions `AskNew(NewKind)`,
  `ConfirmNew`, `CancelNew`, `ToggleHidden`. `ConfirmNew` creates the item, lists the folder again
  and selects it. On failure the dialog stays open with the error. A created dotfile turns on
  `show_hidden`, so it is visible.
- **Keys:** `Ctrl+N`, `Ctrl+Shift+N`, `Ctrl+H`, grid only. While `naming` is open, `on_key` handles
  `Escape` (`CancelNew`) and returns `false` for every other key, because it runs before the text
  field sees the key.
- **RED tests:** `creates_a_file_of_any_extension` (`a.txt`, `b.md`, `noext`), `creates_a_folder`,
  `never_replaces_an_existing_file` (contents unchanged), `rejects_bad_names`,
  `new_item_is_selected`, `letters_reach_the_name_field`.
- **Done-check:** `cargo test --lib` prints `0 failed`.
- **Commit:** `feat: create files and folders by name`

### 7. `new-item-ui`

- **Goal:** a name dialog, and top-bar buttons that open it.
- **Contract:** `pub fn dialog(naming: &Naming) -> El` in `src/ui/naming.rs`, keys `new-dialog`,
  `new-name`, `new-cancel`, `new-create`. Copy the look and modal handling of `confirm_dialog` in
  `src/main.rs`. Title "New file" or "New folder"; the field has focus; `Enter` creates; the error
  shows under the field. Top bar: **New file** (`new-file`) and **New folder** (`new-folder`).
  `main.rs::view` draws the dialog above the screen, and gets a snapshot scene `new-file`.
- **RED tests:** `new_file_button_opens_the_dialog`, `typing_and_enter_creates_the_file`,
  `cancel_creates_nothing`.
- **Done-check:** `cargo test` prints `0 failed`, and
  `cargo run -q -- --scene new-file --snap snapshots/new-file.png` exits 0.
- **Commit:** `feat(ui): add new file and new folder`

### 8. `pick-core`

- **Goal:** arguments, filters and the result file, with no UI.
- **Contract**, in `src/pick.rs`:
  ```rust
  #[derive(Clone, Copy, PartialEq, Eq, Debug)]
  pub enum PickMode { Open, Save, Dir }
  #[derive(Clone, PartialEq, Debug)]
  pub struct Filter { pub label: String, pub globs: Vec<String> }
  pub struct Pick { pub mode: PickMode, pub multiple: bool, pub out: PathBuf, pub dir: Option<PathBuf>,
      pub name: String, pub title: String, pub accept: String, pub filters: Vec<Filter>,
      pub filter: Option<usize>, pub overwrite: Option<PathBuf> }
  pub fn parse(args: &[OsString]) -> Result<Pick, String>;
  pub fn glob_match(glob: &str, name: &str) -> bool;
  pub fn shows(pick: &Pick, entry: &Entry) -> bool;
  pub fn write_result(pick: &Pick, paths: &[PathBuf]) -> std::io::Result<()>;
  ```
  `glob_match` ignores case and supports `*`, `?` and `[set]`. `shows` is always true for folders
  and false for files in `Dir`. Defaults: title "Open", "Save" or "Choose a folder"; accept "Open",
  "Save" or "Select"; `filter` is `--filter-index`, else 0 when filters exist. `--mode` values other
  than the three, a missing `--out` and an unknown flag are errors. Non-UTF-8 paths survive
  (`OsStrExt`).
- **RED tests:** `parses_a_full_command`, `out_is_required`, `glob_cases` (`*.zip` matches `A.ZIP`;
  `*.[Zz][Ii][Pp]` matches `a.zip`; `*` matches `Makefile`), `folders_always_show`,
  `result_file_format` (exact bytes, including a name with a newline and one that is not UTF-8).
- **Done-check:** `cargo test --lib pick` prints `0 failed` and at least `5 passed`.
- **Commit:** `feat(pick): parse requests and write results`

### 9. `pick-state`

- **Goal:** the behaviour table above works in `State`, headless.
- **Contract**, in `src/pick_state.rs` (fields and keys exist already): `State.pick: Option<Pick>` and
  a name field state. Functions for the actions `PickAccept`,
  `PickCancel`, `PickOverwrite`, `PickFilter(usize)`, `PickPreview`. Listing applies
  `pick::shows`. Accepting writes the result, then calls `tx.quit()`; cancelling calls `tx.quit()`
  only. A write error shows in `State.error` and keeps the window open. Save checks the name with
  `naming::check_name`; if the path exists as a file it sets `pick.overwrite` and waits for
  `PickOverwrite`; if it exists as a folder it enters that folder. `AskDelete` does nothing while
  `pick` is set. With `multiple` false, `ToggleMark`, `ToggleCheck`, `MarkTo` and `MarkAll`
  only select, and the grid shows no checkboxes or drag box.
- **Keys:** when `tx.focused() == Some("pick-name")`, only `Escape` and `Ctrl+Enter` are handled;
  every other key returns `false` so the field gets it.
- **RED tests:** one per cell of the behaviour table, plus `save_asks_before_replacing`,
  `delete_is_off_in_the_picker`, `single_pick_never_marks`, `typing_a_name_does_not_move_the_grid`.
- **Done-check:** `cargo test --lib` prints `0 failed`.
- **Commit:** `feat(pick): add picker behaviour`

### 10. `pick-ui`

- **Goal:** `fondly --pick …` opens a working picker window.
- **Contract:** `pub fn view(s: &State, pick: &Pick) -> El` in `src/ui/pickbar.rs`, keys `pick-name`,
  `pick-filter`, `pick-cancel`, `pick-accept`. It replaces the status bar in the grid when `pick` is
  set. The filter button steps to the next filter and shows its label. The accept button is muted
  when nothing can be accepted. An overwrite dialog reuses `confirm_dialog`'s look: "Replace NAME?",
  with Cancel focused. Done in `contracts`: `--pick` must be the first argument; the app id is
  `fondly-picker`, the window title is `pick.title`, and the size is 1200x800. A missing or
  unreadable `--dir` falls back to `~/Downloads`, then the home folder. View choices load from `picker-view`; the default
  is the list, thumbnails on, `ModifiedDesc`.
  Scenes: `pick-open` and `pick-save`.
- **RED tests:** `save_bar_has_a_focused_name_field`, `open_bar_has_no_name_field`,
  `filter_button_changes_the_grid`, `missing_dir_falls_back`, `pick_errors_exit_2`.
- **Done-check:** `cargo test` prints `0 failed`, and both `--scene pick-open` and
  `--scene pick-save` with `--snap snapshots/<scene>.png` exit 0.
- **Commit:** `feat(pick): open the picker window`

### 11. `portal-bridge`

- **Goal:** a D-Bus service that turns portal calls into `fondly --pick` runs.
- **Contract:** `/usr/bin/python3`, using `dbus-python` and `GLib` only. Bus name
  `org.freedesktop.impl.portal.desktop.fondly`, object `/org/freedesktop/portal/desktop`,
  interface `org.freedesktop.impl.portal.FileChooser`. Methods `OpenFile`, `SaveFile` and
  `SaveFiles`, each `(osssa{sv}) -> (ua{sv})` with arguments
  `handle, app_id, parent_window, title, options`. Use `async_callbacks`, so a slow pick never
  blocks a second request.

  | Option | Becomes |
  |---|---|
  | `accept_label` | `--accept`, with `_` mnemonics removed |
  | `multiple` / `directory` | `--multiple` / `--pick dir` |
  | `current_folder`, `current_file` (`ay`, NUL-terminated) | `--dir`, plus `--name` for a file |
  | `current_name` | `--name` |
  | `filters` (`a(sa(us))`), `current_filter` | `--filter`, `--filter-index`. Type 0 is a glob. Type 1 is a MIME type, expanded with `mimetypes`; `image/*` expands to every known image extension; an unknown type becomes `*` |
  | `choices` | Returned with their initial values |
  | `files` (`aay`, `SaveFiles`) | `--pick dir`; returns the folder joined with each name, adding ` (1)`, ` (2)` when a name exists |

  Results: `uris` from `Path.as_uri()`, `current_filter` when an index came back, `choices` when
  given, and `writable` true for `OpenFile`. Response 0 accepted, 1 cancelled, 2 failed.
  - Run Fondly with an argument list, never a shell. Binary: `$FONDLY_BIN`, else
    `~/.local/bin/fondly`. The result file lives in a `tempfile.TemporaryDirectory`.
  - Export `org.freedesktop.impl.portal.Request` at `handle`; `Close` ends the child process.
  - Fondly missing, or exiting non-zero with no result: call the same method with the same
    arguments on `org.freedesktop.impl.portal.desktop.gtk` with no timeout, return its answer and
    log one line to stderr. `Close` is passed on too.
- **RED tests**, with `unittest` and a stub `FONDLY_BIN` script, inside `dbus-run-session`: accept,
  cancel, multiple, save name and folder, filters, MIME expansion, `Close`, a name with spaces and
  non-ASCII letters, two requests at once, and a crash that reaches a fake GTK backend.
- **Done-check:** `dbus-run-session -- /usr/bin/python3 scripts/test_fondly_portal.py` prints `OK`.
- **Commit:** `feat(portal): add the file chooser backend`

### 12. `portal-install`

- **Goal:** `scripts/install.sh --portal` installs the backend. Without the flag, nothing changes.
- **Contract:**
  - `packaging/fondly.portal`:
    ```ini
    [portal]
    DBusName=org.freedesktop.impl.portal.desktop.fondly
    Interfaces=org.freedesktop.impl.portal.FileChooser;
    ```
  - `packaging/fondly-portal.service.in`: a D-Bus service file with the same `Name` and
    `Exec=@BIN@/fondly-portal`. The script fills in `@BIN@` and installs it as
    `~/.local/share/dbus-1/services/org.freedesktop.impl.portal.desktop.fondly.service`.
  - The bridge goes to `~/.local/bin/fondly-portal`, mode 0755.
  - The script never runs `sudo`. It prints the one root command (see card 13), then the undo steps.
  - `README.md`: a "System file picker" section with install, undo, GIMP's limit and the new keys;
    the changed write rule; every file type is shown.
- **Done-check:** `bash -n scripts/install.sh` exits 0, and `scripts/install.sh --help` lists
  `--portal`.
- **Commit:** `feat(portal): install the backend and document it`

### 13. `desktop-config` (in a `/home/kevin/linux-config` worktree)

`linux-config` has unrelated uncommitted `ai-pace-rust` work, so this card uses a worktree. The
worker does steps 1 and 2 and commits. Its done-check: `git diff --stat HEAD~1` lists exactly those
two files. It never applies them.

1. New `dot_config/xdg-desktop-portal/i3-portals.conf`. `gtk` stays the default for all else, which
   matches today's behaviour:
   ```ini
   [preferred]
   default=gtk
   org.freedesktop.impl.portal.FileChooser=fondly;gtk
   ```
2. In `dot_config/i3/config.tmpl`, beside the other rules near line 203:
   `for_window [class="fondly-picker"] floating enable, resize set 1200 800, move position center`

**Going live** (orchestrator, after every Fondly merge):

3. Run `scripts/install.sh --portal` in Fondly, then merge this card.
4. **Ask user (sudo):**
   `sudo install -m 0644 /home/kevin/coding/fondly/packaging/fondly.portal /usr/share/xdg-desktop-portal/portals/fondly.portal`
5. Apply the two config files with a scoped `chezmoi apply`, then `i3-msg reload` and
   `systemctl --user restart xdg-desktop-portal`.

- **Live check:** after one picker opens, `journalctl --user -u xdg-desktop-portal -n 30` has no
  "last-resort fallback" line for FileChooser, and
  `busctl --user status org.freedesktop.impl.portal.desktop.fondly` exits 0.
- **Commit:** `feat(portal): use Fondly as the file picker`

### 14. `portal-e2e`

- **Goal:** one script proves the whole chain without touching the live desktop.
- **Contract:** `scripts/test_portal_chain.py`, run with `/usr/bin/python3` inside
  `dbus-run-session`. It makes a temporary `XDG_CONFIG_HOME` holding the `i3-portals.conf` text from
  card 13, a temporary portal folder with `packaging/fondly.portal` passed in
  `XDG_DESKTOP_PORTAL_DIR`, and sets `XDG_CURRENT_DESKTOP=i3`. It starts the bridge with a stub
  `FONDLY_BIN`, then the real `/usr/libexec/xdg-desktop-portal`. Acting as an app, it calls
  `org.freedesktop.portal.FileChooser` and reads the `Response` signal.
- **Cases:** `OpenFile` with several files, `SaveFile` with a name and folder, cancel, and a filter
  that comes back as `current_filter`. Each wait ends after 10 seconds. All child processes stop at
  the end, also on failure.
- **Done-check:** `/usr/bin/python3 -m py_compile scripts/test_portal_chain.py` exits 0. After the
  merge, `XDG_RUNTIME_DIR=$(mktemp -d) dbus-run-session -- /usr/bin/python3 scripts/test_portal_chain.py` prints `OK`.
- **Commit:** `test(portal): check the full portal chain`

### Live check (Kevin and orchestrator, after going live)

- [ ] Chrome, Save link as: Fondly floats with the name filled in; the file lands where chosen.
- [ ] The same download again: "Replace NAME?" appears, and Cancel keeps the old file.
- [ ] Chrome, upload on a page that takes images: only images and folders show.
- [ ] Picker opens as a list; each column header sorts and flips; thumbnails turn off, and the next
      picker remembers it.
- [ ] Upload with several files: a drag box from empty space, one checkbox, one `Ctrl`+click; every marked file arrives.
- [ ] `Ctrl+Shift+N` in a Save dialog: the folder is created and can be entered.
- [ ] `Esc`: Chrome carries on with no download.
- [ ] A snap app (Telegram or Discord), attach a file: it is sent.
- [ ] `~/.local/bin/fondly` renamed for one try: the GTK dialog opens. Rename it back.

If Chrome still shows the GTK dialog, restart Chrome once, then run
`busctl --user monitor org.freedesktop.portal.Desktop` during a save. No `SaveFile` call means this
Chrome build does not use the portal: stop and report.

## Rollback

Delete `~/.config/xdg-desktop-portal/i3-portals.conf` and its `linux-config` source, then run
`systemctl --user restart xdg-desktop-portal`. The GTK dialog returns at once. The root-owned
`.portal` file does nothing without that config.

## Risks

- **Every app's dialog depends on this.** The GTK fallback covers a crash, not a hang; closing the
  window cancels a hung pick.
- **The window is not tied to its parent.** It floats by i3 rule, so it can end up behind another
  window.
- **Showing all files changes normal Fondly.** `Ctrl+A` then `Delete` now includes non-photo files.
  The confirm dialog still states the count.
- **The 24 pt side margins** make tiles slightly smaller, or drop a column at some window widths.
- **Large folders such as Downloads** may start video preview work when a picker opens.

## Worker prompt

- **Target:** `opendesign/deepseek-v4.1-flash-eco` (1214), one fresh `opencode run` per card,
  14 in parallel. Orchestrator: Claude Opus, `low`.
  *Expert gap:* fallback, overwrite and key-focus rules. *Raw material:* the portal D-Bus
  signatures and the pinned Rune source. *Method:* tests first, on a private D-Bus session.
  *Outside judge:* `cargo test`, `dbus-run-session`, then real Chrome.
- **Success Criteria:** the card's done-check, rerun by the orchestrator.
- **External Context:** this plan and the card's files.
- **Optimized Prompt** (`prompts/file-picker-card.md`):

The prompt is in that file; it is not repeated here.

- **Adapter Notes:** `{{CARD}}` is the ID from the table, cards 1 to 14. `{{PLAN}}` is
  `/home/kevin/coding/fondly/plans/file-picker.md` for every card, because card 13 runs in another
  repository. `{{NOTE}}` is `none`, or the failure on a retry. Launch, one background process per
  card, from inside its worktree:
  ```sh
  P=/home/kevin/coding/fondly; ID=other-kind
  opencode run -m 'opendesign/deepseek-v4.1-flash-eco' "$(sed -e "s/{{CARD}}/$ID/g" -e "s#{{PLAN}}#$P/plans/file-picker.md#g" -e 's/{{NOTE}}/none/' $P/prompts/file-picker-card.md)"
  ```
- **Eval Set:** the 14 done-checks, then the full tests after each merge. Prepared, not run.
- **Optimization Log:** adapted from `prompts/explorer-card.md`, which ran the last plan. Added the
  ban on sudo and live portal services. Left out: GIMP, rename, copy and move.
- **Residual Risks:** the contracts commit carries the risk. A wrong signature there costs several
  workers a retry. Cards 5 and 9 are the largest; if one passes 50k tokens, the orchestrator splits it.

## Progress

- [x] Cards 0 to 12 and 14 merged into `feat/file-picker`, 2026-12-23.
- [x] Card 13 merged into `linux-config`. The live i3 config is not managed by chezmoi there, so its
      rule was added by hand.
- [x] `scripts/install.sh --portal` run for the current user.
- [x] Root step: `packaging/fondly.portal` installed and `xdg-desktop-portal` restarted.
- [x] Live check: the user reported it looks good. The individual cases below were not each recorded.

Evidence: `cargo test` 340 and 43 passed, none ignored; clippy clean; `test_fondly_portal.py` 18
tests OK; `test_portal_chain.py` OK. On a hidden Xvfb display the real window returned four files
from a drag box, saved with Enter, and wrote no result on Esc.

Changed while merging: only the icon and name of a list row count as the file, so a drag box can
start in the blank space beside them. In a folder picker, a folder is returned only when it was
chosen, not when it is merely highlighted by default. Links are listed as what they point to.

## Verification

1. The orchestrator reruns each done-check and reads each diff before merging it.
2. After the last merge, `cargo test`, `cargo clippy -- -D warnings`, `scripts/test_fondly_portal.py`
   and `scripts/test_portal_chain.py` all pass on `feat/file-picker`.
3. The live check passes in real Chrome. Only then propose merging `feat/file-picker`.
