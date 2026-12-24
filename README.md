# Fondly

A native, fast photo browser and viewer for Linux X11, written in Rust. Fondly
opens one folder at a time as a thumbnail grid, then a photo full screen with
previous, next, zoom, rotation, full screen and delete-to-Trash. Every file
type is listed, folder tiles preview what they hold, and Fondly can stand in
for the GTK Open and Save dialogs that Chrome, Electron apps and snaps show.

It is for people who want a keyboard-first way to look through large photo
folders without a heavyweight library app, and for anyone who wants a compact,
readable example of a Rust desktop app drawn on the GPU. This is an early
build, developed against the design, contract and budgets in
[`plans/fondly.md`](plans/fondly.md). That plan is the reference for scope and
performance targets, which have not been measured on the finished app yet.

## Screenshots

![Grid view: folder tiles with photo mosaics, marked files, an open tile menu and the status bar](docs/screenshots/grid.jpg)

*The grid. Folder tiles lead in name order and draw a mosaic of photos from
inside, marked files wear an accent ring, the tile menu opens in place, and the
status bar counts folders, files and size.*

![Viewer: a photo filling the window, a floating toolbar and a peek of the previous and next photos](docs/screenshots/viewer.jpg)

*The viewer. The photo fills the window, a peek of the neighbouring photos sits
at the edges, and the floating toolbar holds zoom, fit, prev, next, full screen,
rotate and delete.*

![List view with thumbnails and Name, Ext, Modified, Created, Size, Length and Items columns](docs/screenshots/list.jpg)

*The list view. Every entry keeps its thumbnail, a click on a column header
sorts it, and non-photo files such as a zip or a Markdown note are first-class
rows.*

