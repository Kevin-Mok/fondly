//! How the window behaves while it is a picker. Card `pick-state`.
use crate::naming;
use crate::pick::{self, Pick, PickMode};
use crate::state::State;
use crate::types::{Kind, Screen};
use rune::{TextEdit, Tx};
use std::path::PathBuf;

/// Turns the window into a picker: sets `State::pick`, and in Save fills `State::pick_name` and
/// selects the name without its extension. Called before the first listing.
pub fn begin(s: &mut State, pick: Pick) {
    if pick.mode == PickMode::Save {
        s.pick_name = name_edit(&pick.name);
    }
    s.pick = Some(pick);
}

/// What the accept button would return now. Empty when nothing can be accepted.
pub fn choice(s: &State) -> Vec<PathBuf> {
    let Some(pick) = &s.pick else {
        return Vec::new();
    };
    match pick.mode {
        PickMode::Open => {
            if !s.marked.is_empty() {
                return s.marked.iter().map(|path| path.to_path_buf()).collect();
            }
            match s.entries.get(s.selected) {
                Some(e) if e.kind != Kind::Folder => vec![e.path.to_path_buf()],
                _ => Vec::new(),
            }
        }
        PickMode::Save => {
            let name = s.pick_name.text.as_str();
            match naming::check_name(name) {
                Ok(()) => vec![s.dir.join(name)],
                Err(_) => Vec::new(),
            }
        }
        PickMode::Dir => match s.entries.get(s.selected) {
            // A folder opens with its first entry highlighted, which nobody chose.
            Some(e) if e.kind == Kind::Folder && (s.picked || s.selected > 0) => {
                vec![e.path.to_path_buf()]
            }
            _ => vec![s.dir.clone()],
        },
    }
}

/// `Action::Open` on the selected entry while picking.
pub fn open(s: &mut State, tx: &mut Tx) {
    let Some(e) = s.entries.get(s.selected) else {
        return;
    };
    let kind = e.kind;
    let path = e.path.to_path_buf();
    let name = e.name.to_string();
    if kind == Kind::Folder {
        s.go(path);
        return;
    }
    match s.pick.as_ref().map(|pick| pick.mode) {
        // An app that asked for a file takes the one opened.
        Some(PickMode::Open) => accept(s, tx),
        // Save offers its name, so the app's own name is kept as a starting point.
        Some(PickMode::Save) => s.pick_name = name_edit(&name),
        // Dir lists folders only, so this is unreachable.
        _ => {}
    }
}

/// `Action::PickAccept`.
pub fn accept(s: &mut State, tx: &mut Tx) {
    let Some(pick) = s.pick.clone() else {
        return;
    };
    if pick.overwrite.is_some() {
        return;
    }
    if pick.mode == PickMode::Save {
        let name = s.pick_name.text.clone();
        if let Err(error) = naming::check_name(&name) {
            s.error = Some(error);
            return;
        }
        let target = s.dir.join(&name);
        if target.is_dir() {
            s.go(target);
            return;
        }
        if target.exists() {
            if let Some(pick) = &mut s.pick {
                pick.overwrite = Some(target);
            }
            return;
        }
    }
    let paths = choice(s);
    if paths.is_empty() {
        return;
    }
    answer(s, tx, &paths);
}

/// `Action::PickCancel`: quits without an answer.
pub fn cancel(s: &mut State, tx: &mut Tx) {
    let _ = s;
    tx.quit();
}

/// `Action::PickOverwrite`: answers with the file `Pick::overwrite` names.
pub fn overwrite(s: &mut State, tx: &mut Tx) {
    let Some(target) = s
        .pick
        .as_ref()
        .and_then(|pick| pick.overwrite.as_ref())
        .cloned()
    else {
        return;
    };
    answer(s, tx, &[target]);
}

