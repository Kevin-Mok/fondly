# Fondly: a fast native dark photo browser and viewer

Name chosen by Kevin: `fondly`. Status: approved 2026-12-21. Built by one 1214 OpenCode worker at a time, with GLM 5.4 in OpenCode as orchestrator.

## Context

pcmanfm shows cached thumbnails but is light-themed, wraps filenames badly (`.MP.jp-` / `g`) and has no real viewer. Windows Photo Viewer has the right viewing flow (previous, next, zoom, rotate, delete) but is not on Linux. The goal is one dark native app that does both, with no Electron, on this machine's photo drive: 4,950 images (3,267 jpg, 752 jpeg, 536 heic, 236 png, 159 webp) and about 1,650 videos in 95 folders.

Real folders are never named here. They are in `.local/paths.env` (git-ignored) as `PHOTOS` (top folder), `MIXED` (18 photos and 43 videos; its name ends in a space), `BIG` (312 images) and `SAMPLE` (34 photos). Load them with `. .local/paths.env`.

Decisions already made by Kevin:
- The grid shows the **current folder only**, as pcmanfm does. Subfolders are in the sidebar.
- Videos get a thumbnail **taken from the halfway point** and a play badge, and **open in the default player** (mpv).
- **Every image and video gets a real preview, cached ahead of time.** Never a generic icon like pcmanfm's.

Why pcmanfm showed none in `$MIXED` (checked live): 0 of its 61 photos and videos were cached and none were marked failed. pcmanfm was still running one `totem-video-thumbnailer` at a time on videos from other folders, and one video took over 9 s. Photos appear to wait behind those videos. Fondly must not share that design.

## Stack: Rust + Rune

The opencode reference is real, and half of it is usable today:

| Piece | What it is | Use it? |
|---|---|---|
| Blood | anomalyco's systems language | **No.** Compiler and standard library are not released; the README says "drops next week" |
| Rune | anomalyco's MIT Rust UI framework, which opencode's desktop app now runs on | **Yes.** Pin `rev = "893e5b5a5298a1bc47c9515e1919a74a85982417"` |

Rune already has most of this app, so little needs writing: `virtual_grid`, `pixels_fit`, `matched` (tile flies into the viewer), upright decoding from EXIF, HEIC through the installed `libheif.so.1`, `trash_paths`, `toggle_full_screen`, an X11 backend, and headless PNG snapshots for checks.

**About 10 MB:** that figure is for a server with no window (I found no public source for it). A GPU window costs more before any code runs. Measured here: kitty 54-59 MB PSS, pcmanfm 24 MB PSS. OpenCode claims 40 MB CPU plus 90 MB GPU for its Rune app on Windows. So the budget below is set relative to an empty Rune window.

**Fallback:** if card C0 fails on X11/NVIDIA, use `eframe` 0.38 with `glow`. Only `src/ui/*` and `main.rs` change.

## Prior art

| Repo | Stars | License | Borrow | Avoid |
|---|---|---|---|---|
| anomalyco/rune | 13.5k | MIT | `examples/hello`, `examples/matched`, `docs/api-index.md` | Unpinned `dev`; it is pre-release |
| Fan4Metal/qview | 6 | MIT | Idea: neighbour preload, GL mipmaps | 300 KB `app.rs` |
| woelper/oculante | 1.8k | MIT | Idea: texture handling | Editor features |
| easymodo/qimgv, nsxiv | 3.2k, 858 | GPL | Ideas only: keyboard flow | Copying code |

## Design

**Palette** (neutral charcoal, matches the saved preference; contrast computed): background `#0e0f11`, surface `#16181b`, raised `#1d2024`, border `#2a2e33`, text `#e6e8eb` (15.6:1), muted `#8b929a` (6.1:1), accent `#4c8dff` (6.0:1). Viewer background `#08090a`. No gradients, glow or taglines.

**Grid screen**
- Top bar, 44 pt: up button, clickable path, item count, sort menu (date, name), zoom slider.
- Sidebar, 220 pt, `Ctrl+B` hides it: subfolders of the current folder, then the 69 bookmarks in `~/.config/gtk-3.0/bookmarks`.
- Square cells, image fitted whole, corner radius 6, gap 12. One-line filename with `truncate_middle()`, hidden when the cell is under 120 pt. Selected tile has a 2 pt accent ring.
- **No generic icons.** A tile shows its real preview, or for a moment on a first visit a plain `surface` block while that preview is made.
- The only exception is a file with nothing in it to show. The drive has one, a 0-byte image; its tile says "Empty file".

**Viewer screen**
- Image fills the window. Left and right edges show a 72 pt peek of the **previous and next** image; click either to move.
- Floating bottom toolbar, hidden after 2 s without pointer movement: zoom, fit/100%, previous, full screen, next, rotate left, rotate right, delete.
- Opening flies the tile into place with `matched`. Previous and next switch with no animation, because speed matters more there.