These images come from the app's own headless snapshot scenes with a demo photo
set from [Lorem Picsum](https://picsum.photos) (Unsplash licence). No personal
photos are included.

### As the file picker

When an app such as Chrome asks for a file, Fondly opens in the same place
and returns the choice to the app. Open takes one or more files; Save takes a
name in the bottom bar.

![Open picker: a folder in list view with thumbnails, filter and Open button at the bottom](docs/screenshots/pick-open.jpg)

*Open. Pick one or several files; the bottom bar holds the file type filter,
Cancel and the Open button.*

![Save picker: the same list with a file name field in the bottom bar and a Save button](docs/screenshots/pick-save.jpg)

*Save. The name field starts with the name the app suggests, with the stem
selected, and Save writes the file in the folder shown.*

These two are headless snapshots of the picker, not a capture of Chrome's own
window.

## Tech Stack And Why Chosen

- **Rust, edition 2024, with the toolchain pinned in `rust-toolchain.toml`.**
  The result is one binary with no runtime or package-manager dependency,
  memory safety across the filesystem code, and predictable speed in large
  folders. The release profile in `Cargo.toml` keeps thin LTO and strips
  symbols.
- **The pinned [Rune](https://github.com/anomalyco/rune) revision in
  `Cargo.toml`.** Rune draws the interface with Vulkan on X11 and supplies the
  virtual grid, EXIF-upright decoding, image loading and headless PNG snapshots.
  That keeps Fondly's own code on browsing behaviour instead of window and canvas
  plumbing.
- **The freedesktop thumbnail cache** (`$XDG_CACHE_HOME/thumbnails`). Previews
  are ordinary thumbnails that file managers and other viewers already create and
  reuse, so Fondly never invents a private cache format and warms a cache other
  apps can read.
- **An XDG desktop portal bridge** (`packaging/fondly-portal`, Python plus D-Bus)
  for the Open and Save dialogs. Apps keep their own dialogs; the bridge asks
  Fondly for the path instead and falls back to GTK when Fondly is missing.
- **Optional system decoders** (`heif-thumbnailer`, `heif-convert`, `ffmpeg`,
  `ffprobe`). HEIC and video previews use mature external tools when they are
  installed, so the core dependency stays small.
- **Rust tests plus Rune snapshot scenes.** Unit tests cover the model and the
  key handling, and offscreen `--snap` scenes render whole screens to PNG, so UI
  changes can be checked on a machine with no display.

## Contents

- [Screenshots](#screenshots)
- [Tech Stack And Why Chosen](#tech-stack-and-why-chosen)
- [What it does](#what-it-does)
- [Usage](#usage)
- [Keys](#keys)
- [Build](#build)
- [Install](#install)
- [System file picker](#system-file-picker)
- [The thumbnail cache](#the-thumbnail-cache)
- [Limitations](#limitations)
- [License](#license)

## What it does

- **Grid of the current folder.** Square tiles show the real preview of each
  image or video, never a generic file icon. The tile size can grow until one
  photo fills the grid. Filenames are middle-truncated and hidden on very small
  tiles. Every other file type is a tile too, drawn plain with its extension in
  large text, and it sorts among the photos.
- **List view.** `Ctrl+1` shows rows with Name, Ext, Modified, Created and Size; `Ctrl+2` goes
  back to the grid. Click a column header to sort, and again to reverse. Right-click the header
  to turn columns on or off, including Length and Items. **Thumbnails** (`Ctrl+T`) swaps the
  previews for small icons.
- **Select several files.** Drag a box from empty space, click the checkboxes, or `Ctrl`+click.
  Hold `Ctrl` while dragging to add to the files already marked.
- **Folder tiles.** Subfolders lead the grid in name order, each a square tile
  filled edge to edge with a mosaic of up to five photos from the folder, or
  from its first subfolder when it has none of its own. A small folder badge
  marks a ready mosaic, and a folder with nothing to show reads "No photos".
  Enter or double-click opens one. The **Folders** toggle, or `Ctrl+Shift+F`,
  hides and shows them; the choice lasts until you close Fondly.
- **Back and Forward.** The top bar walks the folders you have visited, as
  `Alt+Left` and `Alt+Right` do. The buttons are muted when there is nowhere to
  go.
- **Sorts and type-ahead.** Date, Name, Type and Size sort the grid in both
  directions; clicking the active sort again flips it, and an arrow shows which
  way it sorts. Typing letters selects the first name that starts with them.
- **Marks and multi-delete.** `Ctrl`+click or `Shift`+click marks files (a
  `Shift`+click marks a range) and `Ctrl+A` marks every file. A marked file
  wears a faint accent ring. `Delete` asks once, then moves every marked file to
  Trash together.
- **Tile menu.** A right-click opens a small menu for that tile with **Open**,
  and **Move to Trash** for files. `Esc` or a click elsewhere closes it.
- **Status bar.** Under the grid it counts the folders and files and adds their
  size, such as "92 folders · 134 files · 1.2 GB", and shows how many files are
  selected and how large they are.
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
- **Careful with your files.** Fondly writes in a folder only when you create a
  file or folder, or confirm a move to Trash. It never overwrites a file. The
  app that asked for a Save writes that file, not Fondly. Rotation changes the
  view only; it does not save a rotated file. Fondly never moves a folder to
  Trash.

## Usage

```sh
fondly              # current directory
fondly PATH         # a folder opens the grid; a file opens the viewer
fondly --cache DIR  # build previews for DIR and its subfolders, no window
```

A bad path prints an error and exits with status 2. `fondly --help` prints the
full usage, including the `--pick` options that the portal bridge runs.

## Keys

| Key | Grid | Viewer |
|---|---|---|
| `Ctrl` `+` / `-` / `0`, `Ctrl`+wheel | Thumbnail size up, down, reset | Zoom in, out, fit |
| Arrows, `Home`, `End` | Move selection | Previous, next, first, last |
| `Alt+Left`, `Alt+Right` | Back, Forward | — |
| `Enter`, double-click | Open a folder, or an image; a video opens the default player | — |
| Wheel, drag | Scroll | Zoom at pointer, pan |
| `Esc` | Close the tile menu | Back to the grid, scrolled to the current image |
| `Backspace` | Parent folder | Back to the grid |
| `F5` | List the folder again | — |
| `Ctrl+Shift+F` | Show or hide folder tiles | — |
| Letters | Select the first name that starts with them | — |
| `Ctrl+A` | Mark every file | — |
| `Ctrl+N`, `Ctrl+Shift+N` | Create a new file, or a new folder | — |
| `Ctrl+H` | Show or hide hidden files | — |
| `Ctrl+1`, `Ctrl+2` | List view, or grid view | — |
| `Ctrl+T` | Show or hide thumbnails in the list | — |
| `Ctrl`+click, `Shift`+click | Mark or unmark one file, mark a range | — |
| Right-click | Open the menu for that tile | — |
| `1`, `R`, `Shift+R` | — | 100%, rotate right, rotate left |
| `F11` | Full screen | Full screen |
| `Delete` | Confirm, then Trash the marked files | Confirm, then Trash |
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
Nothing else on the system is changed, apart from the optional file picker
files described below.

### System file picker

Fondly can replace the GTK Open and Save dialogs that apps such as Chrome,
Electron apps and snaps show, so a pick opens as a floating Fondly window and
the chosen path is returned to the app. Every file type is listed and can be
created, and several files can be picked when the app asks for more than one.
Chrome and other apps fall back to the old GTK dialog when Fondly is missing or
crashes.

```sh
./scripts/install.sh --portal
```

The installer copies the D-Bus bridge to `$HOME/.local/bin/fondly-portal`, mode
0755, and writes the D-Bus service file
`$HOME/.local/share/dbus-1/services/org.freedesktop.impl.portal.desktop.fondly.service`.
It never runs `sudo`. The portal description belongs to root, so it prints the
one root command, with your checkout's path filled in:

```sh
sudo install -m 0644 /path/to/fondly/packaging/fondly.portal \
  /usr/share/xdg-desktop-portal/portals/fondly.portal
```

Then name Fondly for `FileChooser` in
`~/.config/xdg-desktop-portal/i3-portals.conf`, keeping `gtk` as the default
for everything else:

```ini
[preferred]
default=gtk
org.freedesktop.impl.portal.FileChooser=fondly;gtk
```

Finally reload i3 and restart the portal once:

```sh
i3-msg reload
systemctl --user restart xdg-desktop-portal
```

Without the flag, `./scripts/install.sh` changes nothing about the file picker.
The portal description and the service template are in `packaging/`.

In the picker, `Ctrl+N` creates a file, `Ctrl+Shift+N` creates a folder, and
`Ctrl+H` shows or hides hidden files. `Space` previews a photo, `Enter` accepts
a file or enters a folder, `Ctrl+Enter` accepts from anywhere, and `Esc` cancels; the bottom bar holds the name
field in a Save, the filter button, Cancel and the accept button. Delete is
disabled in the picker. The picker starts as a list with thumbnails on, while
the normal window starts in the grid, and each remembers its last view.

Fondly cannot cover apps that draw their own dialog. GIMP 2.10 links GTK2 and
calls `gtk_file_chooser_dialog_new` directly, so it never asks the portal and
keeps its own dialog. Print and app-chooser dialogs are not covered either.

To undo, delete the config and its source in your dotfiles, then restart the
portal; the GTK dialog returns at once:

```sh
rm -f ~/.config/xdg-desktop-portal/i3-portals.conf
systemctl --user restart xdg-desktop-portal
```

Also remove the files the installer added, if Fondly itself should go:

```sh
rm -f ~/.local/share/dbus-1/services/org.freedesktop.impl.portal.desktop.fondly.service
rm -f ~/.local/bin/fondly-portal
sudo rm -f /usr/share/xdg-desktop-portal/portals/fondly.portal
```

The root-owned description does nothing without the config.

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
- Folder tiles lead the grid, but the view is still not recursive: only the
  current folder and a tile per subfolder are listed.
- Rotation is a view operation; files are never rewritten.
- Version 1 does not include editing, tags, search, albums, a filmstrip, copy,
  move or rename, or themes.

## License

MIT. See [`LICENSE`](LICENSE).