/// Writes the answer and quits. A failure keeps the window open with the reason.
fn answer(s: &mut State, tx: &mut Tx, paths: &[PathBuf]) {
    let Some(pick) = s.pick.clone() else {
        return;
    };
    match pick::write_result(&pick, paths) {
        Ok(()) => {
            s.error = None;
            tx.quit();
        }
        Err(error) => s.error = Some(format!("couldn't answer the app: {error}")),
    }
}

/// The name field for `name`, with the stem rather than its extension selected.
fn name_edit(name: &str) -> TextEdit {
    let mut edit = TextEdit::new(name);
    let stem = match name.rfind('.') {
        // A leading dot is part of the name, not an extension.
        Some(at) if at > 0 => at,
        _ => name.len(),
    };
    edit.set_selection(0, stem);
    edit
}

/// `Action::PickKeep`: closes the replace question.
pub fn keep(s: &mut State) {
    if let Some(pick) = &mut s.pick {
        pick.overwrite = None;
    }
}

/// `Action::PickFilter`: lists the folder again with filter `index`.
pub fn filter(s: &mut State, index: usize) {
    let Some(pick) = &mut s.pick else {
        return;
    };
    if index >= pick.filters.len() {
        return;
    }
    pick.filter = Some(index);
    let sort = s.sort;
    s.relist(sort);
}