**Keys**

| Key | Grid | Viewer |
|---|---|---|
| `Ctrl` `+` / `-` / `0`, `Ctrl`+wheel | Thumbnail size up, down, reset | Zoom in, out, fit |
| Arrows, `Home`, `End` | Move selection | Previous, next, first, last |
| `Enter`, double-click | Open image; video opens mpv | - |
| Wheel, drag | Scroll | Zoom at pointer, pan |
| `Esc` | - | Back to grid, scrolled to the current image |
| `Backspace` | Parent folder | Back to grid |
| `1`, `R`, `Shift+R` | - | 100%, rotate right, rotate left |
| `F11` | Full screen | Full screen |
| `Delete` | Confirm, then Trash | Confirm, then Trash |

**Safety:** the app never writes inside photo folders, except moving a file to Trash after a confirm. Rotation changes the view only, not the file.

## How it stays fast

1. **Shared thumbnail cache.** Read and write the freedesktop cache pcmanfm uses: `~/.cache/thumbnails/{normal,large,x-large,xx-large}` at 128, 256, 512 and 1024 px. The URI rule below matched GLib on all 6,601 files. Almost none of the drive is cached yet.
2. **Cache everything, not only what is on screen.** After the visible tiles, finish the current folder, then all its subfolders, at low priority. Opening the drive's top folder once therefore covers all 95 folders. `fondly --cache DIR` does the same from a terminal. Each file gets a 512 px thumbnail for Fondly and a 256 px one for pcmanfm, which reads only the `normal` and `large` folders. 1024 px is made only when zoomed that far. Subfolders are cached automatically only under a folder given on the command line or in the bookmarks, never from `$HOME`, `/` or a mount root, and at most 1,000 folders per visit.
3. **Photos never wait for videos.** Videos have their own 3 workers. Measured on `$MIXED`: all 43 videos done in 13.6 s.
4. **Unlimited thumbnail zoom.** Cell size runs from 96 pt to the full grid width, 1.2x per step. Up to 1024 px uses the cache; above that, decode the original at the drawn size, in memory only. The current smaller version stays on screen until the sharper one is ready.
5. **One photo reader.** The drive is a spinning USB disk, so many parallel reads would make it seek. One thread reads original photos; `min(cores - 2, 6)` threads decode. On a first visit it reads only the first 128 KB of each visible photo, shows the preview stored inside the file, and then reads whole files to make sharp thumbnails. Measured cold on the 80 newest `$BIG` JPEGs: 0.9 s for the starts against 3.0 s for whole files, and 67 of the 80 had a stored preview.
6. **Visible first.** Each scroll replaces the queue: visible tiles, then one screen ahead, then behind, then the background caching.
7. **Viewer preload.** Hold current, previous and next at window size, made with `Pixels::from_rgba` so the RAM copy stays. Rune frees hidden GPU-only images when the app is at rest, which would blank the next photo. Drop all three when the viewer closes. Load full resolution only when zoomed past fit.
8. **GPU-only pixels.** Grid tiles use `Pixels::from_rgba_gpu_only`, which drops the RAM copy after upload. `on_reload` queues a tile again only if it is on screen; otherwise it removes the slot.

**Budgets** (checked by `scripts/bench.sh` in card S8)

| Measure | Limit |
|---|---|
| Launch to first frame, warm | 200 ms |
| Visible tiles drawn, cached 312-image `$BIG` folder | 300 ms after first frame |
| First visit to `$BIG`, nothing cached: every visible photo has a preview / is sharp | 3 s / 6 s |
| First visit to `$HEIC`, nothing cached: every visible photo has a preview / is sharp | 6 s / 12 s |
| First visit, nothing cached: all of `$MIXED` (18 photos, 43 videos) | 25 s |
| Files with content but no preview after `--cache` | **0** |
| Next/previous, preloaded | 1 frame |
| Next/previous, not preloaded | JPEG 200 ms, HEIC 600 ms |
| RAM in the grid (PSS), 10 s after scrolling `$BIG` to the end | empty Rune window + 40 MB |
| GPU memory (`nvidia-smi`) | 300 MB |
| CPU at rest over 10 s | under 0.5% |

## Contract (committed first, in C0)

The signatures and types are the stubs committed in C0: `src/types.rs`, `src/fsmodel.rs`, `src/thumbs.rs`, `src/zoom.rs`, `src/loader.rs`, `src/state.rs`, `src/keys.rs` and `src/ui/*.rs`. Those files are the contract. Keep every public name, argument and return type; private helpers are free. `src/ui/theme.rs` holds every colour and size.

