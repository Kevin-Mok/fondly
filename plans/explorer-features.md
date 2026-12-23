# Explorer features for Fondly: folder tiles and file-explorer behaviour

This plan turns Fondly's grid into a small file explorer. Folders appear as tiles that lead the
grid, each with a photo mosaic that follows what the folder holds. A filter hides them. Back
and Forward, type-ahead, four sorts in both directions, multi-select delete, a right-click menu
and a status bar come from Windows Explorer and other file managers. Read Context and Decisions,
then the card being run. One 1214 worker runs one card at a time in the table's order, and the
orchestrator judges each card before the next starts.

Status: planned 2026-12-22 for the night run. Owner: Kevin. Orchestrator: GLM 5.4 in OpenCode.
Workers: one `opendesign/deepseek-v4.1-flash-eco` process at a time. Branch
`night/2026-12-22-explorer-features`: nothing lands on `main` and no PR is opened. Work stops at
10:00 on 2026-12-23, and no card starts after 09:30.

This plan supersedes one decision in `plans/fondly.md`: "The grid shows the current folder only.
Subfolders are in the sidebar." Subfolders now also lead the grid as tiles. Every other rule
there stands: the palette, the safety rule, the budgets, the contract rule and the Rune lookup
rule.

## Context

Fondly is a dark native photo browser and viewer for Linux X11, written in Rust on Rune. Today
the grid shows the files of one folder, the sidebar lists its subfolders and bookmarks, and
selection is a single tile. Measured on 2026-12-22:

- `$PHOTOS` holds 92 subfolders and 134 media files at its top. Across its 327 folders, 46 hold
  no photos of their own, 101 hold 1 to 3, 40 hold 4 to 6 and 140 hold 7 or more. 34 folders
  have subfolders of their own.
- The thumbnail cache holds 17,671 `large` and 13,609 `x-large` PNGs for 6,601 media files, so
  a folder mosaic is composed from the cache with no decode.
- `$BIG` and `$MIXED`, the bench folders, have no subfolders. Folder tiles cannot change a bench
  row.
- Baseline on `ef0fb8d`: `cargo test` prints 157 and 35 passed; `cargo clippy -- -D warnings`
  exits 0; `cargo run -q -- --scene grid --snap snapshots/baseline-grid.png` exits 0.
- i3 uses Alt as `$mod`. Its config binds no `$mod+Left` or `$mod+Right`, so `Alt+Left` and
  `Alt+Right` reach the app.

Rune at the pin, checked in its source:

- `El::pixels_fit(self, pixels: &Pixels, fit: SurfaceFit)`: `Fit` shows the whole image, `Fill`
  covers the element and crops. `crates/rune-el/src/el/visuals/image.rs`.
- `El::on_secondary_press(self, f: impl Fn(&mut S, PointerPress, &mut Tx))` is the right-click
  handler. `PointerPress { x: f32, y: f32 }` is a point in window points.
  `crates/rune-el/src/el/handlers/pointer.rs`.
- `El::on_background_press(self, handler)` fires for a press on a surface that is not a control.
- `Tx::mods(&self) -> Mods` are the modifiers held during a press handler. `Mods` has `shift`,
  `cmd`, `alt`, `ctrl` and `logo`. `crates/rune-core/src/keys.rs`.
- `Tx::trash_paths(&mut self, paths: impl IntoIterator<Item = impl AsRef<Path>>, on_result:
  impl FnOnce(&mut S, Result<(), TrashError>, &mut Tx)) -> Result<(), TrashError>` trashes a
  whole batch and reports once. `crates/rune-el/src/open_path/trash.rs`.
- Keys on Linux, `crates/rune-host/src/window/keys.rs`: Ctrl with a letter arrives as
  `Key::Command` with the lowercase letter, and Ctrl+Shift+F also sets `mods.shift`. Alt+Left
  arrives as `Key::Left` with `mods.alt`. F5 is `Key::Function(5)`. A plain letter is
  `Key::Text`, uppercase when Shift is held.
- `El::shadow(self, y: f32, blur: f32, color: Color)` and `Color::alpha(f32)` exist.
  `Shape::new().fill(points, color)` draws a polygon, as `play_badge` in `src/ui/grid.rs` does.
- Linux has no native pop-up menu, so the context menu is an ordinary overlay.
- `rune-el` has no handler for the mouse side buttons. They are out of scope.
- Rune's own flags: `--scene NAME` picks a named state and `--snap OUT.png` renders it offscreen
  with no window.

## Decisions

Made by Kevin on 2026-12-22 unless marked otherwise:

- Folder tiles lead the grid in natural name order, whatever the file sort, as Windows does.
  Enter or double-click opens one. The sidebar still lists the same folders.
- Folder tiles use an adaptive mosaic, never a plain 2x2.
- A top-bar **Folders** toggle and `Ctrl+Shift+F` hide and show folder tiles. The choice is not
  saved between launches.
- Back and Forward, type-ahead, a status bar, Size and Type sorts in both directions,
  multi-select delete and a right-click menu are in. A details pane and hidden files are out.
- Fondly never moves a folder to Trash. `Delete` on a folder tile does nothing.
- Previous and next in the viewer never land on a folder.
- One worker at a time, each a fresh process in this checkout on the night branch. Workers
  commit locally and never push. The orchestrator pushes the night branch after each checked
  card.

## Design

Palette, sizes and rules come from `plans/fondly.md`. Everything below adds to them.

**Folder tile.** A square cell like a photo tile, filled edge to edge by the mosaic. The caption
is the folder name. A small pill badge sits 6 pt in from the bottom-left corner once the mosaic
is ready: diameter `(cell * 0.16).clamp(16.0, 26.0)`, fill `surface().alpha(0.82)`, border 1 pt
`border()`, holding a folder glyph in `text()`. The glyph is this polygon in a 16 by 12 box,
scaled to `diameter * 0.5` wide: `[[0.0, 2.0], [0.0, 12.0], [16.0, 12.0], [16.0, 4.0], [8.0, 4.0],
[6.0, 2.0]]`. Before the mosaic arrives the tile is a plain `surface` block, like any tile. A
folder with nothing to show reads "No photos" under its name, in the style of "Empty file".

**Mosaic.** Up to 5 photos from the folder, newest first and spread evenly across its dates. A
folder with no photos of its own lends its first subfolder's. The layout follows the count and
the portrait or landscape mix of the samples, and a seed from the folder's path mirrors or
transposes it, so two folders with the same mix rarely look the same. Panes are separated by a
transparent seam of 1/96 of the tile, which shows the `surface` behind.

| Samples | Layout |
|---|---|
| 1 | One pane fills the tile |
| 2 | Both landscape: two rows. Both portrait: two columns. Mixed: two columns, the portrait one 0.4 wide and the landscape one 0.6 |
| 3 | A hero half the tile plus two quarters. The hero is a full-height column, or a full-width row when transposed |
| 4 | Bento: one 2/3 square and three 1/3 squares. Or columns: one full-height third and three stacked 2/3 rows |
| 5 | Bento: a 1/2 by 2/3 block, two stacked 1/2 by 1/3 panes, and two 1/4 by 1/3 panes along the bottom |

Each pane gets the unassigned sample whose aspect is nearest its own, so landscapes land in wide
panes. Every pane shows its sample cropped to fill.

