//! The New file and New folder dialog. Card `new-item-ui`.
use crate::naming::{Naming, NewKind};
use crate::state::State;
use crate::types::Action;
use crate::ui::theme;
use rune::tok::type_;
use rune::{El, Tx, col, el, row, spacer, text, text_input};

/// One dialog button: a caption for the eye, a label for the screen reader, and its action.
fn button(key: &'static str, caption: &'static str, action: Action, accent: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(caption)
        .focusable(true)
        .h(28.0)
        .px(12.0)
        .radius(theme::RADIUS)
        .center_y()
        .fill(if accent {
            theme::accent()
        } else {
            theme::raised()
        })
        .focus_ring(2.0, 1.0, theme::accent())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.apply(action.clone(), tx);
            tx.instant();
        })
        .child(text(caption).color(theme::text()))
}

/// The dialog and its scrim, over the whole window.
pub fn dialog(s: &State, naming: &Naming) -> El {
    let title = match naming.kind {
        NewKind::File => "New file",
        NewKind::Folder => "New folder",
    };
    let field = text_input(&s.name_edit, type_::BODY)
        .key("new-name")
        .label("Name")
        .single_line()
        .autofocus()
        .w_full()
        .padding(8.0)
        .radius(theme::RADIUS)
        .fill(theme::raised())
        .border(1.0, theme::border())
        .focus_ring(2.0, 1.0, theme::accent())
        .on_edit(|s: &mut State| &mut s.name_edit)
        .on_submit(|s: &mut State, tx: &mut Tx| {
            s.apply(Action::ConfirmNew, tx);
            tx.instant();
        });
    let cancel = button("new-cancel", "Cancel", Action::CancelNew, false);
    let create = button("new-create", "Create", Action::ConfirmNew, true);
    let mut dialog = col()
        .key("new-dialog")
        .role("dialog")
        .label(title)
        .modal_tx(true, |s: &mut State, tx: &mut Tx| {
            s.apply(Action::CancelNew, tx);
            tx.instant();
        })
        .w(360.0)
        .padding(18.0)
        .gap(12.0)
        .radius(theme::RADIUS)
        .fill(theme::surface())
        .border(1.0, theme::border())
        .child(text(title).color(theme::text()))
        .child(field);
    if let Some(error) = &naming.error {
        dialog = dialog.child(
            text(error.to_string())
                .font(type_::LABEL)
                .color(theme::accent()),
        );
    }
    dialog = dialog.child(row().gap(8.0).child(spacer()).child(cancel).child(create));
    el().key("new-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(rune::Color::BLACK.alpha(0.45))
        .center()
        .child(dialog)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::naming::NewKind;
    use crate::ui::grid;
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, el};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "fondly-new-item-ui-{}-{}-{}",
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
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The dialog over a plain window, as `main::view` draws it.
    fn view(s: &State, _: &mut Cx<State>) -> El {
        let mut root = el().w_full().h_full();
        if let Some(naming) = &s.naming {
            root = root.child(dialog(s, naming));
        }
        root
    }

    /// The grid with the dialog over it, as `main::view` draws them.
    fn grid_with_dialog(s: &State, cx: &mut Cx<State>) -> El {
        let mut root = el().w_full().h_full().child(grid::view(s, cx));
        if let Some(naming) = &s.naming {
            root = root.child(dialog(s, naming));
        }
        root
    }

    /// Sends one key through the runtime, as a press from a person.
    fn press(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
    }

    /// Types one character at a time, so a field sees every press.
    fn type_text(rt: &mut Runtime<State>, text: &str) {
        for ch in text.chars() {
            press(rt, Key::Text(ch.to_string()));
        }
    }

    fn showing(rt: &Runtime<State>, key: &str) -> bool {
        rt.elements()
            .iter()
            .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
    }

    fn open_naming(dir: &Path, kind: NewKind) -> State {
        let mut s = State::new(dir.to_path_buf());
        s.naming = Some(Naming { kind, error: None });
        s
    }

    #[test]
    #[ignore = "needs new-item-core"]
    fn new_file_button_opens_the_dialog() {
        let dir = TempDir::new("button");
        let s = State::new(dir.path().to_path_buf());
        let mut rt = Runtime::new(s, grid_with_dialog, (1_200.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(showing(&rt, "new-file"), "the top bar has no New file button");
        rt.click("new-file");
        rt.frame(0.0);
        assert_eq!(
            rt.state.naming.as_ref().map(|naming| naming.kind),
            Some(NewKind::File),
            "New file did not open the dialog"
        );
        assert!(showing(&rt, "new-dialog"), "the dialog is not mounted");
    }

    #[test]
    #[ignore = "needs new-item-core"]
    fn typing_and_enter_creates_the_file() {
        let dir = TempDir::new("type-enter");
        let s = open_naming(dir.path(), NewKind::File);
        let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(
            rt.elements().iter().any(|element| {
                element.key.as_deref() == Some("new-name") && element.focused && !element.exiting
            }),
            "the name field does not have focus"
        );
        type_text(&mut rt, "notes.md");
        assert_eq!(rt.state.name_edit.text, "notes.md", "typing reached the field");
        press(&mut rt, Key::Enter);
        assert!(
            dir.path().join("notes.md").is_file(),
            "Enter did not create the file"
        );
        assert!(rt.state.naming.is_none(), "the dialog stayed open");
    }

    #[test]
    fn cancel_creates_nothing() {
        let dir = TempDir::new("cancel");
        let mut s = open_naming(dir.path(), NewKind::File);
        s.name_edit = rune::TextEdit::new("notes.md");
        let mut rt = Runtime::new(s, view, (1_000.0, 700.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(showing(&rt, "new-dialog"), "the dialog is not mounted");
        assert!(
            rt.elements().iter().any(|element| {
                element.key.as_deref() == Some("new-name") && element.focused && !element.exiting
            }),
            "the name field does not have focus"
        );
        rt.click("new-cancel");
        rt.frame(0.0);
        assert!(rt.state.naming.is_none(), "Cancel left the dialog open");
        assert!(
            !dir.path().join("notes.md").exists(),
            "Cancel created the file anyway"
        );
    }
}