Test files are in `tests/fixtures/`, all generated: `orientation6.jpg` (upright is 32x64, red on top, blue below), `gradient.jpg|png|webp`, `heic-named.jpg` (really HEIC), `empty.jpg` (0 bytes), `truncated.jpg`, `embedded-preview.jpg` (orientation 6, red photo, stored preview is blue and upright 120x160), `one-keyframe.mp4` (4 s, red until 1.9 s then green, so its halfway frame is green).

**Verified Rune signatures**
- `El::virtual_grid(count, (w, h), |&S, i| -> Cow<str>, |&S, i| -> El)`, inside a `.scroll(ScrollSpec { stick_bottom: false })` parent
- `El::on_visible_rows_detail(|&mut S, VisibleRows| -> bool)`, `Tx::scroll_into_view(key)`
- `rune::raster_rgba_contain(&[u8], max_w, max_h, ImageLimits) -> Result<(u32, u32, Vec<u8>), ImageError>`: synchronous, upright, HEIC with the `heif` feature
- `El::on_layout_tx(|&mut S, [x, y, w, h], &mut Tx|)`, `Tx::after_presented(|&mut S, PresentedOutcome, &mut Tx|)`
- `encode_png_rgba8(w, h, &[u8])`, `App::on_key_capture(fn(&mut S, &KeyEvent, &mut Tx) -> bool)`, `AppHandle::update(FnOnce(&mut S, &mut Tx))`, `Tx::trash_paths(paths, on_result)`, `Tx::open_path(path)`
- On Linux, `Ctrl` + a character arrives as a command key: use `ev.is_command('=') || ev.is_command('+')`. In headless scripts write `"cmd": true`, not `"ctrl"`.

## Cards

Rules for every card: read this plan and only the files listed. Edit only those files. Write the test first and see it fail. No new dependency beyond those in C0. Report status, files, commands with exit codes, and risks.

Tests go in `#[cfg(test)] mod tests` in the card's own file. `cargo test NAME` exits 0 even when nothing matches, so every report quotes the `N passed` line, and the orchestrator checks N against the tests the card lists.

Workers commit locally and never push. The orchestrator pushes after reading the diff.

| Card | Files | Depends on | Order |
|---|---|---|---|
| C0 | all stubs, `Cargo.toml` | - | 0, orchestrator |
| S1 folders | `src/fsmodel.rs` | C0 | 1 |
| S2 cache | `src/thumbs.rs` | C0 | 2 |
| S3 zoom math | `src/zoom.rs` | C0 | 3 |
| S4 loader | `src/loader.rs` | S2 | 4 |
| S4b state | `src/state.rs`, `src/keys.rs` | S1, S3, S4 | 5 |
| S5 grid | `src/ui/grid.rs`, `src/ui/sidebar.rs` | S4b | 6 |
| S6 viewer | `src/ui/viewer.rs` | S4b | 7 |
| S7 wiring | `src/main.rs` | S5, S6 | 8 |
| S8 bench | `scripts/bench.sh` | S7 | 9 |
| S9 install | `packaging/fondly.desktop`, `scripts/install.sh`, `README.md` | S8 | 10 |

### C0: spike and contract (orchestrator, not a worker)
1. **Ask user:** install Rust with `rustup`. Rune pins 1.99.1.
2. `git init`. Copy this plan to `plans/fondly.md` and the two prompts below to `prompts/build-fondly.md` and `prompts/fondly-card.md`. Commit `docs(plan): add fondly`.
3. `Cargo.toml`: `rune` at the pinned rev with `features = ["heif"]`, and `md5`. Nothing else. Add `src/ui/theme.rs` with the palette, plus the contract with `todo!()` bodies.
4. Spike on the real desktop. All six must pass before any other card starts:
   - a window opens under i3 on the GTX 1070, and text is sharp at 135 dpi
   - one 4032x3024 image displays in full
   - one HEIC decodes
   - an idle window uses under 0.5% CPU over 10 s; if not, name the cause
    - a `virtual_grid` of 312 tiles scrolls smoothly: the slowest 5% of frames take under 33 ms in both passes (number agreed by Kevin, 2026-12-21)
   - a 12 MP JPEG through `raster_rgba_contain` at 512 px takes 150 ms or less