**Top bar**, left to right: Back, Forward, Up, the path, the item count, a spacer, the
**Folders** toggle, the four sort buttons, zoom out, the slider, zoom in. Back and Forward show
`‹` and `›`. When nothing to go back or forward to, the button is `muted()` text with no hover
and no focus. The active sort button shows a `▾` when it sorts descending and a `▴` when
ascending.

**Status bar.** 28 pt under the grid and sidebar, fill `surface()`, a 1 pt `border()` line on
top. Left: "92 folders · 134 files · 1.2 GB", leaving out a zero part. Right, when anything is
selected: "3 selected · 45 MB".

**Marks.** A marked file wears a 2 pt `accent().alpha(0.45)` ring. The focused tile keeps the
solid accent ring.

**Context menu.** 168 pt wide, rows 28 pt, fill `raised()`, border 1 pt `border()`, corner
radius `theme::RADIUS`, `shadow(4.0, 12.0, viewer_bg())`. Rows: **Open** always, **Move to
Trash** for files only. It opens at the press point and stays inside the window.

**Keys** added to the table in `README.md`:

| Key | Grid |
|---|---|
| `Alt+Left`, `Alt+Right` | Back, Forward |
| `F5` | List the folder again |
| `Ctrl+Shift+F` | Show or hide folder tiles |
| Letters | Select the first name that starts with them |
| `Ctrl+A` | Mark every file |
| `Ctrl`+click, `Shift`+click | Mark or unmark one file, mark a range |
| Right-click | Open the menu for that tile |
| `Esc` | Close the menu |

## Prior art

No code is borrowed. The behaviour comes from these file managers.

| Source | Borrow | Avoid |
|---|---|---|
| Windows 11 File Explorer | Folders first in name order; Back and Forward; type-ahead; `Ctrl`+click, `Shift`+click, `Ctrl+A`; the right-click menu; status bar counts and sizes; clicking a sort again flips it | Its 2x2 folder collage; copy, move, rename and new folder, which write in the photo folder |
| Dolphin, Nemo, Thunar | The clickable path (already in Fondly) | Hidden files, out of scope |
| macOS Finder | Nothing this time | Details pane, out of scope |

## Rules for every card

- Read this plan and only the files the card lists. Edit only those files. Keep every public
  name, argument and return type the card quotes. If one cannot work, stop and report why.
- The branch is `night/2026-12-22-explorer-features` and stays checked out. Commit locally with
  the card's subject. Never push, fetch, rebase, stash or switch branches. Never stage
  `NIGHT_NOTE.md`. This overrides any global instruction to push or rebase.
- Stage the card's files by path: `git add <paths>` then `git commit -m "<subject>"`. Never
  `git add -A`, `git add .` or `git commit -a`.
- Before using a Rune call, find it with `grep -n` in
  `~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/893e5b5/docs/api-index.md`. That file is 482 KB:
  never open it whole. Do not guess a signature.
- Tests go in `#[cfg(test)] mod tests` in the card's own file. Write every test the card lists,
  run it and see it fail, then write the least code that passes. Every test the card adds has
  the card's token in its name.
- `cargo test NAME` exits 0 even when nothing matches. Quote the `N passed` line from the
  `src/lib.rs` or `src/main.rs` run.
- Never weaken or delete a test. Where a card names a test to change, change only what it says.
- No new dependency. Do not install anything. Never open a window on the desktop: use the
  headless `Runtime` and `--snap`.
- Never write in the folders named in `.local/paths.env`, never copy photos from them, and never
  put their names in a tracked file. Use generated fixtures.
- Never trash a real file in a test. Check the request, or use a file the test made.
- After three failed attempts at one step, stop and report.
- Report: status, files changed, each command with its exit code, the `N passed` line, and risks.

Existing tests that count entries in a folder which also has subfolders now count the folder
entries too. Where one fails, change the expected count and keep what the test proves. List
every such change in the report.

## Cards

| Card | Files | Depends on | Token and tests | Commit |
|---|---|---|---|---|
| folder-mosaic | `src/mosaic.rs` new, `src/lib.rs` | none | `mosaic`, 13 | `feat: add the folder mosaic layout` |
| folder-kind | `src/types.rs`, `src/loader.rs`, `src/state.rs`, `src/main.rs` | folder-mosaic | `folder_kind`, 2 | `feat: add the folder kind` |
| folder-listing | `src/types.rs`, `src/fsmodel.rs`, `src/state.rs` | folder-kind | `list_folder`, 11 | `feat: list folders as grid entries` |
| folder-loader | `src/loader.rs` | folder-kind | `folder_job`, 6 | `feat: compose folder thumbnails in the loader` |
| folder-grid | `src/ui/grid.rs`, `src/keys.rs` | folder-listing, folder-loader | `folder_tile`, 6 | `feat: show folder tiles and the folders filter` |
| folder-scenes | `src/main.rs`, `tests/albums/` new | folder-grid | `albums`, 4 | `test: add folder tile scenes` |
| nav-history | `src/types.rs`, `src/state.rs`, `src/keys.rs`, `src/ui/grid.rs` | folder-scenes | `history`, 10 | `feat: add back and forward history` |
| type-ahead | `src/types.rs`, `src/state.rs`, `src/keys.rs` | nav-history | `typing`, 6 | `feat: jump to a tile by typed name` |
| sort-options | `src/types.rs`, `src/fsmodel.rs`, `src/state.rs`, `src/ui/grid.rs` | type-ahead | `sort_by`, 6 | `feat: sort by size and type in both directions` |
| multi-select | `src/types.rs`, `src/state.rs`, `src/keys.rs`, `src/ui/grid.rs`, `src/main.rs` | sort-options | `marked`, 11 | `feat: mark several files and trash them together` |
| context-menu | `src/types.rs`, `src/state.rs`, `src/keys.rs`, `src/ui/grid.rs` | multi-select | `menu`, 7 | `feat: add a tile context menu` |
| status-bar | `src/ui/statusbar.rs` new, `src/ui/mod.rs`, `src/ui/theme.rs`, `src/ui/grid.rs` | context-menu | `status_bar`, 5 | `feat: add a status bar` |
| explorer-docs | `src/main.rs`, `README.md`, `plans/explorer-features.md` | status-bar | `explorer_scene`, 2 | `docs: describe the explorer features` |

Every card is sequential. `folder-listing` and `folder-loader` share no file, so they may run
together, each in its own worktree under `.worktrees/`.

### folder-mosaic

- **Goal:** a pure module lays out and composes a folder mosaic, with no Rune call and no disk.
- **Files:** create `src/mosaic.rs`. In `src/lib.rs` add `pub mod mosaic;` in alphabetical order.
- **Contract:**

```rust
use crate::thumbs::Rgba;
use std::path::Path;

/// One pane of a folder mosaic as fractions of the tile side. `x` and `y` are its top corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The most photos one mosaic shows.
pub const MAX_SAMPLES: usize = 5;
/// The gap between panes, as a fraction of the tile side.
pub const SEAM: f32 = 1.0 / 96.0;

/// FNV-1a 64 over the path's bytes.
pub fn seed(path: &Path) -> u64;
/// Indices of `min(len, count)` samples spread over `0..len`, first and last included.
pub fn pick(len: usize, count: usize) -> Vec<usize>;
/// The pane of each sample. `aspects[i]` is sample `i`'s width over its height.
pub fn layout(aspects: &[f32], seed: u64) -> Vec<Pane>;
/// `src` scaled with a box filter to cover `w` by `h`, keeping the centre `w` by `h`.
pub fn cover(src: &Rgba, w: u32, h: u32) -> Rgba;
/// A `side` by `side` image with each sample in its pane and transparent seams. `None` with no sample.
pub fn compose(samples: &[Rgba], seed: u64, side: u32) -> Option<Rgba>;
```