/// `Action::PickPreview`: shows the selected photo in the viewer. Uses `State::show_viewer`.
pub fn preview(s: &mut State) {
    if s.screen != Screen::Grid {
        return;
    }
    if s.entries
        .get(s.selected)
        .is_some_and(|e| e.kind == Kind::Image)
    {
        s.show_viewer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys;
    use crate::pick::{Filter, PickMode};
    use crate::types::{Action, Kind, Screen, Sort};
    use rune::{Key, KeyEvent, Mods, Shell, TextEdit};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let mut p = std::env::temp_dir();
            p.push(format!(
                "fondly-pick-state-{}-{}-{}",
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

    /// A picker over a folder of `files`, with its answer file outside that folder.
    struct Fixture {
        root: TempDir,
        out: PathBuf,
        s: State,
    }

    impl Fixture {
        fn new(
            tag: &str,
            mode: PickMode,
            multiple: bool,
            name: &str,
            folders: &[&str],
            files: &[&str],
        ) -> Self {
            let root = TempDir::new(tag);
            let list = root.dir("list");
            for folder in folders {
                fs::create_dir_all(list.join(folder)).expect("create folder");
            }
            for file in files {
                fs::write(list.join(file), vec![0u8; 3]).expect("write temp file");
            }
            let out = root.dir("answers").join("answer");
            let mut s = State::new(list.clone());
            s.sort = Sort::NameAsc;
            let mut tx = Tx::default();
            s.apply(Action::Go(list.clone()), &mut tx);
            begin(
                &mut s,
                Pick {
                    mode,
                    multiple,
                    out: out.clone(),
                    dir: Some(list),
                    name: name.to_string(),
                    title: "Pick".to_string(),
                    accept: "Open".to_string(),
                    filters: Vec::new(),
                    filter: None,
                    overwrite: None,
                },
            );
            // What `main` does after `begin`: the first listing did not know the filters.
            s.apply(Action::Rescan, &mut tx);
            Fixture { root, out, s }
        }

        fn at(&self, name: &str) -> PathBuf {
            self.s.dir.join(name)
        }

        fn filters(&mut self, filters: &[&str]) {
            let pick = self.s.pick.as_mut().expect("a picker");
            pick.filters = filters
                .iter()
                .map(|glob| Filter {
                    label: glob.to_string(),
                    globs: vec![glob.to_string()],
                })
                .collect();
            pick.filter = Some(0);
        }
    }

    fn quit(tx: &Tx) -> bool {
        tx.cold()
            .and_then(|cold| cold.shell)
            .is_some_and(|shell| shell == Shell::Quit)
    }

    fn key(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            mods: Mods::NONE,
        }
    }

    fn text(t: &str) -> KeyEvent {
        key(Key::Text(t.into()))
    }

    fn ctrl_enter() -> KeyEvent {
        KeyEvent {
            key: Key::Enter,
            mods: Mods::CTRL,
        }
    }

    fn focused_on_name() -> Tx {
        Tx {
            focused: Some("pick-name".into()),
            ..Tx::default()
        }
    }

    #[test]
    fn begin_selects_the_name_stem_in_save() {
        let f = Fixture::new(
            "begin-save",
            PickMode::Save,
            false,
            "cards-1.0.0.zip",
            &[],
            &[],
        );
        assert_eq!(f.s.pick_name.text, "cards-1.0.0.zip");
        assert_eq!(
            f.s.pick_name.selected(),
            "cards-1.0.0",
            "the extension stays"
        );
        let f = Fixture::new("begin-open", PickMode::Open, true, "", &[], &["a.jpg"]);
        assert_eq!(f.s.pick_name.text, "", "Open has no name field");
        assert_eq!(f.s.pick.as_ref().expect("picker").mode, PickMode::Open);
    }

    #[test]
    fn open_enters_a_folder_in_every_mode() {
        for (i, mode) in [PickMode::Open, PickMode::Save, PickMode::Dir]
            .into_iter()
            .enumerate()
        {
            let mut f = Fixture::new(&format!("enter-{i}"), mode, true, "", &["inner"], &[]);
            let inner = f.at("inner");
            assert_eq!(f.s.entries[0].name.as_ref(), "inner");
            let mut tx = Tx::default();
            f.s.apply(Action::Open, &mut tx);
            assert_eq!(f.s.dir, inner, "a folder is entered in {mode:?}");
            assert!(!quit(&tx), "entering is not an answer");
        }
    }

    #[test]
    fn open_on_a_file_accepts_in_open_mode() {
        let mut f = Fixture::new("open-accept", PickMode::Open, true, "", &[], &["a.jpg"]);
        let mut tx = Tx::default();
        f.s.apply(Action::Select(0), &mut tx);
        f.s.apply(Action::Open, &mut tx);
        assert!(quit(&tx));
        assert!(f.out.exists(), "the answer is written");
    }

    #[test]
    fn open_on_a_file_copies_its_name_in_save_mode() {
        let mut f = Fixture::new("open-name", PickMode::Save, false, "", &[], &["notes.jpg"]);
        let list = f.s.dir.clone();
        let mut tx = Tx::default();
        f.s.apply(Action::Select(0), &mut tx);
        f.s.apply(Action::Open, &mut tx);
        assert_eq!(f.s.pick_name.text, "notes.jpg");
        assert_eq!(f.s.pick_name.selected(), "notes", "the stem is selected");
        assert_eq!(f.s.dir, list, "Save stays in the folder");
        assert!(!quit(&tx), "Save does not accept on a file");
        assert!(!f.out.exists());
    }

    #[test]
    fn dir_mode_hides_files() {
        let f = Fixture::new("dir-files", PickMode::Dir, true, "", &["inner"], &["a.jpg"]);
        assert_eq!(f.s.entries[0].name.as_ref(), "inner");
        assert!(
            f.s.entries.iter().all(|e| e.kind == Kind::Folder),
            "Dir lists folders only"
        );
    }

    #[test]
    fn accept_returns_marked_files_else_the_selected_file() {
        let mut f = Fixture::new(
            "accept-open",
            PickMode::Open,
            true,
            "",
            &[],
            &["a.jpg", "b.jpg", "c.jpg"],
        );
        let mut tx = Tx::default();
        assert_eq!(choice(&f.s), vec![f.at("a.jpg")], "else the selected file");
        f.s.apply(Action::ToggleMark(2), &mut tx);
        f.s.apply(Action::ToggleMark(1), &mut tx);
        assert_eq!(
            choice(&f.s),
            vec![f.at("b.jpg"), f.at("c.jpg")],
            "in entry order"
        );

        let mut f = Fixture::new(
            "accept-folder",
            PickMode::Open,
            true,
            "",
            &["inner"],
            &["a.jpg"],
        );
        f.s.selected = 0;
        assert!(
            choice(&f.s).is_empty(),
            "a folder is not a file to answer with"
        );
    }

    #[test]
    fn save_choice_returns_the_folder_and_name() {
        let f = Fixture::new(
            "save-choice",
            PickMode::Save,
            false,
            "a.jpg",
            &[],
            &["a.jpg"],
        );
        assert_eq!(choice(&f.s), vec![f.at("a.jpg")]);
        let mut f = f;
        f.s.pick_name = TextEdit::new("");
        assert!(choice(&f.s).is_empty(), "an empty name cannot be accepted");
        f.s.pick_name = TextEdit::new("a/b.txt");
        assert!(choice(&f.s).is_empty(), "a slash cannot be accepted");
    }

    #[test]
    fn save_asks_before_replacing() {
        let mut f = Fixture::new("replace", PickMode::Save, false, "", &[], &["a.jpg"]);
        f.s.pick_name = TextEdit::new("a.jpg");
        let mut tx = Tx::default();
        f.s.apply(Action::PickAccept, &mut tx);
        let asked =
            f.s.pick
                .as_ref()
                .and_then(|pick| pick.overwrite.clone())
                .expect("the picker asks first");
        assert_eq!(asked, f.at("a.jpg"));
        assert!(!quit(&tx), "nothing is answered until the question is");
        assert!(!f.out.exists(), "nothing is written yet");
    }

    #[test]
    fn save_enters_a_folder_of_the_same_name() {
        let mut f = Fixture::new("save-folder", PickMode::Save, false, "", &["a.jpg"], &[]);
        f.s.pick_name = TextEdit::new("a.jpg");
        let mut tx = Tx::default();
        let inner = f.at("a.jpg");
        f.s.apply(Action::PickAccept, &mut tx);
        assert_eq!(
            f.s.dir, inner,
            "a folder of that name is entered, not replaced"
        );
        assert!(f.s.pick.as_ref().expect("picker").overwrite.is_none());
        assert!(!quit(&tx));
    }

    #[test]
    fn dir_accept_returns_the_selected_folder_else_the_current_folder() {
        let mut f = Fixture::new("dir-folder", PickMode::Dir, true, "", &["a", "inner"], &[]);
        assert_eq!(
            choice(&f.s),
            vec![f.s.dir.clone()],
            "the folder highlighted by default was never chosen"
        );
        let mut tx = Tx::default();
        f.s.apply(Action::Select(0), &mut tx);
        assert_eq!(choice(&f.s), vec![f.at("a")], "the clicked folder");
        f.s.apply(Action::Move(1), &mut tx);
        assert_eq!(choice(&f.s), vec![f.at("inner")], "the folder moved to");
        f.s.apply(Action::AskNew(naming::NewKind::Folder), &mut tx);
        f.s.name_edit = TextEdit::new("0-new");
        f.s.apply(Action::ConfirmNew, &mut tx);
        assert_eq!(choice(&f.s), vec![f.at("0-new")], "the folder just made");
        let f = Fixture::new("dir-empty", PickMode::Dir, true, "", &[], &[]);
        assert_eq!(
            choice(&f.s),
            vec![f.s.dir.clone()],
            "else the current folder"
        );
    }

    #[test]
    fn space_previews_a_photo_and_escape_returns() {
        let mut f = Fixture::new("preview", PickMode::Open, true, "", &[], &["a.jpg"]);
        let mut tx = Tx::default();
        f.s.apply(Action::PickPreview, &mut tx);
        assert_eq!(f.s.screen, Screen::Viewer);
        f.s.apply(Action::Back, &mut tx);
        assert_eq!(f.s.screen, Screen::Grid, "Esc returns to the grid");

        let mut f = Fixture::new("preview-folder", PickMode::Open, true, "", &["inner"], &[]);
        f.s.apply(Action::PickPreview, &mut tx);
        assert_eq!(f.s.screen, Screen::Grid, "a folder has no preview");
    }

    #[test]
    fn escape_in_the_grid_cancels_the_picker() {
        let mut f = Fixture::new("escape", PickMode::Open, true, "", &[], &["a.jpg"]);
        let mut tx = Tx::default();
        assert!(keys::on_key(&mut f.s, &key(Key::Escape), &mut tx));
        assert!(quit(&tx));
        assert!(!f.out.exists(), "cancelling writes nothing");
    }

    #[test]
    fn cancel_quits_and_writes_no_result() {
        let mut f = Fixture::new("cancel", PickMode::Open, true, "", &[], &["a.jpg"]);
        let mut tx = Tx::default();
        f.s.apply(Action::PickCancel, &mut tx);
        assert!(quit(&tx));
        // Closing the window without a result file is a cancel too, so nothing is written.
        assert!(!f.out.exists());
        assert!(
            f.s.pick.is_some(),
            "the picker is still what this window is"
        );
    }

    #[test]
    fn accept_writes_the_result_and_quits() {
        let mut f = Fixture::new("accept-writes", PickMode::Open, true, "", &[], &["a.jpg"]);
        let mut tx = Tx::default();
        f.s.apply(Action::Select(0), &mut tx);
        f.s.apply(Action::PickAccept, &mut tx);
        assert!(quit(&tx));
        let bytes = fs::read(&f.out).expect("the answer is written");
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("-\n"), "{text:?}");
        assert!(
            text.contains(&f.at("a.jpg").to_string_lossy().to_string()),
            "{text:?}"
        );
        assert!(f.s.error.is_none());
    }

    #[test]
    fn overwrite_answers_with_the_file_it_asked_about() {
        let mut f = Fixture::new("overwrite", PickMode::Save, false, "a.jpg", &[], &["a.jpg"]);
        let asked = f.at("a.jpg");
        if let Some(pick) = &mut f.s.pick {
            pick.overwrite = Some(asked.clone());
        }
        let mut tx = Tx::default();
        f.s.apply(Action::PickOverwrite, &mut tx);
        assert!(quit(&tx));
        let text = fs::read_to_string(&f.out).expect("the answer is written");
        assert!(
            text.contains(&asked.to_string_lossy().to_string()),
            "{text:?}"
        );
        assert!(f.s.error.is_none());
    }

    #[test]
    fn keep_closes_the_replace_question() {
        let mut f = Fixture::new("keep", PickMode::Save, false, "", &[], &["a.jpg"]);
        let asked = f.at("a.jpg");
        if let Some(pick) = &mut f.s.pick {
            pick.overwrite = Some(asked);
        }
        let mut tx = Tx::default();
        f.s.apply(Action::PickKeep, &mut tx);
        assert!(f.s.pick.as_ref().expect("picker").overwrite.is_none());
        assert!(!quit(&tx));
        assert!(!f.out.exists());
    }

    #[test]
    fn accept_with_nothing_to_answer_keeps_the_window_open() {
        let mut f = Fixture::new("nothing", PickMode::Open, true, "", &[], &[]);
        let mut tx = Tx::default();
        f.s.apply(Action::PickAccept, &mut tx);
        assert!(!quit(&tx));
        assert!(
            f.s.error.is_none(),
            "nothing failed, there was just no file"
        );
        assert!(!f.out.exists());
    }

    #[test]
    fn a_write_error_keeps_the_window_open() {
        let mut f = Fixture::new("write-error", PickMode::Open, true, "", &[], &["a.jpg"]);
        let gone = f.root.path().join("missing").join("answer");
        f.s.pick.as_mut().expect("picker").out = gone.clone();
        let mut tx = Tx::default();
        f.s.apply(Action::PickAccept, &mut tx);
        assert!(
            !quit(&tx),
            "the window stays open so the app still gets an answer"
        );
        assert!(f.s.error.is_some(), "the reason is shown");
        assert!(!gone.exists());
    }

    #[test]
    fn delete_is_off_in_the_picker() {
        let mut f = Fixture::new(
            "no-delete",
            PickMode::Open,
            true,
            "",
            &[],
            &["a.jpg", "b.jpg"],
        );
        let mut tx = Tx::default();
        f.s.apply(Action::ToggleMark(0), &mut tx);
        f.s.apply(Action::ToggleMark(1), &mut tx);
        f.s.apply(Action::AskDelete, &mut tx);
        assert!(f.s.confirm_delete.is_none(), "no delete dialog asks");
        assert_eq!(f.s.marked.len(), 2, "the marks stay");
    }

    #[test]
    fn single_pick_never_marks() {
        let mut f = Fixture::new(
            "single",
            PickMode::Open,
            false,
            "",
            &[],
            &["a.jpg", "b.jpg", "c.jpg"],
        );
        let mut tx = Tx::default();
        f.s.apply(Action::ToggleMark(1), &mut tx);
        assert_eq!(f.s.selected, 1, "a single pick only selects");
        f.s.apply(Action::ToggleCheck(2), &mut tx);
        f.s.apply(Action::MarkTo(2), &mut tx);
        f.s.apply(Action::MarkAll, &mut tx);
        assert!(f.s.marked.is_empty());
        assert_eq!(choice(&f.s).len(), 1, "one file is still the answer");
    }

    #[test]
    fn typing_a_name_does_not_move_the_grid() {
        let mut f = Fixture::new(
            "typing",
            PickMode::Save,
            false,
            "",
            &[],
            &["a.jpg", "b.jpg"],
        );
        let mut tx = focused_on_name();
        assert!(
            !keys::on_key(&mut f.s, &text("b"), &mut tx),
            "the name field gets the letter"
        );
        assert_eq!(f.s.selected, 0, "the grid did not move");
        assert!(f.s.typed.is_empty(), "no type-ahead ran");
        let mut tx = focused_on_name();
        assert!(
            keys::on_key(&mut f.s, &ctrl_enter(), &mut tx),
            "Ctrl+Enter still accepts"
        );
        assert!(
            f.s.pick.as_ref().expect("picker").overwrite.is_none(),
            "an empty name replaces nothing, so Escape still cancels"
        );
        let mut tx = focused_on_name();
        assert!(
            keys::on_key(&mut f.s, &key(Key::Escape), &mut tx),
            "Escape still cancels"
        );
        assert!(quit(&tx));
    }

    #[test]
    fn filter_picks_the_chosen_index() {
        let mut f = Fixture::new(
            "filter-index",
            PickMode::Open,
            true,
            "",
            &[],
            &["a.jpg", "b.mp4"],
        );
        f.filters(&["*.jpg", "*"]);
        let mut tx = Tx::default();
        f.s.apply(Action::PickFilter(1), &mut tx);
        assert_eq!(f.s.pick.as_ref().and_then(|pick| pick.filter), Some(1));
        f.s.apply(Action::PickFilter(7), &mut tx);
        assert_eq!(
            f.s.pick.as_ref().and_then(|pick| pick.filter),
            Some(1),
            "there is no seventh filter"
        );
    }

    #[test]
    fn filter_lists_only_matching_files() {
        let mut f = Fixture::new(
            "filter-list",
            PickMode::Open,
            true,
            "",
            &[],
            &["a.jpg", "b.mp4"],
        );
        f.filters(&["*.jpg", "*"]);
        let mut tx = Tx::default();
        f.s.apply(Action::PickFilter(0), &mut tx);
        assert_eq!(f.s.entries.len(), 1, "only the photo matches");
        assert_eq!(f.s.entries[0].name.as_ref(), "a.jpg");
    }
}