5. If only the JPEG time fails, **ask user** to install `libturbojpeg0-dev` and use the `turbojpeg` crate for scaled decoding. If the window or grid fails, switch to the fallback stack.
6. Results on 2026-12-21, with the spike in `.local/spike/`:
   - Pass: sharp text, a full 12.5 MP photo, HEIC decoding, and a 12.5 MP JPEG at 512 px in 132 ms. An empty 4K window uses 116 MB PSS and 16 MiB GPU at rest.
   - **Open, scrolling:** frames take 8 ms at the median but 83 ms or more for the slowest 5%, up to 222 ms. Two causes: the first upload of new tiles on the UI thread (up to 155 ms, gone on a second pass over the same tiles), and `Present` waits of up to 66 ms on 12 to 14 frames. Drawing 281 px tiles instead of 512 px cut the worst upload to 96 ms.
   - **Open, idle CPU:** 0.5% over 8 s in a visible window, which is the limit. Rune's `rune-gpu-warm` thread wakes about 100 times a second.
   - Rune draws nothing while i3 hides the window (`Skipped`, `Covered`), so every window measurement must first check that `_NET_WM_STATE` has no `_NET_WM_STATE_HIDDEN`.
    - Second run, 2026-12-21, after the first handoff.
    - Hidden display (`Xvfb :84`, script `.local/spike/xvfb-matrix.sh`), `SPIKE_TILE` 281, 512 and 640 by `SPIKE_AHEAD` 0.5 and 1.5: every first pass has uploads over 8 ms (5 to 18, worst 26 to 106 ms) and every second pass has none. `SPIKE_AHEAD=1.5` gave the lower upload total for all three tile sizes. With `SPIKE_HOLD=0` the spike exits with a segmentation fault after its last line, which does not affect the numbers.
    - Real desktop, `SPIKE_TILE=281 SPIKE_AHEAD=1.5 SPIKE_HOLD=20`: **not valid.** i3 reported `_NET_WM_STATE_HIDDEN` for the window when the scroll ended. Without mailbox: 297 frames, median 6.8 ms, slowest 5% 70.5 ms, max 154.9 ms; 3 uploads over 8 ms, worst 92 ms; `Present` over 16 ms on 15 frames, worst 60 ms; `Redraw` over 16 ms on 72 frames, worst 148 ms. With `RUNE_PRESENT_MODE=mailbox`: 0 redraws. Idle CPU read 0.4% over 10 s in both runs (`rune-gpu-warm` wakes about 1,000 times in 10 s), but a hidden window draws nothing, so that does not count.
    - Lesson: sample `_NET_WM_STATE` every half second during a desktop run, and keep the run only if no sample is hidden. `.local/spike/desktop-run.sh` does this; it is written but has not been run.
7. When both open points pass, record the numbers here and tick C0 under Progress.

### S1: folder listing
- Images: jpg, jpeg, png, webp, heic, heif, gif, bmp. Videos: mp4, mov, mkv, webm, m4v. Match any case. Skip dotfiles.
- `taken` comes from a date in the filename (`20YYMMDD` then `HHMMSS`, with optional `-`, `_`, space or `.` between parts), read as UTC, else from mtime. In a sample of 500 JPEGs here, the file date was wrong by more than a day for 81, and 80 of those had the date in the name. Ignore impossible dates.
- `DateDesc` sorts by `taken` then name. `NameAsc` compares digit runs as numbers, so `2.jpg` comes before `10.jpg`.
- `bookmarks`: lines are `file:///path Optional label`. Percent-decode, skip missing paths and non-`file:` lines.
- Tests: a filename date beats mtime, an impossible filename date falls back to mtime, mixed-case extensions, number order, a folder named `Spring Trip ` (trailing space), a missing directory returns `Err`.
- Done: `cargo test fsmodel` exits 0 and prints `N passed`, with N at least the number of tests listed above. Commit `feat: list folders and bookmarks`.

### S2: thumbnail cache
- `uri`: `file://` + path bytes. Leave `A-Z a-z 0-9 ! $ & ' ( ) * + , - . / : = @ _ ~` unescaped; every other byte is `%XX` uppercase.
- File name is `md5(uri)` in hex + `.png`. Folder comes from the tier. The cache root is `$XDG_CACHE_HOME/thumbnails`, or `~/.cache/thumbnails` if that is unset.
- A cached PNG is current if its `Thumb::MTime` text chunk equals `mtime`. pcmanfm's own video thumbnails have no such chunk, so without one, accept the PNG if it is newer than the original file.
- Never write a failure to disk.
- `quick` returns the preview stored inside a photo, upright, and is never cached because an edited photo can carry an old one. JPEG: find the EXIF block in `head`, take the image at IFD1 tags `0x0201` (offset) and `0x0202` (length), where offsets count from the TIFF header (`II` or `MM`, so read either byte order), and turn it by the main orientation tag `0x0112`. HEIC: run `heif-thumbnailer -s 512 FILE OUT.png`. Anything else returns `None`.
- `decode` picks the format from the file's first bytes, **never the extension**: 12 `.jpg` files on this drive are really HEIC. For HEIC up to 1024 px run `heif-thumbnailer -p -s N FILE OUT.png`; above that run `heif-convert -q 92 FILE OUT.jpg` and decode the result (0.32 s for 12 MP, against 0.95 s in Rune, which uses one thread). If the tool is missing, fails or leaves no `OUT`, use Rune's decoder. `OUT` is a uniquely named file in `$XDG_RUNTIME_DIR`, or the temporary folder if unset, and is always deleted. If Rune's decoder rejects a non-empty file, try `ffmpeg` on it. That opened both damaged JPEGs here. With this chain, 14 of the 15 files Pillow could not open still get a preview; the last one is the 0-byte file.
- `write`: insert two `tEXt` chunks, `Thumb::URI` and `Thumb::MTime`, at byte 33 (after the 8-byte signature and 25-byte IHDR). Chunk = big-endian length, `tEXt`, `key\0value`, CRC-32 of type and data. Write a temp file in the same folder, mode 0600, then rename.
- `video_frame` takes the frame at **half the duration**. Get the duration from `ffprobe -v error -show_entries format=duration -of csv=p=0 FILE`, and use 0 if it is missing. Then try these in order until one returns bytes, with a 20 s limit each:
  1. `ffmpeg -v error -threads 1 -skip_frame nokey -noaccurate_seek -ss HALF -i FILE OUT`
  2. `ffmpeg -v error -threads 1 -ss HALF -i FILE OUT`
  3. `ffmpeg -v error -threads 1 -i FILE OUT`

  `OUT` is `-an -sn -frames:v 1 -vf scale=N:N:force_original_aspect_ratio=decrease -f image2pipe -c:v png -`. Step 1 is fast but returns nothing when no keyframe follows the halfway point. Step 2 must not use `-noaccurate_seek`: on `one-keyframe.mp4` that returned the first frame (red) instead of the halfway one (green). In `$MIXED`, step 1 worked for 42 videos and step 2 for the other one; none needed step 3.