- **Steps:**
  1. `pick`: `k = min(len, count)`. `k == 0` gives `[]` and `k == 1` gives `[0]`. Otherwise index
     `i` is `(i * (len - 1) * 2 + (k - 1)) / (2 * (k - 1))` in whole numbers, which rounds half
     up. `pick(10, 5)` is `[0, 2, 5, 7, 9]`.
  2. `seed`: FNV-1a 64: start at `0xcbf29ce484222325`, xor each byte, multiply by
     `0x100000001b3`.
  3. `layout`: use at most the first `MAX_SAMPLES` aspects. Treat an aspect of 0 or less as 1.
     Let `v = seed % 4`. Mirror on x turns each `x` into `1.0 - x - w`. Transpose turns
     `(x, y, w, h)` into `(y, x, h, w)`.
     - 1 sample: `[(0, 0, 1, 1)]`.
     - 2 samples, both 1 or more: `[(0, 0, 1, 1/2), (0, 1/2, 1, 1/2)]`. Both under 1:
       `[(0, 0, 1/2, 1), (1/2, 0, 1/2, 1)]`. Mixed: the portrait sample takes a 0.4-wide column
       and the landscape sample a 0.6-wide one. The portrait column is on the left when
       `seed % 2 == 0` and on the right otherwise. Keep sample order in the result.
     - 3 samples: base `[(0, 0, 1/2, 1), (1/2, 0, 1/2, 1/2), (1/2, 1/2, 1/2, 1/2)]`. Mirror when
       `v` is 1 or 3. Transpose when `v` is 2 or 3.
     - 4 samples: base is bento when `v < 2` and columns otherwise, mirrored when `v` is odd.
       Bento: `[(0, 0, 2/3, 2/3), (2/3, 0, 1/3, 1/3), (0, 2/3, 1/3, 1/3), (2/3, 2/3, 1/3, 1/3)]`.
       Columns: `[(0, 0, 1/3, 1), (1/3, 0, 2/3, 1/3), (1/3, 1/3, 2/3, 1/3), (1/3, 2/3, 2/3, 1/3)]`.
     - 5 samples: base `[(0, 0, 1/2, 2/3), (1/2, 0, 1/2, 1/3), (1/2, 1/3, 1/2, 1/3), (0, 2/3, 1/2, 1/3),
       (1/2, 2/3, 1/2, 1/3)]`. Mirror when `v` is 1 or 3. Transpose when `v` is 2 or 3.
     - Assign samples to the panes in order. Each pane takes the unassigned sample whose
       `ln(aspect)` is nearest the pane's `ln(w / h)`. On a tie, the lower index.
  4. `cover`: `scale = max(w / sw, h / sh)`. `tw` is `max(1, round(sw * scale))` and `th` is
     `max(1, round(sh * scale))`. Box-filter `src` to `tw` by `th`: for destination pixel
     `(x, y)`, average the source window whose left is `x * sw / tw`, right is
     `max((x + 1) * sw / tw, left + 1)`, and likewise for rows, all clamped to the image. Copy
     the `w` by `h` window whose left is `(tw - w) / 2` and top is `(th - h) / 2`.
  5. `compose`: `None` when there is no sample or `side` is 0. Use the first `MAX_SAMPLES`
     samples. Shrink every pane by `SEAM / 2` on each side that is not on the tile edge: a side
     is on the edge when `x` is 0, `y` is 0, `x + w` is 1 or `y + h` is 1. Convert each pane to
     whole pixels with `round`, clamped to `0..side` and at least 1 pixel. Fill an all-zero
     `side * side` RGBA buffer with each pane's `cover` result.
- **Tests** in `src/mosaic.rs`:
  1. `pick_spreads_samples_and_keeps_both_ends`
  2. `pick_caps_the_count_at_the_length`
  3. `seed_is_stable_and_follows_the_path`
  4. `layout_one_sample_fills_the_tile`
  5. `layout_two_splits_by_orientation`
  6. `layout_three_has_a_hero_in_four_variants`
  7. `layout_four_is_never_a_plain_two_by_two`
  8. `layout_five_covers_the_tile`
  9. `panes_never_overlap_and_stay_inside_the_tile`, for 1 to 5 samples and seeds 0 to 7
  10. `cover_scales_then_keeps_the_centre`: a 4 by 2 image, red left half and blue right half,
      covered into 2 by 2 gives red on the left and blue on the right. A 2 by 2 red image
      covered into 4 by 2 is all red.
  11. `compose_places_each_sample_in_its_pane`: three 64 by 64 solids, red, green and blue,
      with seed 0 at side 96. `(20, 48)` is red, `(72, 20)` is green, `(72, 76)` is blue, and
      column 48 has alpha 0.
  12. `compose_without_samples_is_none`
  13. `nearest_aspect_takes_each_pane`
- **Done-check:** `cargo test mosaic` exits 0 and the `src/lib.rs` line prints `13 passed`.
- **Commit:** `feat: add the folder mosaic layout`.

### folder-kind

- **Goal:** a folder can be an entry, and every place that matches a kind still compiles and
  behaves as before.
- **Files:** `src/types.rs`, `src/loader.rs`, `src/state.rs`, `src/main.rs`.
- **Contract:** `Kind` gains `Folder` with the doc comment: "A subfolder of the current folder,
  shown as a tile. `size` is 0 and `mtime` is the folder's own modification time."
- **Steps:**
  1. `src/loader.rs`, `Queues::replace`: add the arm `Kind::Folder => {}` with the comment
     "`folder-loader` runs these". `src/loader.rs` in `cache_tree_run` has a `match kind` over
     files only: add `Kind::Folder => false` with the comment "`Walk` yields files only".
  2. `src/state.rs`, `open`: add `Kind::Folder => {}` with the comment "`folder-listing` opens
     it".
  3. `src/main.rs`, `decode_fixture`: add `Kind::Folder => Err("No photos".to_string())`.
- **Tests:**
  1. `src/state.rs`: `a_folder_kind_opens_nothing_yet`. Put a `Kind::Folder` entry in
     `entries`, select it, apply `Open`. The screen stays `Grid` and `dir` is unchanged.
  2. `src/main.rs`: `a_folder_kind_scene_slot_says_no_photos`. `decode_fixture` on any path
     with `Kind::Folder` returns `Slot::Failed` with the reason `No photos`.
- **Done-check:** `cargo test folder_kind` exits 0 and prints `2 passed` on `src/lib.rs` and
  `1 passed` on `src/main.rs`.
- **Commit:** `feat: add the folder kind`.

### folder-listing

- **Goal:** folder entries lead the grid, Enter opens one, a toggle hides them, and the viewer
  and delete never touch them.
- **Files:** `src/types.rs`, `src/fsmodel.rs`, `src/state.rs`.
- **Contract:**

```rust
// src/types.rs, the last Action variant:
/// Show or hide folder tiles, listing the folder again.
ToggleFolders,

// src/fsmodel.rs
/// Folders and media files directly inside `dir`, as entries. Folders come first in natural
/// name order. A folder entry has `Kind::Folder`, `size` 0, and the folder's own mtime in both
/// `mtime` and `taken`.
pub fn list_full(dir: &Path, sort: Sort) -> io::Result<(Vec<Entry>, Vec<Entry>)>;
/// What a listing shows: the folders when they are shown, then the files.
pub fn shown_entries(show_folders: bool, folders: Vec<Entry>, files: Vec<Entry>) -> Vec<Entry>;

// src/state.rs
/// Whether folder tiles lead the grid.
pub show_folders: bool,
```

