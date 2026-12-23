//! The picker's bottom bar and its replace question. Card `pick-ui`.
use crate::pick::{Pick, PickMode};
use crate::pick_state;
use crate::state::State;
use crate::types::Action;
use crate::ui::theme;
use rune::tok::type_;
use rune::{Color, El, Tx, col, el, row, text, text_input};
use std::path::Path;

/// The height of the bar's controls, in points.
const CONTROL_H: f32 = 28.0;
/// The height of the bar, in points: taller than the status bar, as it holds a text field.
const BAR_H: f32 = 44.0;

/// The label of the filter in use, or of the first one when the request names none.
fn filter_label(pick: &Pick) -> Option<&str> {
    let chosen = pick
        .filter
        .and_then(|index| pick.filters.get(index))
        .or_else(|| pick.filters.first())?;
    Some(chosen.label.as_str())
}

/// The bar under the entries: name field, filter, Cancel and the accept button.
pub fn view(s: &State, pick: &Pick) -> El {
    let mut bar = row()
        .key("pick-bar")
        .w_full()
        .h(BAR_H)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .fill(theme::surface())
        .border_sides([1.0, 0.0, 0.0, 0.0], theme::border())
        .on_layout_tx(on_bar_layout);
    if pick.mode == PickMode::Save {
        bar = bar.child(name_field(s));
    }
    // The buttons sit at the right, as Cancel and the accept button in a dialog do.
    bar = bar.child(el().grow(1.0));
    if let Some(label) = filter_label(pick) {
        let next = (pick.filter.unwrap_or(0) + 1) % pick.filters.len();
        bar = bar.child(
            row()
                .key("pick-filter")
                .role("button")
                .label(format!("Filter: {label}"))
                .focusable(true)
                .focus_ring(2.0, 1.0, theme::accent())
                .h(CONTROL_H)
                .px(8.0)
                .center_y()
                .radius(theme::RADIUS)
                .press_scale(0.96)
                .hover_fill(theme::raised())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.apply(Action::PickFilter(next), tx);
                })
                .child(text(label).font(type_::LABEL).color(theme::muted())),
        );
    }
    bar.child(bar_button(
        "pick-cancel",
        "Cancel",
        "Cancel",
        Action::PickCancel,
        false,
    ))
    .child(accept_button(s, pick))
}

/// A Save opens on the name field, so the name can be typed at once. Only when no control has
/// the focus, so a click on a tile or a button is not taken back.
fn on_bar_layout(s: &mut State, _rect: [f32; 4], tx: &mut Tx) {
    if s.pick
        .as_ref()
        .is_none_or(|pick| pick.mode != PickMode::Save)
    {
        return;
    }
    if tx.focused().is_none() {
        tx.focus_when_shown("pick-name", false);
    }
}

/// The file name a Save would write: the bar's first tab stop. It takes focus as the window
/// opens, and its stem is selected before the first listing (`pick_state::begin`).
fn name_field(s: &State) -> El {
    text_input(&s.pick_name, type_::BODY)
        .key("pick-name")
        .label("File name")
        .single_line()
        .h(CONTROL_H)
        .grow(1.0)
        .max_w(420.0)
        .px(8.0)
        .py(5.0)
        .radius(theme::RADIUS)
        .fill(theme::raised())
        .caret(theme::accent(), theme::accent().alpha(0.25))
        .on_edit(|s: &mut State| &mut s.pick_name)
        .on_submit(|s: &mut State, tx: &mut Tx| s.apply(Action::PickAccept, tx))
}

/// A bar button: accent when it is the accept button and something can be accepted.
fn bar_button(key: &'static str, caption: &str, label: &str, action: Action, primary: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .focus_ring(2.0, 1.0, theme::accent())
        .h(CONTROL_H)
        .px(12.0)
        .center_y()
        .radius(theme::RADIUS)
        .press_scale(0.96)
        .hover_fill(theme::raised())
        .fill(if primary {
            theme::accent()
        } else {
            theme::raised()
        })
        .on_press(move |s: &mut State, tx: &mut Tx| s.apply(action.clone(), tx))
        .child(text(caption).font(type_::LABEL).color(if primary {
            theme::text()
        } else {
            theme::muted()
        }))
}

