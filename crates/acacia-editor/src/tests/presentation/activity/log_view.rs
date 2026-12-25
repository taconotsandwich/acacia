//! The Console's panel follows everything it is made from, however often it
//! was asked for in between.

use super::*;
use crate::state::{EditorDiagnostic, EditorDiagnosticCode, EditorDiagnosticScope, EditorDiagnosticSeverity};

fn snapshot(messages: &[&str]) -> EditorPanelSnapshot {
    let mut snapshot = crate::state::EditorState::default().snapshot();
    snapshot.console_entries.clear();
    for message in messages {
        snapshot.console_entries.push(ConsoleEntry::info(*message, "test"));
    }
    snapshot
}

fn problem(message: &str) -> EditorDiagnostic {
    EditorDiagnostic {
        code: EditorDiagnosticCode::AssetImportFailed,
        severity: EditorDiagnosticSeverity::Error,
        scope: EditorDiagnosticScope::Project,
        source: "import".into(),
        subject: "hero.png".into(),
        message: message.into(),
        remedy: None,
    }
}

fn details(panel: &LogPanel) -> Vec<&str> {
    panel.rows.iter().map(|row| row.detail.as_str()).collect()
}

fn selected(panel: &LogPanel) -> Vec<&str> {
    let marked = panel.rows.iter().filter(|row| row.selected);
    let marked = marked.map(|row| row.detail.as_str()).collect::<Vec<_>>();
    let named = panel.selected.iter().map(|row| row.detail.as_str()).collect::<Vec<_>>();
    assert_eq!(marked, named, "the marked row is the panel's selected one");
    marked
}

#[test]
fn an_unchanged_console_gives_an_equal_panel() {
    let view = LogView::default();
    let snapshot = snapshot(&["first", "second"]);

    let panel = view.project(&snapshot);

    assert_eq!(details(&panel), ["first", "second"]);
    assert_eq!(view.project(&snapshot), panel);
    assert_eq!(view.project(&snapshot.clone()), panel);
}

#[test]
fn a_new_entry_shows_and_an_earlier_panel_stays_as_it_was() {
    let view = LogView::default();
    let mut snapshot = snapshot(&["first"]);
    let earlier = view.project(&snapshot);

    snapshot.console_entries.push(ConsoleEntry::warn("second", "test"));
    let panel = view.project(&snapshot);

    assert_eq!(details(&panel), ["first", "second"]);
    assert_eq!(details(&earlier), ["first"]);
    assert_eq!(selected(&panel), ["first"], "the selection stays on its row");
}

#[test]
fn as_many_other_entries_replace_the_rows() {
    let view = LogView::default();
    view.project(&snapshot(&["first", "second"]));

    assert_eq!(
        details(&view.project(&snapshot(&["third", "fourth"]))),
        ["third", "fourth"]
    );
}

#[test]
fn a_diagnostic_that_comes_changes_or_goes_changes_the_rows() {
    let view = LogView::default();
    let mut snapshot = snapshot(&["first"]);
    assert_eq!(view.project(&snapshot).rows.len(), 1);

    snapshot.diagnostics.push(problem("no pixels"));
    assert!(details(&view.project(&snapshot))[1].contains("no pixels"));
    snapshot.diagnostics[0] = problem("no palette");
    assert!(details(&view.project(&snapshot))[1].contains("no palette"));
    snapshot.diagnostics.clear();
    assert_eq!(details(&view.project(&snapshot)), ["first"]);
}

#[test]
fn another_selected_row_is_marked() {
    let view = LogView::default();
    let snapshot = snapshot(&["first", "second", "third"]);
    assert_eq!(selected(&view.project(&snapshot)), ["third"]);

    view.select(0);
    assert_eq!(selected(&view.project(&snapshot)), ["first"]);
    view.select(1);
    assert_eq!(selected(&view.project(&snapshot)), ["second"]);
    view.select(7);
    assert_eq!(
        selected(&view.project(&snapshot)),
        ["third"],
        "a row that is not there gives the last one"
    );
}

#[test]
fn options_apply_at_once_and_can_be_taken_back() {
    let mut view = LogView::default();
    let mut snapshot = snapshot(&["first", "first"]);
    snapshot.console_entries.push(ConsoleEntry::error("lost", "test"));
    let all = view.project(&snapshot);

    view.set_options(LogOptions {
        collapse_duplicates: true,
        ..LogOptions::default()
    });
    assert_eq!(details(&view.project(&snapshot)), ["first", "lost"]);
    view.set_options(LogOptions {
        show_error: false,
        ..LogOptions::default()
    });
    assert_eq!(details(&view.project(&snapshot)), ["first", "first"]);

    view.set_options(LogOptions::default());
    view.select(2);
    assert_eq!(view.project(&snapshot), all);
}

#[test]
fn a_cleared_console_forgets_the_selected_row() {
    let view = LogView::default();
    let snapshot = snapshot(&["first", "second"]);
    view.select(0);
    assert_eq!(selected(&view.project(&snapshot)), ["first"]);

    view.console_cleared();

    assert_eq!(selected(&view.project(&snapshot)), ["second"]);
}

#[test]
fn an_unchanged_console_gives_out_the_rows_it_has() {
    let view = LogView::default();
    let snapshot = snapshot(&["first", "second"]);
    let first = view.project(&snapshot);

    let again = view.project(&snapshot);

    assert!(std::ptr::eq(&*first.rows, &*again.rows));
}