- **Steps:**
  1. `list_full` is the body of `list`, keeping each folder's metadata. `list` keeps its
     signature and returns the folder paths of `list_full`.
  2. `State::new` sets `show_folders` to `true`. Add a private
     `fn list(&self, dir: &Path, sort: Sort) -> io::Result<(Vec<PathBuf>, Vec<Entry>)>` that
     calls `list_full`, keeps the folder paths for `subdirs` and returns `shown_entries` as the
     entries. `go`, `set_sort` and `rescan` call it instead of `crate::fsmodel::list`.
  3. `open` on `Kind::Folder` calls `self.go(path)`. Replace
     `a_folder_kind_opens_nothing_yet` as the tests below say.
  4. `Action::ToggleFolders` flips `show_folders` and then does what `set_sort` does with the
     current sort: list again, keep the selection by path and call `request`. Slots stay.
  5. Add `fn first_file(&self) -> usize`, the index of the first entry that is not a folder, or
     0. In the viewer, `select` and `move_by` never go below it.
  6. `AskDelete` does nothing when the selected entry is a folder.
  7. `jobs` is unchanged: it already passes each entry's kind.
- **Tests:**
  1. `src/fsmodel.rs`: `list_folder_entries_come_first_in_natural_order`. A folder named `10`
     comes before one named `2` under both sorts.
  2. `list_folder_entry_has_kind_size_and_mtime`
  3. `list_folder_named_like_a_photo_is_still_a_folder`
  4. `list_folder_paths_match_the_full_listing`: `list` returns what it did before.
  5. `src/state.rs`: `list_folder_open_enters_the_folder`. This replaces
     `a_folder_kind_opens_nothing_yet`.
  6. `list_folder_toggle_hides_folders_and_keeps_the_selection`
  7. `list_folder_toggle_back_restores_them`
  8. `list_folder_viewer_never_lands_on_a_folder`: open the first file, press `Move(-1)`, and
     `First` in the viewer goes to the first file.
  9. `list_folder_delete_ignores_a_folder`
  10. `list_folder_rescan_keeps_folders_first`
  11. `list_folder_sort_keeps_folders_first`
- **Done-check:** `cargo test list_folder` exits 0 and prints `11 passed` on `src/lib.rs`.
- **Commit:** `feat: list folders as grid entries`.

### folder-loader

- **Goal:** a folder job delivers one mosaic image for its tile, built off the UI thread from
  cached thumbnails.
- **Files:** `src/loader.rs`.
- **Contract:**

```rust
// Queues gains a field:
/// Folder jobs, run before any queued photo.
folders: VecDeque<Job>,

// Unit gains a variant:
Folder(Job),

/// The mosaic for `dir` at `side` pixels. `cached` reads a file's thumbnail from the cache and
/// `fallback` reads its stored preview. `Err` carries the tile's reason.
pub fn folder_thumbnail(
    dir: &Path,
    side: u32,
    cached: &dyn Fn(&Path, i64, Tier) -> Option<Rgba>,
    fallback: &dyn Fn(&Path) -> Option<Rgba>,
) -> Result<Rgba, String>;
```

- **Steps:**
  1. `Queues::replace` routes `Kind::Folder` to `folders`. `pending` counts it.
  2. `decoder_loop` pops a folder job after the quick decodes and before any photo intake, and
     breaks `Unit::Folder(job)`. Mark it running and in flight as the others are.
  3. `folder_thumbnail`: list `dir` with `crate::fsmodel::list(dir, Sort::DateDesc)`. An error
     becomes `Err` with the path and the error. When the file list is empty and there is a
     subfolder, list the first subfolder the same way and use its files. Pick with
     `mosaic::pick`. For each sample, `cached` runs at `Tier::XxLarge` when `side` is 512 or
     more, then at `Tier::XLarge`, then at `Tier::Large`. When none has it, `fallback` runs. A
     sample with no image is left out. `mosaic::compose` of the rest with `mosaic::seed(dir)`
     gives the image. `None` gives `Err("No photos".to_string())`.
  4. `run_folder`: skip a job already remembered as failed, as `run_intake` does. The side is
     `decode_side(job.want).min(1024)`. Call `folder_thumbnail` with `shared.ops.cache_read`
     and a closure that reads the head with `shared.ops.read_head` and runs `shared.ops.quick`
     on it. `Ok` delivers `Delivery::Ready`. `Err` remembers the failure with `job.mtime` and
     delivers `Delivery::Failed`.
  5. A folder job never calls `ops.read_all` and never calls `ops.decode`.
- **Tests** in `src/loader.rs`, with `Ops` built like `blank_ops` and closures of its own:
  1. `folder_job_waits_in_its_own_queue`: `Queues::replace` puts a folder job in `folders` and
     `pending` counts it.
  2. `folder_job_delivers_a_mosaic_from_cached_thumbnails`: a scratch folder with three files
     named `01.jpg`, `02.jpg` and `03.jpg`. `cache_read` returns a 64 by 64 solid per name.
     The delivery is `Ready` with a 512 by 512 image.
  3. `folder_job_borrows_its_first_subfolder`
  4. `folder_job_fails_with_no_photos`
  5. `folder_job_fails_with_an_unreadable_folder`: the reason starts with the path.
  6. `folder_job_never_reads_a_whole_file`: `read_all` and `decode` set a flag. The flag is
     clear after the delivery.
- **Done-check:** `cargo test folder_job` exits 0 and prints `6 passed` on `src/lib.rs`.
- **Commit:** `feat: compose folder thumbnails in the loader`.

### folder-grid

- **Goal:** a folder tile shows its mosaic and badge, and the top bar has the Folders toggle.
- **Files:** `src/ui/grid.rs`, `src/keys.rs`.
- **Steps:**
  1. `tile_error`: "Empty file" is for files only. A folder is never empty.
  2. `tile`: for a folder whose best slot is `Ready`, add `folder_badge(cell)` last among the
     picture children, before the caption. `folder_badge` returns a `row()` keyed
     `folder-badge`, positioned with `.absolute(6.0, cell - diameter - 6.0)`, as the Design
     section says.
  3. `top_bar`: after the spacer and before the sort buttons, add a toggle with key
     `toggle-folders`, caption `Folders`, label `Hide folders` when they are shown and
     `Show folders` otherwise. It draws like a sort button: `accent()` text when on and
     `muted()` when off. Its action is `Action::ToggleFolders`.
  4. `src/keys.rs`: before the other `is_command` checks, `ev.is_command('f') && ev.mods.shift`
     applies `Action::ToggleFolders` and returns true. `Ctrl+F` alone stays unused.
- **Tests:**
  1. `src/ui/grid.rs`: `folder_tile_wears_a_badge_when_its_mosaic_is_ready`: a folder entry
     with a `Ready` slot mounts an element keyed `folder-badge`.
  2. `folder_tile_without_a_mosaic_has_no_badge`
  3. `folder_tile_with_no_photos_says_so_not_empty_file`: `tile_error` on a folder with a
     `Failed` slot gives `No photos`.
  4. `folder_tile_toggle_button_hides_folders`: clicking `toggle-folders` flips `show_folders`.
  5. `src/keys.rs`: `ctrl_shift_f_hides_folder_tiles`
  6. `ctrl_f_leaves_folder_tiles_alone`
