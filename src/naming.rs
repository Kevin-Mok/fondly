//! Creating a named file or folder. Card `new-item-core`.
use crate::state::State;
use rune::{TextEdit, Tx};
use std::fs;
use std::path::{Path, PathBuf};

/// The longest name a file system here takes, in bytes.
const MAX_NAME_BYTES: usize = 255;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NewKind {
    File,
    Folder,
}

/// The open name dialog. Its text is `State::name_edit`.
#[derive(Clone, PartialEq, Debug)]
pub struct Naming {
    pub kind: NewKind,
    pub error: Option<String>,
}

/// Trims nothing. Rejects "", ".", "..", any '/' or NUL, and names over 255 bytes.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("a name is required".to_string());
    }
    if name == "." || name == ".." {
        return Err(format!("\"{name}\" is not a name"));
    }
    if name.contains('/') {
        return Err("a name cannot contain '/'".to_string());
    }
    if name.contains('\0') {
        return Err("a name cannot contain NUL".to_string());
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(format!("a name is at most {MAX_NAME_BYTES} bytes"));
    }
    Ok(())
}

/// Creates `name` in `dir`. Never replaces anything.
pub fn create(dir: &Path, kind: NewKind, name: &str) -> Result<PathBuf, String> {
    check_name(name)?;
    let path = dir.join(name);
    let made = match kind {
        NewKind::File => fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map(|_| ()),
        NewKind::Folder => fs::create_dir(&path),
    };
    match made {
        Ok(()) => Ok(path),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(format!("{name} already exists"))
        }
        Err(error) => Err(format!("couldn't create {name}: {error}")),
    }
}

/// `Action::AskNew`: opens the dialog with an empty name.
pub fn ask(s: &mut State, kind: NewKind, tx: &mut Tx) {
    s.name_edit = TextEdit::new("");
    s.naming = Some(Naming { kind, error: None });
    tx.focus("new-name", false);
}

/// `Action::ConfirmNew`: creates the item, lists the folder again and selects it.
pub fn confirm(s: &mut State, tx: &mut Tx) {
    let Some(naming) = s.naming.clone() else {
        return;
    };
    let name = s.name_edit.text.clone();
    let path = match create(&s.dir, naming.kind, &name) {
        Ok(path) => path,
        Err(error) => {
            if let Some(naming) = s.naming.as_mut() {
                naming.error = Some(error);
            }
            return;
        }
    };
    s.naming = None;
    // Keep the new item visible: a dotfile needs hidden files, a folder needs folder tiles.
    if name.starts_with('.') {
        s.show_hidden = true;
    }
    if naming.kind == NewKind::Folder {
        s.show_folders = true;
    }
    if s.relist(s.sort)
        && let Some(at) = s
            .entries
            .iter()
            .position(|e| e.path.as_ref() == path.as_path())
    {
        s.select(at, tx);
    }
}

