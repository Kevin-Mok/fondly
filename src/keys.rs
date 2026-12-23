//! The keymap. Card S4b.
use crate::listing::Layout;
use crate::naming::NewKind;
use crate::state::State;
use crate::types::{Action, Screen};
use rune::{Key, KeyEvent, Tx};

/// Applies the action for `ev`. Returns true if the key was used.
pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // The confirm dialog owns the keyboard while it is open: Escape cancels it, and every
    // other key goes to whichever dialog button has focus.
    if s.confirm_delete.is_some() {
        if matches!(ev.key, Key::Escape) {
            s.apply(Action::CancelDelete, tx);
            return true;
        }
        return false;
    }
    if s.naming.is_some() {
        // This runs before the name field hears the key, so leave it everything else.
        if matches!(ev.key, Key::Escape) {
            s.apply(Action::CancelNew, tx);
            return true;
        }
        return false;
    }
    let picking = s.pick.is_some();
    if s.pick.as_ref().is_some_and(|pick| pick.overwrite.is_some()) {
        if matches!(ev.key, Key::Escape) {
            s.apply(Action::PickKeep, tx);
            return true;
        }
        return false;
    }
    if picking && s.screen == Screen::Grid {
        if matches!(ev.key, Key::Enter) && ev.mods.ctrl {
            s.apply(Action::PickAccept, tx);
            return true;
        }
        if matches!(ev.key, Key::Escape) && s.menu.is_none() && s.col_menu.is_none() {
            // Esc during a drag ends the drag, which Rune reports to it.
            if s.marquee.is_some() {
                return false;
            }
            s.apply(Action::PickCancel, tx);
            return true;
        }
        if tx.focused() == Some("pick-name") {
            return false;
        }
        if matches!(&ev.key, Key::Text(text) if text == " ") && s.typed.is_empty() {
            s.apply(Action::PickPreview, tx);
            return true;
        }
    }
    if s.screen == Screen::Grid {
        let action = if ev.is_command('n') {
            Some(Action::AskNew(if ev.mods.shift {
                NewKind::Folder
            } else {
                NewKind::File
            }))
        } else if ev.is_command('h') {
            Some(Action::ToggleHidden)
        } else if ev.is_command('1') {
            Some(Action::SetLayout(Layout::List))
        } else if ev.is_command('2') {
            Some(Action::SetLayout(Layout::Grid))
        } else if ev.is_command('t') && s.layout == Layout::List {
            Some(Action::ToggleThumbs)
        } else {
            None
        };
        if let Some(action) = action {
            s.apply(action, tx);
            return true;
        }
    }
    if ev.is_command('f') && ev.mods.shift {
        s.apply(Action::ToggleFolders, tx);
        return true;
    }
    if ev.is_command('=') || ev.is_command('+') {
        s.apply(Action::ZoomIn, tx);
        return true;
    }
    if ev.is_command('-') {
        s.apply(Action::ZoomOut, tx);
        return true;
    }
    if ev.is_command('0') {
        s.apply(Action::ZoomReset, tx);
        return true;
    }
    if ev.is_command('b') {
        s.apply(Action::Sidebar, tx);
        return true;
    }
    if ev.is_command('a') && !ev.mods.shift {
        if s.screen != Screen::Grid {
            return false;
        }
        s.apply(Action::MarkAll, tx);
        return true;
    }
    let action = match &ev.key {
        // Alt+Left and Alt+Right walk the folder history, in the grid only.
        Key::Left if ev.mods.alt => {
            if s.screen != Screen::Grid {
                return false;
            }
            Action::HistoryBack
        }
        Key::Right if ev.mods.alt => {
            if s.screen != Screen::Grid {
                return false;
            }
            Action::HistoryForward
        }
        Key::Function(5) => Action::Rescan,
        Key::Left => Action::Move(-1),
        Key::Right => Action::Move(1),
        Key::Up if s.screen == Screen::Grid => Action::Row(-1),
        Key::Down if s.screen == Screen::Grid => Action::Row(1),
        Key::Up => Action::Move(-1),
        Key::Down => Action::Move(1),
        Key::Home => Action::First,
        Key::End => Action::Last,
        Key::Enter => Action::Open,
        Key::Delete => Action::AskDelete,
        Key::Backspace if s.screen == Screen::Viewer => Action::Back,
        Key::Backspace => Action::Parent,
        Key::Escape if s.screen == Screen::Viewer => Action::Back,
        Key::Escape if s.menu.is_some() || s.col_menu.is_some() => Action::CloseMenu,
        Key::Escape => return false,
        Key::Function(11) => Action::FullScreen,
        Key::Text(text) if s.screen == Screen::Viewer => {
            if text == "1" {
                Action::ActualSize
            } else if text.eq_ignore_ascii_case("r") {
                if ev.mods.shift {
                    Action::RotateCcw
                } else {
                    Action::RotateCw
                }
            } else {
                return false;
            }
        }
        // Type-ahead takes letters in the grid; Shift only makes them uppercase.
        Key::Text(text) if s.screen == Screen::Grid => {
            if ev.mods.alt || ev.mods.ctrl || ev.mods.cmd || ev.mods.logo {
                return false;
            }
            Action::Type(text.clone())
        }
        _ => return false,
    };
    s.apply(action, tx);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Action, Screen, Sort};
    use rune::{Key, Mods};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, UNIX_EPOCH};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let mut p = std::env::temp_dir();
            p.push(format!(
                "fondly-s4b-keys-{}-{}-{}",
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

        fn file(&self, name: &str, secs: u64) -> PathBuf {
            let p = self.0.join(name);
            fs::write(&p, vec![0u8; 3]).expect("write temp file");
            let f = fs::OpenOptions::new().write(true).open(&p).expect("open");
            let t = UNIX_EPOCH + Duration::from_secs(secs);
            f.set_times(fs::FileTimes::new().set_modified(t))
                .expect("set mtime");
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

    fn state_at(dir: &Path, files: &[&str]) -> State {
        let mut s = State::new(dir.to_path_buf());
        s.sort = Sort::NameAsc;
        let mut tx = Tx::default();
        s.apply(Action::Go(dir.to_path_buf()), &mut tx);
        assert_eq!(s.entries.len(), files.len());
        s
    }

    fn press(s: &mut State, ev: KeyEvent) -> (bool, Tx) {
        let mut tx = Tx::default();
        let used = on_key(s, &ev, &mut tx);
        (used, tx)
    }

    fn key(k: Key) -> KeyEvent {
        KeyEvent {
            key: k,
            mods: Mods::NONE,
        }
    }

    fn command(c: char) -> KeyEvent {
        KeyEvent {
            key: Key::Command(c),
            mods: Mods::CMD,
        }
    }

    fn text(t: &str) -> KeyEvent {
        key(Key::Text(t.into()))
    }

    fn shifted_text(t: &str) -> KeyEvent {
        KeyEvent {
            key: Key::Text(t.into()),
            mods: Mods::SHIFT,
        }
    }

    #[test]
    fn command_zoom_keys_work_on_both_screens() {
        let tmp = TempDir::new("zoom");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = state_at(tmp.path(), &["a.jpg"]);
        s.grid_w = 1_000.0;
        let (used, _) = press(&mut s, command('='));
        assert!(used);
        assert!((s.cell - 240.0).abs() < 0.001);
        let (used, _) = press(&mut s, command('+'));
        assert!(used);
        let (used, _) = press(&mut s, command('-'));
        assert!(used);
        let (used, _) = press(&mut s, command('0'));
        assert!(used);
        assert_eq!(s.cell, crate::zoom::DEFAULT_CELL);

        s.screen = Screen::Viewer;
        let (used, _) = press(&mut s, command('+'));
        assert!(used);
        assert!(s.view.zoom > 1.0);
        let (used, _) = press(&mut s, command('0'));
        assert!(used);
        assert!((s.view.zoom - 1.0).abs() < 0.001);
    }

    #[test]
    fn arrows_move_the_grid_selection_and_stop_at_the_edges() {
        let tmp = TempDir::new("arrows-grid");
        for (i, n) in ["a.jpg", "b.jpg", "c.jpg"].iter().enumerate() {
            tmp.file(n, 1_700_000_100 + i as u64);
        }
        let mut s = state_at(tmp.path(), &["a.jpg", "b.jpg", "c.jpg"]);
        s.cols = 2;
        let (used, _) = press(&mut s, key(Key::Right));
        assert!(used);
        assert_eq!(s.selected, 1);
        let (used, _) = press(&mut s, key(Key::Right));
        assert!(used);
        assert_eq!(s.selected, 2);
        let (used, _) = press(&mut s, key(Key::Right));
        assert!(used);
        assert_eq!(s.selected, 2, "no wrap");
        let (used, _) = press(&mut s, key(Key::Left));
        assert!(used);
        assert_eq!(s.selected, 1);
        let (used, _) = press(&mut s, key(Key::Down));
        assert!(used);
        assert_eq!(s.selected, 2);
        let (used, _) = press(&mut s, key(Key::Up));
        assert!(used);
        assert_eq!(s.selected, 0);
    }

    #[test]
    fn arrows_move_the_viewer_and_stop_at_the_ends() {
        let tmp = TempDir::new("arrows-viewer");
        for (i, n) in ["a.jpg", "b.jpg", "c.jpg"].iter().enumerate() {
            tmp.file(n, 1_700_000_100 + i as u64);
        }
        let mut s = state_at(tmp.path(), &["a.jpg", "b.jpg", "c.jpg"]);
        let mut tx = Tx::default();
        s.apply(Action::Open, &mut tx);
        assert_eq!(s.screen, Screen::Viewer);
        let (used, _) = press(&mut s, key(Key::Right));
        assert!(used);
        assert_eq!(s.selected, 1);
        let (used, _) = press(&mut s, key(Key::Right));
        assert!(used);
        assert_eq!(s.selected, 2);
        let (used, _) = press(&mut s, key(Key::Right));
        assert!(used);
        assert_eq!(s.selected, 2, "no wrap");
        let (used, _) = press(&mut s, key(Key::Left));
        assert!(used);
        assert_eq!(s.selected, 1);
    }

    #[test]
    fn home_and_end_go_to_the_first_and_last_item() {
        let tmp = TempDir::new("home-end");
        for (i, n) in ["a.jpg", "b.jpg", "c.jpg"].iter().enumerate() {
            tmp.file(n, 1_700_000_100 + i as u64);
        }
        let mut s = state_at(tmp.path(), &["a.jpg", "b.jpg", "c.jpg"]);
        let (used, _) = press(&mut s, key(Key::End));
        assert!(used);
        assert_eq!(s.selected, 2);
        let (used, _) = press(&mut s, key(Key::Home));
        assert!(used);
        assert_eq!(s.selected, 0);
    }

    #[test]
    fn enter_opens_images_and_videos_by_kind() {
        let tmp = TempDir::new("enter");
        tmp.file("a.jpg", 1_700_000_100);
        tmp.file("b.mp4", 1_700_000_101);
        let mut s = state_at(tmp.path(), &["a.jpg", "b.mp4"]);
        let (used, _) = press(&mut s, key(Key::Enter));
        assert!(used);
        assert_eq!(s.screen, Screen::Viewer);
        let (used, tx) = press(&mut s, key(Key::Enter));
        assert!(used);
        assert!(tx.cold().is_none(), "the image stays in the viewer");
        assert_eq!(s.screen, Screen::Viewer);
        let mut tx = Tx::default();
        s.apply(Action::Back, &mut tx);
        s.selected = 1;
        let (used, tx) = press(&mut s, key(Key::Enter));
        assert!(used);
        assert_eq!(s.screen, Screen::Grid);
        assert!(tx.cold().is_some(), "a video opens externally");
    }

    #[test]
    fn escape_and_backspace_navigate_by_screen() {
        let tmp = TempDir::new("esc");
        let inner = tmp.dir("inner");
        tmp.file("a.jpg", 1_700_000_100);
        fs::write(inner.join("b.jpg"), vec![0u8; 3]).expect("write");
        let mut s = state_at(&inner, &["b.jpg"]);
        let (used, _) = press(&mut s, key(Key::Escape));
        assert!(!used, "Esc does nothing in the grid");
        let (used, _) = press(&mut s, key(Key::Backspace));
        assert!(used);
        assert_eq!(s.dir, tmp.path(), "Backspace goes to the parent");
        // The parent lists `inner` as a folder tile first, so pick the file to open.
        s.selected = 1;
        assert_eq!(s.entries[s.selected].name.as_ref(), "a.jpg");
        let mut tx = Tx::default();
        s.apply(Action::Open, &mut tx);
        assert_eq!(s.screen, Screen::Viewer);
        let (used, _) = press(&mut s, key(Key::Escape));
        assert!(used);
        assert_eq!(s.screen, Screen::Grid);
        s.apply(Action::Open, &mut tx);
        let (used, _) = press(&mut s, key(Key::Backspace));
        assert!(used);
        assert_eq!(s.screen, Screen::Grid);
    }

    #[test]
    fn viewer_letters_type_in_the_grid_but_never_zoom() {
        let tmp = TempDir::new("viewer-keys");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = state_at(tmp.path(), &["a.jpg"]);
        for ev in [text("1"), text("r"), shifted_text("R")] {
            let (used, _) = press(&mut s, ev);
            assert!(used, "type-ahead takes these letters in the grid");
        }
        assert_eq!(s.view, crate::zoom::View::default());
        let mut tx = Tx::default();
        s.apply(Action::Open, &mut tx);
        let (used, _) = press(&mut s, text("1"));
        assert!(used);
        assert!(s.actual_pending);
        let (used, _) = press(&mut s, text("r"));
        assert!(used);
        assert_eq!(s.view.quarter_turns, 1);
        let (used, _) = press(&mut s, shifted_text("R"));
        assert!(used);
        assert_eq!(s.view.quarter_turns, 0);
    }

    #[test]
    fn f11_toggles_full_screen_on_both_screens() {
        let tmp = TempDir::new("f11");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = state_at(tmp.path(), &["a.jpg"]);
        let (used, tx) = press(&mut s, key(Key::Function(11)));
        assert!(used);
        assert!(tx.cold().is_some());
        s.screen = Screen::Viewer;
        let (used, tx) = press(&mut s, key(Key::Function(11)));
        assert!(used);
        assert!(tx.cold().is_some());
    }

    #[test]
    fn delete_asks_before_trashing_on_both_screens() {
        let tmp = TempDir::new("delete");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = state_at(tmp.path(), &["a.jpg"]);
        let (used, _) = press(&mut s, key(Key::Delete));
        assert!(used);
        assert_eq!(s.confirm_delete, Some(vec![s.entries[0].path.clone()]));
        let (used, _) = press(&mut s, key(Key::Escape));
        assert!(used);
        assert!(s.confirm_delete.is_none());
        s.screen = Screen::Viewer;
        let (used, _) = press(&mut s, key(Key::Delete));
        assert!(used);
        assert!(s.confirm_delete.is_some());
    }

    #[test]
    fn the_delete_dialog_leaves_its_keys_to_the_dialog() {
        let tmp = TempDir::new("dialog-keys");
        for (i, n) in ["a.jpg", "b.jpg", "c.jpg"].iter().enumerate() {
            tmp.file(n, 1_700_000_100 + i as u64);
        }
        let mut s = state_at(tmp.path(), &["a.jpg", "b.jpg", "c.jpg"]);
        s.selected = 1;
        let (used, _) = press(&mut s, key(Key::Delete));
        assert!(used);
        let confirm = s.confirm_delete.clone().expect("dialog");
        for ev in [
            key(Key::Right),
            key(Key::Down),
            key(Key::Left),
            key(Key::Home),
            key(Key::End),
            key(Key::Enter),
            key(Key::Tab),
            text(" "),
            text("q"),
        ] {
            let (used, _) = press(&mut s, ev);
            assert!(!used, "the focused dialog button gets the key");
        }
        assert_eq!(s.selected, 1, "the selection never moved");
        assert_eq!(s.confirm_delete, Some(confirm), "nothing was confirmed");
        let (used, _) = press(&mut s, key(Key::Escape));
        assert!(used, "Escape is the dialog's own cancel key");
        assert!(s.confirm_delete.is_none());
    }

    #[test]
    fn ctrl_b_toggles_the_sidebar() {
        let tmp = TempDir::new("sidebar");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = state_at(tmp.path(), &["a.jpg"]);
        let (used, _) = press(&mut s, command('b'));
        assert!(used);
        assert!(!s.sidebar);
        let (used, _) = press(&mut s, command('b'));
        assert!(used);
        assert!(s.sidebar);
    }

    #[test]
    fn ctrl_shift_f_hides_folder_tiles() {
        let tmp = TempDir::new("folders-chord");
        tmp.dir("album");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = State::new(tmp.path().to_path_buf());
        let mut tx = Tx::default();
        s.apply(Action::Go(tmp.path().to_path_buf()), &mut tx);
        assert!(s.show_folders);
        assert_eq!(s.entries[0].kind, crate::types::Kind::Folder);
        let ev = KeyEvent {
            key: Key::Command('f'),
            mods: Mods::CMD | Mods::SHIFT,
        };
        let (used, _) = press(&mut s, ev);
        assert!(used, "Ctrl+Shift+F was left to the app");
        assert!(!s.show_folders);
        assert!(
            s.entries
                .iter()
                .all(|e| e.kind != crate::types::Kind::Folder),
            "folder tiles stayed after the chord"
        );
    }

    #[test]
    fn ctrl_f_leaves_folder_tiles_alone() {
        let tmp = TempDir::new("folders-ctrl-f");
        tmp.dir("album");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = State::new(tmp.path().to_path_buf());
        let mut tx = Tx::default();
        s.apply(Action::Go(tmp.path().to_path_buf()), &mut tx);
        assert!(s.show_folders);
        let (used, _) = press(&mut s, command('f'));
        assert!(!used, "Ctrl+F alone stays unused");
        assert!(s.show_folders);
        assert_eq!(s.entries[0].kind, crate::types::Kind::Folder);
    }

    #[test]
    fn unhandled_keys_are_left_for_the_app() {
        let tmp = TempDir::new("unhandled");
        tmp.file("a.jpg", 1_700_000_100);
        let mut s = state_at(tmp.path(), &["a.jpg"]);
        let before = s.view;
        let (used, tx) = press(&mut s, key(Key::Function(24)));
        assert!(!used);
        assert!(tx.cold().is_none());
        assert_eq!(s.view, before);
    }

    /// The card's own test, under a `typing` module so `cargo test typing` runs it.
    mod typing {
        use super::*;

        #[test]
        fn typing_reaches_the_grid_only() {
            let tmp = TempDir::new("typing-keys");
            tmp.file("apple.jpg", 1_700_000_100);
            tmp.file("banana.jpg", 1_700_000_101);
            let mut s = state_at(tmp.path(), &["apple.jpg", "banana.jpg"]);
            let (used, _) = press(&mut s, text("q"));
            assert!(used, "the grid types plain letters");
            assert_eq!(s.typed, "q");
            let mut tx = Tx::default();
            s.apply(Action::Open, &mut tx);
            assert_eq!(s.screen, Screen::Viewer);
            assert!(s.typed.is_empty(), "opening clears the buffer");
            let (used, _) = press(&mut s, text("q"));
            assert!(!used, "the viewer leaves q to the app");
            assert!(s.typed.is_empty(), "the viewer never types");
        }
    }

    /// The card's own tests, under a `history` module so `cargo test history` runs them all.
    mod history {
        use super::*;

        fn alt(k: Key) -> KeyEvent {
            KeyEvent {
                key: k,
                mods: Mods::ALT,
            }
        }

        #[test]
        fn alt_left_and_alt_right_walk_history_in_the_grid() {
            let tmp = TempDir::new("hist-arrows");
            let album = tmp.dir("album");
            tmp.file("z.jpg", 1_700_000_100);
            tmp.file("album/a.jpg", 1_700_000_101);
            tmp.file("album/b.jpg", 1_700_000_102);
            let mut s = State::new(tmp.path().to_path_buf());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            s.apply(Action::Go(tmp.path().to_path_buf()), &mut tx);
            let (used, _) = press(&mut s, alt(Key::Left));
            assert!(used);
            assert_eq!(s.dir, tmp.path(), "Back at the start goes nowhere");
            s.apply(Action::Go(album.clone()), &mut tx);
            assert_eq!(s.dir, album);
            let (used, _) = press(&mut s, alt(Key::Left));
            assert!(used, "Alt+Left was left to the app");
            assert_eq!(s.dir, tmp.path(), "Alt+Left went back");
            assert_eq!(&*s.entries[s.selected].path, album.as_path());
            let (used, _) = press(&mut s, alt(Key::Right));
            assert!(used, "Alt+Right was left to the app");
            assert_eq!(s.dir, album, "Alt+Right went forward");
            assert_eq!(s.selected, 0);
            assert_eq!(&*s.entries[0].name, "a.jpg");
        }

        #[test]
        fn alt_arrows_do_nothing_in_the_viewer() {
            let tmp = TempDir::new("hist-viewer");
            tmp.file("a.jpg", 1_700_000_100);
            let mut s = state_at(tmp.path(), &["a.jpg"]);
            let mut tx = Tx::default();
            s.apply(Action::Open, &mut tx);
            assert_eq!(s.screen, Screen::Viewer);
            let (used, _) = press(&mut s, alt(Key::Left));
            assert!(!used, "the viewer leaves Alt+Left free");
            assert_eq!(s.selected, 0);
            let (used, _) = press(&mut s, alt(Key::Right));
            assert!(!used, "the viewer leaves Alt+Right free");
            assert_eq!(s.selected, 0);
            assert_eq!(s.history_at, 0);
        }

        #[test]
        fn f5_lists_the_folder_again() {
            let tmp = TempDir::new("hist-f5");
            tmp.file("a.jpg", 1_700_000_100);
            let mut s = state_at(tmp.path(), &["a.jpg"]);
            tmp.file("b.jpg", 1_700_000_200);
            let (used, _) = press(&mut s, key(Key::Function(5)));
            assert!(used, "F5 was left to the app");
            assert_eq!(s.entries.len(), 2, "the new file was listed");
            assert_eq!(&*s.entries[1].name, "b.jpg");
        }
    }

    /// The card's own tests, under a `marked` module so `cargo test marked` runs them all.
    mod marked {
        use super::*;

        #[test]
        fn ctrl_a_marks_every_file_in_the_grid_only() {
            let tmp = TempDir::new("ctrl-a");
            tmp.dir("album");
            tmp.file("a.jpg", 1_700_000_100);
            tmp.file("b.jpg", 1_700_000_101);
            let mut s = state_at(tmp.path(), &["album", "a.jpg", "b.jpg"]);
            let (used, _) = press(&mut s, command('a'));
            assert!(used, "Ctrl+A was left to the app");
            assert_eq!(s.marked.len(), 2, "every file, and no folder");
            let shifted = KeyEvent {
                key: Key::Command('a'),
                mods: Mods::CMD | Mods::SHIFT,
            };
            let (used, _) = press(&mut s, shifted);
            assert!(!used, "Shift+Ctrl+A is left to the app");
            s.screen = Screen::Viewer;
            let (used, _) = press(&mut s, command('a'));
            assert!(!used, "Ctrl+A is not a viewer key");
        }
    }

    /// The card's own test, under a `menu` module so `cargo test menu` runs it.
    mod menu {
        use super::*;

        #[test]
        fn escape_closes_the_menu() {
            let tmp = TempDir::new("menu-escape");
            tmp.file("a.jpg", 1_700_000_100);
            let mut s = state_at(tmp.path(), &["a.jpg"]);
            let mut tx = Tx::default();
            s.apply(Action::OpenMenu(0, [30.0, 40.0]), &mut tx);
            assert!(s.menu.is_some());
            let (used, _) = press(&mut s, key(Key::Escape));
            assert!(used, "Esc closes the open menu");
            assert!(s.menu.is_none());
            let (used, _) = press(&mut s, key(Key::Escape));
            assert!(!used, "without a menu Esc stays unused in the grid");
        }
    }
}