- **Done-check:** `cargo test folder_tile` exits 0 and prints `6 passed` on `src/lib.rs`.
- **Commit:** `feat: show folder tiles and the folders filter`.

### folder-scenes

- **Goal:** snapshot scenes show folder tiles with real mosaics, from generated files.
- **Files:** `src/main.rs`, and new files under `tests/albums/`.
- **Fixtures:** copy existing fixtures, never a photo:

```
tests/albums/one/01.jpg    a copy of tests/fixtures/embedded-preview.jpg
tests/albums/pair/01.jpg   a copy of tests/fixtures/gradient.jpg
tests/albums/pair/02.jpg   a copy of tests/fixtures/orientation6.jpg
tests/albums/trio/01.jpg   a copy of tests/fixtures/gradient.jpg
tests/albums/trio/02.jpg   a copy of tests/fixtures/orientation6.jpg
tests/albums/trio/03.png   a copy of tests/fixtures/gradient.png
tests/albums/five/01.jpg   a copy of tests/fixtures/gradient.jpg
tests/albums/five/02.jpg   a copy of tests/fixtures/orientation6.jpg
tests/albums/five/03.png   a copy of tests/fixtures/gradient.png
tests/albums/five/04.webp  a copy of tests/fixtures/gradient.webp
tests/albums/five/05.jpg   a copy of tests/fixtures/embedded-preview.jpg
tests/albums/none/.gitkeep an empty file
```

- **Steps:**
  1. `decode_fixture` for `Kind::Folder` calls `loader::folder_thumbnail` at `side` with a
     `cached` that returns `None` and a `fallback` that reads the whole file and runs
     `thumbs::decode` at `side`. Fixtures are tiny, so that is safe here. `Ok` becomes
     `Slot::Ready(rune::Pixels::from_rgba(w, h, rgba))`.
  2. `fill_from_disk` uses `fsmodel::list_full` and `fsmodel::shown_entries` with
     `s.show_folders`, and sets `subdirs` from the folder entries.
  3. Add `fn albums() -> PathBuf` beside `fixtures()`. Add scenes `grid-folders`, which fills
     from `albums()`, and `grid-folders-hidden`, which does the same and then sets
     `show_folders` to `false`, lists again with the same sort and clears folder slots.
  4. Replace `a_folder_kind_scene_slot_says_no_photos` with `albums_none_lists_no_photos`
     below.
  5. Update `scenes_are_the_six_the_plan_names` to the eight names, in order: `grid`,
     `grid-large`, `viewer`, `viewer-zoomed`, `confirm-delete`, `empty`, `grid-folders`,
     `grid-folders-hidden`. Rename it `scenes_are_the_names_the_plan_lists`.
- **Tests** in `src/main.rs`:
  1. `albums_fixture_has_four_folders_and_no_loose_photos`
  2. `albums_none_lists_no_photos`: `folder_thumbnail` on `none` at 512 is `Err("No photos")`.
  3. `albums_folder_scene_composes_mosaics`: after `grid-folders`, every folder entry has a
     `Ready` slot for the grid's want, each 512 by 512.
  4. `albums_hidden_scene_shows_no_folders`
- **Done-check:** `cargo test albums` exits 0 and prints `4 passed` on `src/main.rs`.
  `cargo run -q -- --scene grid-folders --snap snapshots/grid-folders.png` exits 0.
- **Commit:** `test: add folder tile scenes`.

### nav-history

- **Goal:** Back and Forward walk the folders visited, as in Windows Explorer.
- **Files:** `src/types.rs`, `src/state.rs`, `src/keys.rs`, `src/ui/grid.rs`.
- **Contract:**

```rust
// src/types.rs
HistoryBack,
HistoryForward,

// src/state.rs
/// Folders visited, oldest first. `history_at` is the one shown.
pub history: Vec<PathBuf>,
pub history_at: usize,
```

- **Steps:**
  1. Split `go` into `push_history` and `load`. `load(dir)` is today's `go` body and returns
     `true` when the folder was listed. `go(dir)` calls `load` and, on success, drops every
     entry after `history_at`, pushes `dir` unless it equals the last entry, trims the front to
     100 entries and sets `history_at` to the last index.
  2. `State::new` starts with `history = vec![dir]` and `history_at = 0`.
  3. `HistoryBack` works in the grid when `history_at > 0`. It remembers the folder it leaves,
     moves `history_at` back one and `load`s that folder. On success it selects the entry for
     the folder it left. On failure it restores `history_at`.
  4. `HistoryForward` works in the grid when `history_at + 1 < history.len()`. It moves forward
     one and `load`s. On failure it restores `history_at`.
  5. `Parent`, the path crumbs, the sidebar, bookmarks and `Open` on a folder all go through
     `go`, so they push. `Back` from the viewer does not touch history.
  6. `src/keys.rs`, before the plain arrow arms: `Key::Left` with `ev.mods.alt` in the grid is
     `Action::HistoryBack`, and `Key::Right` with `ev.mods.alt` in the grid is
     `Action::HistoryForward`. `Key::Function(5)` is `Action::Rescan`.
  7. `top_bar`: add `nav_button("nav-back", "‹", "Back", Action::HistoryBack, can_back)` and
     `nav_button("nav-forward", "›", "Forward", Action::HistoryForward, can_forward)` before
     the Up button. `nav_button` is `bar_button` when enabled. When disabled it has the caption
     in `muted()`, no `hover_fill`, no `on_press` and `focusable(false)`.
- **Tests:**
  1. `src/state.rs`: `going_pushes_history_and_drops_the_forward_entries`
  2. `back_selects_the_folder_it_came_from`
  3. `forward_returns_and_selects_the_first_item`
  4. `history_stops_at_both_ends`
  5. `a_failed_listing_does_not_move_history`
  6. `history_is_capped_at_100`
  7. `src/keys.rs`: `alt_left_and_alt_right_walk_history_in_the_grid`
  8. `alt_arrows_do_nothing_in_the_viewer`
  9. `f5_lists_the_folder_again`
  10. `src/ui/grid.rs`: `back_and_forward_buttons_follow_history`: the `nav-back` element is
      focusable after a second `Go`, and not at the start.
- **Done-check:** `cargo test history` exits 0 and prints `10 passed` on `src/lib.rs`.
- **Commit:** `feat: add back and forward history`.

### type-ahead

- **Goal:** typing letters selects the first tile whose name starts with them.
- **Files:** `src/types.rs`, `src/state.rs`, `src/keys.rs`.
- **Contract:**

```rust
// src/types.rs
/// Select the first name that starts with this text. Grid only.
Type(String),

// src/state.rs
/// Letters typed so far, and when they stop counting.
pub typed: String,
pub typed_until: Option<std::time::Instant>,
```