/// The accept button, muted while the picker has nothing to answer with.
fn accept_button(s: &State, pick: &Pick) -> El {
    let can = !pick_state::choice(s).is_empty();
    bar_button(
        "pick-accept",
        &pick.accept,
        &pick.accept,
        Action::PickAccept,
        can,
    )
}

/// "Replace NAME?", over the whole window.
pub fn overwrite_dialog(path: &Path) -> El {
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let title = format!("Replace {name}?");
    let cancel = row()
        .key("pick-keep")
        .role("button")
        .label("Cancel")
        .focusable(true)
        .autofocus()
        .h(28.0)
        .px(12.0)
        .center_y()
        .radius(theme::RADIUS)
        .fill(theme::raised())
        .focus_ring(2.0, 1.0, theme::accent())
        .on_press(|s: &mut State, tx: &mut Tx| s.apply(Action::PickKeep, tx))
        .child(text("Cancel").color(theme::text()));
    let replace = row()
        .key("pick-replace")
        .role("button")
        .label("Replace")
        .focusable(true)
        .h(28.0)
        .px(12.0)
        .center_y()
        .radius(theme::RADIUS)
        .fill(theme::accent())
        .focus_ring(2.0, 1.0, theme::accent())
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.apply(Action::PickOverwrite, tx);
            tx.instant();
        })
        .child(text("Replace").color(theme::text()));
    let dialog = col()
        .key("pick-replace-dialog")
        .role("dialog")
        .label(title.clone())
        .modal_tx(true, |s: &mut State, tx: &mut Tx| {
            s.apply(Action::PickKeep, tx);
            tx.instant();
        })
        .w(360.0)
        .padding(18.0)
        .gap(12.0)
        .radius(theme::RADIUS)
        .fill(theme::surface())
        .border(1.0, theme::border())
        .child(text(title).color(theme::text()))
        .child(
            text(format!(
                "{name} already exists. The app will write over it."
            ))
            .color(theme::muted()),
        )
        .child(
            row()
                .gap(8.0)
                .child(el().grow(1.0))
                .child(cancel)
                .child(replace),
        );
    el().key("pick-replace-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color::BLACK.alpha(0.45))
        .center()
        .child(dialog)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pick::Filter;
    use rune::{Cx, Env, Runtime, TextEdit};
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("fondly-pickbar-{name}-{}", std::process::id()))
    }

    fn filter(label: &str, glob: &str) -> Filter {
        Filter {
            label: label.to_string(),
            globs: vec![glob.to_string()],
        }
    }

    /// A request as the bridge would hand it over: nothing accepts in a test, so `out` stays
    /// inside the temporary folder.
    fn request(mode: PickMode, dir: &Path) -> Pick {
        let save = mode == PickMode::Save;
        Pick {
            mode,
            multiple: !save,
            out: dir.join("answer"),
            dir: Some(dir.to_path_buf()),
            name: String::new(),
            title: if save { "Save" } else { "Open" }.to_string(),
            accept: if save { "Save" } else { "Open" }.to_string(),
            filters: vec![filter("All files", "*"), filter("Archives", "*.zip")],
            filter: Some(0),
            overwrite: None,
        }
    }

    fn state(mode: PickMode, dir: &Path, name: &str) -> State {
        let mut s = State::new(dir.to_path_buf());
        s.pick = Some(request(mode, dir));
        if mode == PickMode::Save {
            s.pick_name = TextEdit::new(name);
        }
        s
    }

    fn view_bar(s: &State, _cx: &mut Cx<State>) -> El {
        view(s, s.pick.as_ref().expect("a picker state"))
    }

    fn runtime(s: State) -> Runtime<State> {
        Runtime::new(s, view_bar, (900.0, 120.0), Env::new(true, 1.0))
    }

    /// Whether `key` is in the current tree, ignoring elements that are on their way out.
    fn showing(rt: &Runtime<State>, key: &str) -> bool {
        rt.elements()
            .iter()
            .any(|element| element.key.as_deref() == Some(key) && !element.exiting)
    }

    fn view_dialog(_s: &State, _cx: &mut Cx<State>) -> El {
        overwrite_dialog(Path::new("/tmp/cards.zip"))
    }

    #[test]
    fn overwrite_dialog_asks_and_focuses_cancel() {
        let mut rt = Runtime::new(
            State::new(temp_dir("replace")),
            view_dialog,
            (900.0, 600.0),
            Env::new(true, 1.0),
        );
        for _ in 0..3 {
            rt.frame(0.0);
        }
        assert!(showing(&rt, "pick-replace"), "the Replace button");
        let cancel = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("pick-keep") && !element.exiting)
            .expect("the Cancel button");
        assert!(cancel.focused, "Cancel has the focus");
        let question = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("pick-replace-dialog"))
            .expect("the question");
        assert_eq!(question.label.as_deref(), Some("Replace cards.zip?"));
    }

    #[test]
    fn save_bar_has_a_focused_name_field() {
        let dir = temp_dir("save-bar");
        let mut rt = runtime(state(PickMode::Save, &dir, "cards-1.0.0.zip"));
        for _ in 0..3 {
            rt.frame(0.0);
        }
        assert!(
            showing(&rt, "pick-name"),
            "Save must hold the file name in a field"
        );
        let field = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("pick-name") && !element.exiting)
            .expect("the name field");
        assert_eq!(field.role, "textbox", "the name is a text field");
        assert!(
            field.focused,
            "the name field has the focus as a Save opens"
        );
        assert!(
            field.focusable,
            "the name field is a tab stop, so it can take the focus back"
        );
        assert_eq!(
            field.text.as_deref(),
            Some("cards-1.0.0.zip"),
            "the field shows the name a Save would write"
        );
    }

    #[test]
    fn enter_in_the_name_field_accepts() {
        let dir = temp_dir("enter");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.zip"), "old").unwrap();
        let mut rt = runtime(state(PickMode::Save, &dir, "a.zip"));
        for _ in 0..3 {
            rt.frame(0.0);
        }
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: rune::Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.error, None);
        let asked = rt.state.pick.as_ref().and_then(|pick| pick.overwrite.clone());
        assert_eq!(asked, Some(dir.join("a.zip")), "Enter saves, so it asks first");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn open_bar_has_no_name_field() {
        let dir = temp_dir("open-bar");
        let mut rt = runtime(state(PickMode::Open, &dir, ""));
        for _ in 0..3 {
            rt.frame(0.0);
        }
        assert!(!showing(&rt, "pick-name"), "only Save has a name to type");
        assert!(
            showing(&rt, "pick-filter"),
            "the filter button is in every mode"
        );
        assert!(showing(&rt, "pick-cancel"), "Cancel is in every mode");
        assert!(
            showing(&rt, "pick-accept"),
            "the accept button is in every mode"
        );
    }

    #[test]
    fn filter_button_changes_the_grid() {
        let dir = temp_dir("filter-button");
        let mut rt = runtime(state(PickMode::Open, &dir, ""));
        rt.frame(0.0);
        rt.click("pick-filter");
        assert_eq!(
            rt.state.pick.as_ref().and_then(|pick| pick.filter),
            Some(1),
            "the button steps to the next filter"
        );
        assert!(
            rt.state
                .entries
                .iter()
                .all(|entry| entry.kind == crate::types::Kind::Folder
                    || entry.name.ends_with(".zip")),
            "the grid shows only the new filter's files"
        );
    }
}