- Tests: URI fixtures with spaces, `'`, `(`, `#` and `é`; write then read; changed mtime returns `None`; an EXIF orientation 6 JPEG comes out upright; a folder name ending in a space; a HEIC named `.jpg` decodes; `one-keyframe.mp4` gives a green frame; `quick` on `embedded-preview.jpg` is blue and 120x160; `quick` on `gradient.jpg` is `None`; a 0-byte file returns `Err`.
- Done: `cargo test thumbs` exits 0 and prints `N passed`, with N at least the number of tests listed above. Commit `feat: share the freedesktop thumbnail cache`.

### S3: zoom math
- Tests: 20 steps up then 20 down returns to the start within 0.01 when no clamp is hit; clamps at 96 and `max`; `want_for(200, 1.4)` is `Thumb(XLarge)`; `want_for(900, 1.4)` is `Px(1280)`; the image point under the pointer stays put within 0.5 px after `zoom_at`; pan never shows empty space on an axis where the image is larger than the window; odd quarter turns swap width and height.
- Done: `cargo test zoom` exits 0 and prints `N passed`, with N at least the number of tests listed above. Commit `feat: add zoom and pan math`.

### S4: loader
- One reader thread for original photos. Three separate video workers, so a slow video never holds up a photo. Decoder threads: `min(cores - 2, 6)`, at least 1. Cache hits go straight to a decoder, because the cache is on the NVMe drive.
- `replace` swaps the whole queue. Jobs already running finish; a job not yet started and not in the new list is dropped.
- For `Want::Thumb`: try `read`. On a miss, the reader first reads 128 KB of every queued photo; a decoder calls `quick` and delivers the result under `Thumb(Normal)`, which the grid never asks for itself. Then the reader reads whole files; a decoder calls `decode`, delivers, and calls `write` for `XLarge` and `Large`. A failed `write` logs once.
- Only the reader thread and the video workers open originals, apart from the HEIC tools, which run right after the reader has read that file.
- `cache_tree` caches `dir`, then its subfolders breadth-first up to `max_folders`: 1 or 1,000 for `fill`, `usize::MAX` for `--cache`. It skips dotfolders, symlinks and other filesystems. It reports each file through `on_file` and stops when that returns false. `fill` and `--cache` both use it.
- `fill` runs only when `replace`'s queue is empty, and waits for it between files. Files already cached cost only a lookup.
- Remember failures by path and mtime until exit, so a broken file is tried once.
- Deliver with `AppHandle::update`. Keep at most 32 MB (`w*h*4`) of off-screen grid slots, dropping those farthest from `State::visible` first, and stop loading ahead when that is full. Never drop a slot that is on screen, or the viewer's current, previous and next.
- Put queue order and eviction in pure functions and test those: order kept, dropped jobs never run, on-screen slots survive, photos finish while all three video workers are blocked, `fill` yields to visible tiles, a failed file is not retried, `cache_tree` skips symlinks and dotfolders and stops when told.
- Done: `cargo test loader` exits 0 and prints `N passed`, with N at least the number of tests listed above. Commit `feat: load thumbnails off the UI thread`.

