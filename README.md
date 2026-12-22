# Fondly

A native dark photo browser and viewer for Linux X11. Fondly shows one folder
at a time as a thumbnail grid, then opens a photo full screen with previous,
next, zoom, rotation, full screen and delete-to-Trash.

This is an early build. It is developed against the design, contract and
budgets in [`plans/fondly.md`](plans/fondly.md); that plan is the reference for
scope and performance targets. The targets have not been measured on the finished app yet.

## What it does

- **Grid of the current folder.** Square tiles show the real preview of each
  image or video, never a generic file icon. The tile size can grow until one
  photo fills the grid. Filenames are middle-truncated and hidden on very small
  tiles.
- **Sidebar.** Subfolders of the current folder, then bookmarks from the GTK
  bookmarks file. It can be hidden.
- **Video tiles.** A video shows a frame from its halfway point and a play
  badge. Opening it launches your default video player; videos do not play
  inside Fondly.
- **Viewer.** The image fills the window, with a peek of the previous and next
  image at the edges. A floating toolbar holds zoom, fit, previous, next,
  full screen, rotate left, rotate right and delete.
- **Grid and viewer together.** `Enter` opens the selected image; `Esc` returns
  to the grid scrolled to that image.
- **Real previews, cached ahead.** Previews are stored in the shared freedesktop
  thumbnail cache, so file managers that use the same cache can reuse them.
  Photos are not held up by slow video thumbnail work.
- **Careful with your files.** Fondly never writes inside a photo folder. The
  only allowed change is moving a file to Trash after you confirm in the app.
  Rotation changes the view only; it does not save a rotated file.

## Usage

```sh
fondly              # current directory
fondly PATH         # a folder opens the grid; a file opens the viewer
fondly --cache DIR  # build previews for DIR and its subfolders, no window
```

A bad path prints an error and exits with status 2.

## Keys

| Key | Grid | Viewer |
|---|---|---|
| `Ctrl` `+` / `-` / `0`, `Ctrl`+wheel | Thumbnail size up, down, reset | Zoom in, out, fit |
| Arrows, `Home`, `End` | Move selection | Previous, next, first, last |
| `Enter`, double-click | Open image; video opens the default player | — |
| Wheel, drag | Scroll | Zoom at pointer, pan |
| `Esc` | — | Back to the grid, scrolled to the current image |
| `Backspace` | Parent folder | Back to the grid |
| `1`, `R`, `Shift+R` | — | 100%, rotate right, rotate left |
| `F11` | Full screen | Full screen |
| `Delete` | Confirm, then Trash | Confirm, then Trash |
| `Ctrl+B` | Show or hide the sidebar | — |

## Build

Fondly is written in Rust and uses the pinned [Rune](https://github.com/anomalyco/rune)
revision in `Cargo.toml`. It runs on Linux X11 and draws with
Vulkan, so it needs a working Vulkan driver.

Requirements:

- Rust, using the toolchain pinned in `rust-toolchain.toml` (install with
  [rustup](https://rustup.rs)).
- Optional external tools:
  - `heif-thumbnailer` and `heif-convert` from libheif, for HEIC files. Without
    them, the built-in decoder is used.
  - `ffmpeg` and `ffprobe`, for video thumbnails.
  - A default video player, for opening videos.

Build a release binary:

```sh
cargo build --release
```

The binary is `target/release/fondly`. Run it from the repository, or install
it as described below.

## Install

```sh
./scripts/install.sh
```

The installer builds the release binary, copies it to the standard per-user XDG
bin directory (`$HOME/.local/bin`), and installs `fondly.desktop` into the
standard per-user applications directory
(`$HOME/.local/share/applications`). It does not use `sudo` and does not change
your default applications.

After installing, if the bin directory is not in your `PATH`, add it or invoke
the binary by its full path. To make Fondly the default handler for the image
and video types listed in `packaging/fondly.desktop`, run the `xdg-mime default`
command that the installer prints. That step is optional.

To uninstall, delete the installed `fondly` binary and `fondly.desktop` file.
Nothing else on the system is changed.

## The thumbnail cache

Fondly reads and writes the freedesktop thumbnail cache, under
`$XDG_CACHE_HOME/thumbnails` (or the standard per-user cache location when
`XDG_CACHE_HOME` is unset). Previews made by Fondly can therefore be reused by
other viewers that follow the same cache convention, and existing previews are
reused instead of generated again.

`fondly --cache DIR` builds previews for `DIR` and all of its subfolders with no
window, which is useful for preparing a whole photo tree before browsing it. It
prints counts for previews made, already cached, empty files and files with no
preview; it lists every file with no preview and exits with status 1 if there are
any. It is safe to stop and rerun: files that are already cached cost only a
lookup. It skips dotfolders, symlinks and other filesystems, never writes
failures to disk, and never writes inside the photo folders.

The cache is disposable. Deleting it costs only the time to rebuild the
previews.

## Limitations

- **Linux X11 only.** Wayland and other platforms are not supported.
- Opening a bookmark on a disconnected automounted drive can freeze the window
  until the mount times out.
- Videos open in an external player instead of playing in the app.
- The grid shows the current folder only, not a recursive view.
- Rotation is a view operation; files are never rewritten.
- Version 1 does not include editing, tags, search, albums, a filmstrip, copy,
  move or rename, or themes.

## License

MIT. See [`LICENSE`](LICENSE).