- **Steps:**
  1. `Action::Type(text)` works in the grid. A buffer that has expired is cleared first. Append
     `text` and set `typed_until` to a second from now. Search from the selected entry to the
     end and then from the start, case-insensitively, for a name that starts with the buffer.
     Select the first match. With no match the selection stays.
  2. `Select`, `Move`, `Row`, `First`, `Last`, `Open`, `Go`, `Parent`, `Back`, `HistoryBack`,
     `HistoryForward` and `ToggleFolders` clear `typed` and `typed_until`.
  3. `src/keys.rs`: in the grid, `Key::Text` with no modifier but Shift applies
     `Action::Type(text)`. In the viewer the existing letters keep their meaning.
  4. Change two tests as follows, and no others. In `viewer_only_keys_are_ignored_in_the_grid`,
     `1`, `r` and `R` are now used by type-ahead: assert `used` and keep the assertion that
     `view` is unchanged. Rename it `viewer_letters_type_in_the_grid_but_never_zoom`. In
     `unhandled_keys_are_left_for_the_app`, press `Key::Function(24)` instead of `q`.
- **Tests:**
  1. `src/state.rs`: `typing_selects_the_first_name_that_starts_with_it`
  2. `typing_more_letters_narrows_the_match`
  3. `typing_wraps_back_to_the_start`
  4. `typing_after_a_pause_starts_a_new_search`: set `typed_until` a second in the past.
  5. `typing_is_cleared_by_navigation`
  6. `src/keys.rs`: `typing_reaches_the_grid_only`: `Key::Text("q")` is used in the grid and
     changes `typed`, and is not used in the viewer.
- **Done-check:** `cargo test typing` exits 0 and prints `6 passed` on `src/lib.rs`.
- **Commit:** `feat: jump to a tile by typed name`.

### sort-options

- **Goal:** Date, Name, Type and Size, each in both directions.
- **Files:** `src/types.rs`, `src/fsmodel.rs`, `src/state.rs`, `src/ui/grid.rs`.
- **Contract:**

```rust
// src/types.rs
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortKey {
    Date,
    Name,
    Size,
    Type,
}

pub enum Sort {
    DateDesc,
    DateAsc,
    NameAsc,
    NameDesc,
    SizeDesc,
    SizeAsc,
    TypeAsc,
    TypeDesc,
}

pub fn key(sort: Sort) -> SortKey;
pub fn descending(sort: Sort) -> bool;
/// The same key in the other direction.
pub fn flipped(sort: Sort) -> Sort;
/// The sort a key starts on: newest, A to Z, largest, images first.
pub fn default_for(key: SortKey) -> Sort;
```

- **Steps:**
  1. `src/fsmodel.rs`, in `list_full`: `DateAsc` is `DateDesc` with `taken` the other way.
     `NameDesc` is `NameAsc` with `natural_cmp` the other way. `SizeDesc` and `SizeAsc` compare
     `size` and then the name. `TypeAsc` puts images before videos, then the lowercase
     extension, then the name. `TypeDesc` reverses kind and extension and keeps the name
     ascending. Every comparison ends with the path, as today.
  2. Folders are not affected. They stay first in natural name order.
  3. `src/ui/grid.rs`: `sort_button` takes a `Sort` to apply. Build four, with keys `sort-date`,
     `sort-name`, `sort-type` and `sort-size`, from `default_for` of each key. The one whose
     key matches `key(s.sort)` is active and shows `▾` or `▴` after its caption. Its press
     applies `Action::SetSort(flipped(s.sort))`. The others apply `Action::SetSort(sort)`.
     `sort_label` takes a `SortKey`: `Date`, `Name`, `Type`, `Size`.
- **Tests:**
  1. `src/types.rs`: `sort_by_flipped_reverses_every_key`
  2. `src/fsmodel.rs`: `sort_by_size_largest_first_and_smallest_last`
  3. `sort_by_type_images_before_videos_then_extension`
  4. `sort_by_name_backwards`
  5. `src/state.rs`: `sort_by_keeps_the_selected_file_by_path`, for all four keys
  6. `src/ui/grid.rs`: `sort_by_clicking_the_active_sort_flips_it`
- **Done-check:** `cargo test sort_by` exits 0 and prints `6 passed` on `src/lib.rs`.
- **Commit:** `feat: sort by size and type in both directions`.

### multi-select

- **Goal:** mark files with the mouse or `Ctrl+A`, then trash them after one confirm.
- **Files:** `src/types.rs`, `src/state.rs`, `src/keys.rs`, `src/ui/grid.rs`, `src/main.rs`.
  Five files, because the dialog's type changes in `main.rs` in the same commit.
- **Contract:**

```rust
// src/types.rs
/// Mark or unmark tile `i`, which becomes the anchor. Grid only.
ToggleMark(usize),
/// Mark every file from the anchor to tile `i`. Grid only.
MarkTo(usize),
/// Mark every file in the folder. Grid only.
MarkAll,

// src/state.rs
/// Marked files, in entry order. Folders are never marked.
pub marked: Vec<Arc<Path>>,
/// Where a Shift+click range starts.
pub anchor: usize,
/// The files the open delete dialog is about.
pub confirm_delete: Option<Vec<Arc<Path>>>,
```

- **Steps:**
  1. `ToggleMark(i)` selects `i` and makes it the anchor. A folder is only selected. A file is
     removed from `marked` when present and added in entry order otherwise.
  2. `MarkTo(i)` marks every file from `min(anchor, i)` to `max(anchor, i)` and selects `i`.
  3. `MarkAll` marks every file entry.
  4. `Select`, `Move`, `Row`, `First`, `Last` and `Type` clear `marked`. `SetSort`,
     `ToggleFolders` and `Rescan` keep the marks of files still listed. `load` clears them.
  5. `AskDelete` in the grid stores the marked files, or the selected file when none is marked.
     In the viewer it stores the current file only. `ConfirmDelete` passes the whole list to
     `Tx::trash_paths` in one call. `trash_result` takes the list: on success it removes each
     entry, selects the entry after the last one removed and requests. On failure it sets
     `error` with the count, or the name when there is one.
  6. `Rescan` with the dialog open keeps the listed files in `confirm_delete` and closes the
     dialog when none is left.
  7. `src/keys.rs`: `ev.is_command('a')` with Shift not held applies `Action::MarkAll` in the
     grid and returns true. In the viewer it is not used.
  8. `src/ui/grid.rs`: add
     `fn press_action(mods: rune::Mods, i: usize) -> Action`, which gives `MarkTo(i)` when
     `shift` is held, `ToggleMark(i)` when `ctrl` or `cmd` is, and `Select(i)` otherwise. The
     tile's `on_press` applies it with `tx.mods()`, then opens on a second press as today. A
     marked tile gets the soft ring from the Design section, before the selected ring.
  9. `src/main.rs`: `view` passes the list to `confirm_dialog`. With one file the text is as
     today. With more, the name line reads `{n} files` and the third line reads "They will be
     moved to Trash."
  10. Change these tests only as far as the new type needs. `ask_delete_stores_the_selected_path`
      in `src/state.rs` compares with a one-element list. `the_confirm_scene_asks_about_a_fixture`
      in `src/main.rs` reads the first element.
- **Tests:**
  1. `src/state.rs`: `a_ctrl_click_adds_to_the_marked_files`
  2. `a_shift_click_marks_the_range_from_the_anchor`
  3. `mark_all_marks_every_file_and_no_folder`
  4. `arrows_clear_the_marked_files`
  5. `ask_delete_targets_the_marked_files`
  6. `confirm_delete_trashes_the_marked_files_in_one_request`
  7. `rescan_keeps_marked_files_that_are_still_listed`
  8. `the_viewer_ignores_marked_files`
  9. `src/keys.rs`: `ctrl_a_marks_every_file_in_the_grid_only`
  10. `src/ui/grid.rs`: `press_action_marks_by_modifier`
  11. `marked_tiles_get_a_soft_ring`