### S4b: state
- Implement `State::apply` for every `Action`. Only `apply`, the layout and visible-row handlers, and loader deliveries change state.
- `keys::on_key` maps the Keys table to actions and returns true when it used the key. No other file maps keys.
- `request` builds the job list for the current screen and passes it to `loader.replace`. Grid: visible, ahead, behind. Viewer: `Px(window longest side in device pixels)` for current, next, previous, plus `Px(8192)` for the current photo once zoom passes fit. Call it after any change to `cell`, `selected`, `screen`, `view`, `entries`, `win` or `visible`. Rune reports visible rows only when the range changes, so a zoom step alone would otherwise never ask for a sharper image.
- `request` leaves out any job whose exact slot is already in `slots`, because the loader does not check. Leaving the viewer (`Back`, `Go`, `Parent`) removes its `Px` slots, and moving to another photo removes `Px` slots outside current, previous and next.
- `ActualSize` uses the size of the `Px(8192)` slot, which is the original size. If it is not loaded, set `actual_pending`, request it, and apply it on arrival.
- `Move`, `Row`, `First`, `Last`, `Select` clamp to the list and never wrap. In the viewer they also reset `view`.
- `ZoomIn`, `ZoomOut`, `ZoomReset` change `cell` in the grid and `view` in the viewer (zooming about the window centre; pointer zoom calls `zoom::zoom_at` from the viewer itself).
- `Open` on an image goes to the viewer. `Open` on a video calls `Tx::open_path` and stays put. `Back` returns to the grid and scrolls to the selected tile.
- `Go(dir)` lists the folder, keeps the old folder and sets `error` if listing fails, clears `slots`, and calls `loader.fill(dir, deep)`. `deep` is true only at or below `root` or a bookmark, and false for `$HOME`, `/` and mount roots. `Parent` does the same for the parent folder and selects nothing outside the list.
- `SetSort` keeps the same file selected.
- `AskDelete` stores the selected path in `confirm_delete`; with an empty list it does nothing. While it is set, ignore every action except `ConfirmDelete`, `CancelDelete` and `Rescan`.
- `ConfirmDelete` trashes that stored path, never the current index. On success remove the entry by path and select the next one; on failure keep it and set `error`.
- `Rescan` lists the folder again, keeps the selection by path, drops slots of files whose mtime changed, and clears `confirm_delete` if its file is gone.
- Tests: each rule above, using a temporary folder and `loader: None`. Include a rescan that reorders files between `AskDelete` and `ConfirmDelete`, and arrow keys pressed while the dialog is open. Never trash a real file in a test: check the request, or use a file the test made.
- Done: `cargo test state` exits 0 and prints `N passed`, with N at least the number of tests listed above. Commit `feat: add app state`.

### S5: grid and sidebar
- Build the grid screen as designed. Tile key is the path. Each tile draws the best slot it has: the exact `Want`, else the largest other one, else a `surface` block. A `Failed` tile shows the filename and the reason as text on `surface`, never an icon.
- `on_visible_rows_detail` stores `visible` and calls `State::request`. `on_layout_tx` on the root stores `win` and `scale`; on the grid it stores `grid_w` and `cols`. The handlers call `request` only when a value changed.
- After a zoom step, call `Tx::scroll_into_view` on the selected tile.
- Headless tests: 5,000 entries mount fewer than 300 tiles; clicking tile 3 selects it; double-clicking a video calls `Tx::open_path`, not the viewer.
- Done: `cargo test grid` exits 0 and prints `N passed`, with N at least the number of tests listed above. Commit `feat: add thumbnail grid`.

### S6: viewer
- Build the viewer screen as designed. Edge peeks draw the largest slot available. At the first or last image, that side's peek is absent.
- Draw the largest slot available until the requested one arrives. `State::request` makes the requests.
- A video in the sequence shows its thumbnail with a play button; `Enter` opens it.
- Toolbar buttons have labels for screen readers and a visible focus ring.
- Headless tests, sending keys through `keys::on_key`: Right moves by one and stops at the end; Esc returns with the same item selected; rotating four times gives the original view.
- Done: `cargo test viewer` exits 0 and prints `N passed`, with N at least the number of tests listed above. Commit `feat: add photo viewer`.

### S7: wiring
- `fondly [PATH]`: a folder opens the grid; a file opens the viewer on it with its folder loaded; no argument opens the current directory; a bad path prints an error and exits 2.
- `fondly --cache DIR` calls `loader::cache_tree` on DIR and all subfolders with no window. It prints `made`, `already cached`, `empty files` and `no preview` counts, lists every `no preview` file, and exits 1 if there are any. It is safe to stop and rerun.
- Pass `keys::on_key` to `on_key_capture`. Set `app_id("fondly")`. Set `root` only when a path was given. Send `Action::Rescan` when the window regains focus.
- At the very start of `main`, before any thread, remove `DESKTOP_STARTUP_ID` when stdin is a terminal. Terminals pass on an old value, and i3 then opened the window behind the current tab, where Rune draws nothing.
- With `FONDLY_BENCH=1`, print `name milliseconds` for first frame, every visible tile has a preview, every visible tile is sharp, and each next/previous (key to `Tx::after_presented`, preloaded and not). Then scroll to the end, wait 10 s, print `ready`, and stay open until killed.
- Draw the delete confirm dialog and the error message over either screen.
- Scenes for snapshots: `grid`, `grid-large`, `viewer`, `viewer-zoomed`, `confirm-delete`, `empty`. They use generated images in `tests/fixtures/`, never Kevin's photos.
- Done: `cargo test && cargo clippy -- -D warnings` exits 0. Commit `feat: wire up fondly`.