/// `Action::CancelNew`.
pub fn cancel(s: &mut State) {
    s.naming = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys;
    use crate::types::Action;
    use rune::{Key, KeyEvent, Mods, TextEdit, Tx};
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let mut p = std::env::temp_dir();
            p.push(format!(
                "fondly-new-item-{}-{}-{}",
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

        fn file(&self, name: &str) -> PathBuf {
            let p = self.0.join(name);
            fs::write(&p, vec![0u8; 3]).expect("write temp file");
            p
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn loaded(dir: &Path) -> State {
        let mut s = State::new(dir.to_path_buf());
        let mut tx = Tx::default();
        s.apply(Action::Go(dir.to_path_buf()), &mut tx);
        s
    }

    fn ask(s: &mut State, kind: NewKind) {
        let mut tx = Tx::default();
        s.apply(Action::AskNew(kind), &mut tx);
    }

    fn confirm(s: &mut State) {
        let mut tx = Tx::default();
        s.apply(Action::ConfirmNew, &mut tx);
    }

    #[test]
    fn creates_a_file_of_any_extension() {
        let tmp = TempDir::new("any-file");
        for name in ["a.txt", "b.md", "noext"] {
            let path = create(tmp.path(), NewKind::File, name).expect("create the file");
            assert_eq!(path, tmp.path().join(name));
            assert!(path.is_file(), "{name} is a file");
        }
    }

    #[test]
    fn creates_a_folder() {
        let tmp = TempDir::new("folder");
        let path = create(tmp.path(), NewKind::Folder, "new folder").expect("create the folder");
        assert_eq!(path, tmp.path().join("new folder"));
        assert!(path.is_dir(), "the folder exists");
    }

    #[test]
    fn never_replaces_an_existing_file() {
        let tmp = TempDir::new("keep");
        let path = tmp.path().join("a.txt");
        fs::write(&path, b"keep me").expect("write the file");
        let error = create(tmp.path(), NewKind::File, "a.txt").expect_err("exists already");
        assert_eq!(error, "a.txt already exists");
        assert_eq!(fs::read(&path).expect("read the file"), b"keep me");

        fs::create_dir(tmp.path().join("stuff")).expect("create the folder");
        let error = create(tmp.path(), NewKind::Folder, "stuff").expect_err("exists already");
        assert_eq!(error, "stuff already exists");
    }

    #[test]
    fn rejects_bad_names() {
        let tmp = TempDir::new("bad");
        for name in ["", ".", "..", "a/b", "sub/b.txt", "a\0b"] {
            assert!(check_name(name).is_err(), "{name:?} is rejected");
        }
        assert!(
            check_name(&"a".repeat(256)).is_err(),
            "256 bytes is too long"
        );
        assert!(check_name(&"a".repeat(255)).is_ok(), "255 bytes fits");
        for name in ["a.txt", "noext", "a b", ".hidden"] {
            assert!(check_name(name).is_ok(), "{name:?} is allowed");
        }
        for name in ["", "a/b", "a\0b"] {
            assert!(
                create(tmp.path(), NewKind::File, name).is_err(),
                "{name:?} creates nothing"
            );
        }
    }

    #[test]
    fn new_item_is_selected() {
        let tmp = TempDir::new("select");
        tmp.file("a.jpg");
        let mut s = loaded(tmp.path());

        ask(&mut s, NewKind::File);
        assert!(s.naming.is_some(), "the dialog opened");
        s.name_edit = TextEdit::new("b.jpg");
        confirm(&mut s);
        assert!(s.naming.is_none(), "the dialog closed");
        assert!(tmp.path().join("b.jpg").is_file(), "the file exists");
        let at = s
            .entries
            .iter()
            .position(|e| &*e.name == "b.jpg")
            .expect("the created file is listed");
        assert_eq!(s.selected, at, "the created file is selected");

        // A dotfile turns on show_hidden, so it is visible.
        ask(&mut s, NewKind::File);
        s.name_edit = TextEdit::new(".dot.jpg");
        confirm(&mut s);
        assert!(s.show_hidden, "a dotfile turns hidden files on");
        assert!(s.naming.is_none(), "the dialog closed");
    }

    #[test]
    #[ignore = "needs other-kind"]
    fn created_dotfile_is_shown() {
        let tmp = TempDir::new("dotfile");
        tmp.file("a.jpg");
        let mut s = loaded(tmp.path());
        ask(&mut s, NewKind::File);
        s.name_edit = TextEdit::new(".dot.jpg");
        confirm(&mut s);
        let at = s
            .entries
            .iter()
            .position(|e| &*e.name == ".dot.jpg")
            .expect("the created dotfile is listed");
        assert_eq!(s.selected, at, "the created dotfile is selected");
    }

    #[test]
    fn letters_reach_the_name_field() {
        let tmp = TempDir::new("letters");
        tmp.file("a.jpg");
        let mut s = loaded(tmp.path());
        s.name_edit = TextEdit::new("old name");
        ask(&mut s, NewKind::File);
        assert_eq!(s.name_edit.text, "", "the dialog opens with an empty name");

        let mut tx = Tx::default();
        let letter = KeyEvent {
            key: Key::Text("n".into()),
            mods: Mods::NONE,
        };
        assert!(
            !keys::on_key(&mut s, &letter, &mut tx),
            "the field gets the letter"
        );

        let mut tx = Tx::default();
        let escape = KeyEvent {
            key: Key::Escape,
            mods: Mods::NONE,
        };
        assert!(
            keys::on_key(&mut s, &escape, &mut tx),
            "Escape is the dialog's own key"
        );
        assert!(s.naming.is_none(), "Escape cancelled");
    }
}