- **Done-check:** `cargo test marked` exits 0 and prints `11 passed` on `src/lib.rs`.
- **Commit:** `feat: mark several files and trash them together`.

### context-menu

- **Goal:** a right-click opens a menu for that tile.
- **Files:** `src/types.rs`, `src/state.rs`, `src/keys.rs`, `src/ui/grid.rs`.
- **Contract:**

```rust
// src/types.rs
/// Open the tile menu at a point in window points. Grid only.
OpenMenu(usize, [f32; 2]),
CloseMenu,

// src/state.rs
/// The open tile menu: its entry and where it was asked for.
pub menu: Option<Menu>,

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Menu {
    pub at: usize,
    pub x: f32,
    pub y: f32,
```

- **Steps:**
  1. `OpenMenu(i, point)` works in the grid. It stores `Menu { at: i, x: point[0], y: point[1] }`
     and selects `i`.
  2. At the top of `apply`, after the delete-dialog guard: any action other than `OpenMenu`
     sets `menu` to `None`.
  3. `src/keys.rs`: `Key::Escape` in the grid with a menu open applies `Action::CloseMenu` and
     returns true. Without a menu, Escape in the grid stays unused.
  4. `src/ui/grid.rs`: each tile gets
     `.on_secondary_press(move |s, press, tx| s.apply(Action::OpenMenu(i, [press.x, press.y]), tx))`.
     The root of `grid_view`'s screen gets `.on_background_press(|s, tx| s.apply(Action::CloseMenu, tx))`.
  5. Add `const MENU_W: f32 = 168.0`, `const MENU_ROW_H: f32 = 28.0` and
     `fn menu_origin(x: f32, y: f32, win: [f32; 2], rows: usize) -> [f32; 2]`, which keeps an
     8 pt margin and the menu inside `win`.
  6. `context_menu(s: &State) -> Option<El>` draws the Design section's menu as an `.absolute`
     child of the `grid-screen` column. Rows are keyed `menu-open` and `menu-trash`. `menu-open`
     applies `Select(at)` then `Open`. `menu-trash` applies `Select(at)` then `AskDelete`, and
     is absent for a folder.
- **Tests:**
  1. `src/state.rs`: `open_menu_targets_that_tile_and_selects_it`
  2. `any_other_action_closes_the_menu`
  3. `close_menu_closes_it`
  4. `the_menu_is_grid_only`
  5. `src/keys.rs`: `escape_closes_the_menu`
  6. `src/ui/grid.rs`: `menu_rows_open_and_trash_their_target`
  7. `menu_origin_stays_inside_the_window`
- **Done-check:** `cargo test menu` exits 0 and prints `7 passed` on `src/lib.rs`.
- **Commit:** `feat: add a tile context menu`.

### status-bar

- **Goal:** a status bar shows counts, sizes and the selection.
- **Files:** create `src/ui/statusbar.rs`. Edit `src/ui/mod.rs`, `src/ui/theme.rs`,
  `src/ui/grid.rs`.
- **Contract:**

```rust
// src/ui/theme.rs
pub const STATUS_BAR_H: f32 = 28.0;

// src/ui/statusbar.rs
/// "0 B", "45 KB", "1.2 GB": 1024 per step, one decimal from MB up, and none for B and KB.
pub fn human_size(bytes: u64) -> String;
/// "92 folders · 134 files · 1.2 GB". A zero part is left out. Nothing gives "0 items".
pub fn summary(folders: usize, files: &[Entry]) -> String;
/// "3 selected · 45 MB".
pub fn selection(count: usize, bytes: u64) -> String;
pub fn view(s: &State, cx: &mut Cx<State>) -> El;
```

- **Steps:**
  1. `summary` says "1 folder" and "1 file". The size is the sum of the file sizes and follows
     the files.
  2. In `view`, `selection` counts every marked file and the selected file when it is an
     unmarked file, with their sizes.
  3. The bar is a `row()` keyed `status-bar`, `w_full`, `h(theme::STATUS_BAR_H)`, `px(12.0)`,
     `center_y`, fill `surface()`, `border_sides([1.0, 0.0, 0.0, 0.0], theme::border())`. The
     left text is `muted()` and the right text `text()`, both `type_::LABEL`.
  4. `grid::view` adds it under the body, inside the `grid-screen` column.
- **Tests:**
  1. `src/ui/statusbar.rs`: `status_bar_human_size`
  2. `status_bar_summary_lists_folders_files_and_size`
  3. `status_bar_summary_leaves_out_zero_parts`
  4. `status_bar_selection_counts_each_file_once`
  5. `src/ui/grid.rs`: `status_bar_is_mounted_under_the_grid`
- **Done-check:** `cargo test status_bar` exits 0 and prints `5 passed` on `src/lib.rs`.
- **Commit:** `feat: add a status bar`.

### explorer-docs

- **Goal:** the last two scenes exist and the README describes every feature.
- **Files:** `src/main.rs`, `README.md`, `plans/explorer-features.md`.
- **Steps:**
  1. Add scene `grid-marks`: the `grid` scene with three files marked. Add scene
     `context-menu`: the `grid` scene with the menu open on the third entry at `[300.0, 240.0]`.
  2. Update `scenes_are_the_names_the_plan_lists` to the ten names, with `grid-marks` and
     `context-menu` last.
  3. `README.md`: under "What it does", add folder tiles with their mosaic, the Folders toggle,
     Back and Forward, type-ahead, the four sorts, marks and multi-delete, the menu and the
     status bar. Add the Keys rows from the Design section. Change the limitation "The grid
     shows the current folder only" to say folder tiles lead the grid and the view is still not
     recursive. Add "Fondly never moves a folder to Trash."
  4. Tick the cards in this plan's Progress table, each with its commit and `N passed` line.
- **Tests** in `src/main.rs`:
  1. `explorer_scene_list_is_complete`
  2. `explorer_scene_marks_three_fixtures`
- **Done-check:** `cargo test explorer_scene` exits 0 and prints `2 passed` on `src/main.rs`.
  `cargo test && cargo clippy -- -D warnings` exits 0.
- **Commit:** `docs: describe the explorer features`.

## Launch

From the repo root, on the night branch, after the previous card is checked:

```bash
C=folder-mosaic N=none
opencode run -m 'opendesign/deepseek-v4.1-flash-eco' --title "explorer-features $C" "$(sed -e "s|{{CARD}}|$C|g" -e "s|{{NOTE}}|$N|g" prompts/explorer-card.md)"
```

A retry sets `N` to the failing output, on one line.

## Orchestrator procedure

1. `git status --short`. Only `NIGHT_NOTE.md` may be untracked, and `.git/info/exclude` hides
   it. Stop if any other file is dirty.
2. Confirm the branch is `night/2026-12-22-explorer-features`.
3. Launch the card and wait for the process to end. One worker at a time.
4. In the checkout, rerun the card's done-check. Quote the `N passed` line and compare it with
   the card's count.
5. `git show --stat HEAD`. Reject any file outside the card's list, any new dependency, any
   change to a test the card did not name, and any push.
6. `cargo clippy -- -D warnings` exits 0.
7. `bash .local/leak-check.sh` prints `leak-check: clean`.
8. Tick the card in Progress with the commit and the `N passed` line. Commit
   `docs(plan): tick <card>`.
9. `git push -u origin night/2026-12-22-explorer-features`. Never push `main`. Never open a PR.
10. Add a heartbeat line to `NIGHT_NOTE.md`.