### S8: bench
- `scripts/bench.sh [FOLDER]` prints each budget row with its limit, measured value and PASS or FAIL, and exits 1 on any FAIL. PSS comes from `/proc/PID/smaps_rollup`, GPU from `nvidia-smi`, and times from `FONDLY_BENCH=1` output. It takes the median of 5 launches for the launch row and one run for each other row, and it says before starting that windows will open.
- The "nothing cached" rows run on `$BIG`, `$HEIC` and `$MIXED` with `XDG_CACHE_HOME` set to a new temporary folder, so the real cache is never cleared. Before each, drop the folder's files from the page cache with `dd if=FILE iflag=nocache count=0 status=none`, which needs no root. The `--cache` row belongs to Verification step 5, not this script.
- Done: `scripts/bench.sh "$BIG"` exits 0. Commit `test: add performance budget check`.

### S9: install
- `scripts/install.sh` builds the release, copies the binary to `~/.local/bin` and the `.desktop` file to `~/.local/share/applications`. It does not change default apps; it prints the `xdg-mime default` command for Kevin to run.
- Done: `desktop-file-validate packaging/fondly.desktop` exits 0. Commit `feat: add installer and readme`.

**Launch the worker** (approved by Kevin: one at a time). Each card is a new process run from the repo root on `main`, with no worktrees. The only variable is `CARD`, and its value is the card ID:

Before S1, block accidental pushes from workers: `git remote set-url --push origin DISABLED`. The orchestrator pushes with `git push git@github.com:Kevin-Mok/fondly.git main` after `.local/leak-check.sh` exits 0.

```bash
C=S1   # then S2 S3 S4 S4b S5 S6 S7 S8 S9, each after the previous card is checked
opencode run -m 'opendesign/deepseek-v4.1-flash-eco' "$(sed "s/{{CARD}}/$C/g" prompts/fondly-card.md)"
```

## Progress

Tick a card only after the orchestrator has rerun its done-check and read its diff. Add the commit and the `N passed` line.

- [ ] C0 spike: contract committed; scrolling and idle CPU open
- [x] S1 folders — ce0d702, 8 passed
- [x] S2 cache — 2649128, 13 passed
- [x] S3 zoom math — 3d5a16c, 8 passed
- [x] S4 loader — 26d471a, 18 passed
- [x] S4b state — 55214c5, 32 passed
- [x] S5 grid — e488d30, 26 passed
- [x] S6 viewer — 58515b4, 37 passed
- [x] S7 wiring — f09c9eb, 189 passed
- [ ] S8 bench
- [x] S9 install — fab34a6, desktop-file-validate exits 0
- [ ] Verification 1 to 7

## Verification

1. `cargo test && cargo clippy -- -D warnings` exits 0 on merged `main`.
2. Render each scene with `--snap`. The orchestrator looks at every PNG against the Design section, because the 1214 worker model has no vision.
3. `scripts/bench.sh "$BIG"` passes every row.
4. Photos untouched: run this before and after a session with no deletes; the two hashes match.
   `find "$PHOTOS" -type f -printf '%p %s %T@\n' | sort | md5sum`
5. **Every file has a preview:** `fondly --cache "$PHOTOS"` exits 0 with `no preview: 0` and `empty files: 1`. Then snapshot `$MIXED` and check that every tile shows a real picture. Keep that snapshot out of Git.
6. Shared cache: open a folder in Fondly, then in pcmanfm. Its photo and video thumbnails should appear with no regeneration delay, from the 256 px files.
7. By hand on `$SAMPLE`: hold `Ctrl` `+` until one photo fills the grid, `Ctrl` `0`, `Enter`, hold Right through the folder, zoom at the pointer, `Esc`. No blank frames; the grid returns to the right photo.

## Worker prompt

**Target:** two prompts. `prompts/build-fondly.md` starts the build and goes to the orchestrator (GLM 5.4). `prompts/fondly-card.md` is the template for every 1214 worker.
- Expert gap: disk seeks and memory decide the speed, not the UI code.
- Raw material: the real photo drive, and Rune's API index at the pinned revision.
- Methods: failing test first, headless snapshots, profile before tuning.
- Outside judge: `bench.sh`, the `--cache` count, the before/after hash, and pcmanfm reading the same cache.