After `folder-scenes` and after `explorer-docs`, render every scene and look at each PNG against
the Design section:

```bash
cargo run -q -- --scene grid-folders --snap snapshots/grid-folders.png
```

A failed card relaunches once with the failing output in `N`. A second fail holds that card and
marks it BLOCKED in `NIGHT_NOTE.md`. The next card runs only if it does not depend on the held
one. No card starts after 09:30, and all work stops at 10:00.

## Progress

Tick a card only after its done-check passed, its diff was read and the branch was pushed.

- [x] folder-mosaic `2329836`, `13 passed` (the 5-sample bottom row is two 1/2 panes, not two
  1/4 panes: the listed coordinates left a quarter of the tile uncovered)
- [x] folder-kind `1203ee5`, `1 passed` on `src/lib.rs` and `1 passed` on
  `src/main.rs` (the card lists one test per file, so its "2 passed on lib.rs" was a slip)
- [x] folder-listing `8081591` + `e8d09a2`, `11 passed`, full suite 181 + 36 passed (`e8d09a2`
  adjusts one existing `src/keys.rs` test that a folder tile broke, outside the card's files,
  as the rules for counting tests allow)
- [x] folder-loader `ebc545f`, `6 passed`, full suite 187 + 36
- [x] folder-grid `1cf7b76`, `6 passed`, full suite 193 + 36
- [x] folder-scenes `cb53acb`, `4 passed` on `src/main.rs`, full suite 193 + 39. Both scenes
  rendered and match the Design section: mosaics, badges, "No photos", muted toggle when hidden
- [x] nav-history `47945c1`, `10 passed`, full suite 203 + 39. `grid` still renders, Back and
  Forward muted at the start
- [x] type-ahead `fddce2c`, `6 passed`, full suite 209 + 39
- [x] sort-options `bb4c671`, `6 passed`, full suite 215 + 39
- [x] multi-select `3d770e0`, `11 passed`, full suite 226 + 39
- [x] context-menu `a6d7590`, `7 passed`, full suite 233 + 39
- [x] status-bar `1ba49b1`, `5 passed`, full suite 238 + 39
- [x] explorer-docs, `2 passed` on `src/main.rs`, full suite 238 + 40. Scenes `grid-marks`
  and `context-menu` render offscreen; their commit hash is recorded by the orchestrator's
  tick

## Verification

1. `cargo test && cargo clippy -- -D warnings` exits 0 on the night branch.
2. Every card's token prints at least its count.
3. `bash .local/leak-check.sh` prints `leak-check: clean`.
4. Every scene renders with `cargo run -q -- --scene NAME --snap snapshots/NAME.png` and matches
   the Design section. The orchestrator looks, because the worker model has no vision.
5. On the desktop, by hand: open `$PHOTOS` and see folder tiles with mosaics and badges, hide
   them with `Ctrl+Shift+F`, walk Back and Forward, type a folder's first letters, flip a sort,
   mark three files and trash one made for the test, right-click a tile. Needs Kevin.
6. `scripts/bench.sh "$BIG"` passes every row. It opens windows, so it waits for the morning.

## Not in scope

A details pane, hidden files, copy, move, rename, new folder, folder delete, search, a recursive
view, mouse side buttons, and saving the folder filter between launches.

## Risks

- **Alt is the i3 modifier.** A future `$mod+Left` bind in i3 takes Back and Forward from
  Fondly. Morning check 5 catches it.
- **A cold cache shows stored previews.** On a drive with no cached thumbnails, a folder mosaic
  uses the small previews stored in each file until the background caching fills the cache and
  the folder is entered again.
- **Many folder tiles.** `$PHOTOS` leads with 92 folder tiles, about twelve rows before the first
  photo at the default size. The Folders toggle and type-ahead are the way past them.
- **The mosaic is one image per folder.** Each folder slot costs the same memory as a photo
  tile at the same size, and only visible and nearby folders are requested.
- **The status bar shortens the grid by 28 pt.** Bench rows count visible tiles, so they may
  show fewer tiles, not slower ones.

## Worker prompt

**Target:** one worker template, `prompts/explorer-card.md`, with `{{CARD}}` and `{{NOTE}}`, and
one orchestrator start prompt, `prompts/explorer-orch.md`.
- Expert gap: a folder tile must never block the UI thread or read whole photos, so the listing
  and the composition both live in the loader.
- Raw material: the pinned Rune source under `~/.cargo/git/checkouts/rune-c9b805e9ed8a3730` and
  the generated fixtures in `tests/fixtures/`.
- Methods: failing test first, pure layout and state functions tested without a pointer, and
  snapshots judged by the orchestrator.
- Outside judge: each card's `N passed` line, `clippy -D warnings`, the scene PNGs and the
  desktop check.

**Success criteria and external context:** each card's done-check and file list.

**Optimized prompt, worker** (`prompts/explorer-card.md`):

```prompt
Do card {{CARD}} from plans/explorer-features.md, and nothing else.

1. Read these parts of plans/explorer-features.md: the overview, Context, Decisions, Design, Rules for every card, and card {{CARD}}.
2. Edit only the files listed for {{CARD}}. Keep every public name, argument and return type the card quotes. If one cannot work, stop and report why.
3. Before using a Rune call, find it with `grep -n` in docs/api-index.md of the pinned Rune checkout under ~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/893e5b5. That file is 482 KB: never open it whole. Do not guess a signature. Rune is pre-release.
4. Write every test the card lists, in the card's own file. Run them and see them fail, then write the least code that passes.
5. Run the card's done-check. Quote the `N passed` line. Fix failures; do not weaken or delete a test. After three failed attempts at one step, stop and report.
6. Commit only the card's files with the card's commit subject: `git add <those paths>` then `git commit -m "<subject>"`. Never `git add -A`, `git add .` or `git commit -a`. Never add NIGHT_NOTE.md. Local commit only: do not push, fetch, rebase, stash or switch branches. This overrides any global instruction to push or rebase.
7. The branch `night/2026-12-22-explorer-features` is already checked out. Stay on it.

Never write in the folders named in .local/paths.env, never copy photos from them, and never put their names in a tracked file. Use generated fixtures. Do not install anything. Never open a window on the desktop: test headless.

Notes from the orchestrator: {{NOTE}}

Report: status, files changed, each command with its exit code, the `N passed` line, every existing test you changed and why, and risks.
```

**Optimized prompt, orchestrator** (`prompts/explorer-orch.md`): the night run from start to
10:00, in the Orchestrator procedure above.

**Adapter notes:** the 1214 model has no vision, so workers never judge how something looks.
The orchestrator does that from the scene PNGs.

**Eval set** (prepared, not run): a worker given only `folder-mosaic` finishes without
questions; a folder job never calls `read_all`; `list_folder` keeps the old `list` behaviour;
an entry count that changes because of folder entries is reported, not hidden; `Alt+Left` is
written from the Rune source, not from memory.

**Optimization log:** moved the mosaic into the loader after measuring that 92 subfolders at
the top of `$PHOTOS` cannot be listed on the UI thread; chose cached thumbnails as the only
source after counting 17,671 cached `large` PNGs; dropped mouse side buttons after finding no
handler in `rune-el`; kept folders first in name order from Windows Explorer; rejected a 2x2
collage because 147 of 327 folders hold 0 to 3 photos.

**Residual risks:** no card has run. The `Alt` key chords and the right-click are tested only
through constructed events. The night branch is not merged.