**Success criteria and external context:** each card's done-check and file list.

**Optimized prompt, orchestrator** (`prompts/build-fondly.md`):

```prompt
Build Fondly, a native dark photo browser and viewer for Linux X11, from plans/fondly.md.

Read plans/fondly.md in full first. It owns scope, contract, design, budgets and cards. If the code or a tool contradicts it, stop that card, state the conflict with evidence, and update the plan before continuing.

Order
1. Do card C0 yourself. Do not start another card until all six spike checks pass on the real desktop.
2. Run the cards in the table's order with one worker at a time, each a fresh process, using the launch command in the plan.
3. After each card, rerun its done-check yourself and read the full diff before starting the next one. A worker's report is not evidence. Check that the number of passing tests covers the card's list.
4. Push only after you have read the diff and run the leak search. Workers never push.

Method
- Look up every Rune call with grep in docs/api-index.md at the pinned revision before using it; the file is 482 KB, so never open it whole. Rune is pre-release, so memory of its API is unreliable.
- Write the failing test first.
- Judge the interface from rendered PNGs: snapshot every scene, look at it, and fix what differs from the Design section.
- Real previews are a hard requirement. Never ship a generic file icon as a fallback; find out why the file failed and extend the decode chain.
- When a budget fails, profile first and name the cause. Change one thing, then rerun scripts/bench.sh. Do not raise a limit to make it pass.

Limits
- Never write inside a photo folder. The only allowed change is moving a file to Trash after the user confirms in the app.
- Never commit or upload the user's photos, snapshots that contain them, or the folder names in .local/paths.env. This repo is public. Use generated fixtures.
- Ask before installing system packages, creating a GitHub repo or changing default apps.
- Leave out anything under "Not in version 1".

Finished means every Verification step in the plan has been run on merged main. Report each step with its command, exit code and measured value, then list what failed or was not checked.
```

**Optimized prompt, worker template** (`prompts/fondly-card.md`):

```prompt
Do card {{CARD}} from plans/fondly.md, and nothing else.

1. Read these parts of plans/fondly.md: Decisions, Design, How it stays fast, Contract, the rules above the card table, and card {{CARD}}.
2. Edit only the files listed for {{CARD}}. The Contract signatures are fixed. If one cannot work, stop and report why.
3. Before using a Rune call, find it with `grep -n` in docs/api-index.md of the pinned Rune checkout under ~/.cargo/git/checkouts. That file is 482 KB: never open it whole. Do not guess a signature.
4. Write every test the card lists, in the card's own file. Run them and see them fail, then write the least code that passes.
5. Run the card's done-check. Fix failures; do not weaken a test. After three failed attempts at one step, stop and report.
6. Commit only your files with the card's commit subject. Local commit only: do not push, fetch or rebase. This overrides any global instruction to push.

Never write in the folders named in .local/paths.env, never copy photos from them, and never put their names in a tracked file. Use generated fixtures. Do not install anything.

Report: status, files changed, each command with its exit code, the `N passed` line, and risks.
```

**Adapter notes:** the 1214 model has no vision, so workers never judge how something looks. The orchestrator does that from snapshots.

**Eval set** (prepared, not run): a worker given only S2 finishes without questions; a planted wrong Rune signature is caught by the API lookup; a file that fails to decode leads to a longer decode chain, not an icon; a failing budget leads to a profile, not a raised limit.

**Optimization log:** added separate photo and video workers, the halfway-frame chain and the zero-missing-previews check after inspecting `$MIXED`. Rejected as extra scope: a filmstrip, tags and in-app video.

**Residual risks:** neither prompt has been run. The contract stubs type-check, but no Rune call in a card has been compiled.

## Not in version 1

Recursive view, in-app video, editing, saving rotation, tags, search, albums, filmstrip, copy/move/rename, themes, Wayland testing, and a client/server split (one process is simpler and uses less memory).

## Risks

- **Rune is pre-release and moves daily.** The pin and C0 limit this. `dev` is never rewritten, so the pin stays valid.
- **The first full caching pass takes a while.** It reads 17 GB of photos plus part of about 1,650 videos. At the `$MIXED` rate the videos alone take about 9 minutes. The app stays usable, and later visits use the cache.
- **Cache growth on `/home`.** About 3 GB, at roughly 450 KB for each of 6,600 files in two sizes; 145 GB is free. If the cache is deleted, it is rebuilt.
- **iPhone HDR videos** may have flat-looking thumbnails, because the frame is not tone-mapped.
- **Rollback:** remove the binary and `.desktop` file. Nothing else on the system changes.

## Sources

[Blood](https://github.com/anomalyco/blood) · [Rune](https://github.com/anomalyco/rune) · [OpenCode 2.6.0 release](https://github.com/anomalyco/opencode/releases/tag/v2.6.0)
