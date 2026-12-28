//! The Rename Project modal sheet in the launcher: opens for a closed valid
//! project, displays the save name that stays in use before confirming, shows
//! invalid-name and open-project errors inline inside the dialog, and renames
//! `<old>.acaprj` to `<new>.acaprj` without renaming the project folder.

use std::path::PathBuf;

use acacia_editor_protocol::editor_lock::{EditorLock, HostMode};

use super::*;
use crate::parity::select;

fn create_closed_project(fixture: &mut Fixture, folder: &str, stem: &str, save_name: Option<&str>) -> PathBuf {
    let dir = fixture.directory.path().join("projects").join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let save_line = save_name
        .map(|name| format!("save_name = \"{name}\"\n"))
        .unwrap_or_default();
    std::fs::write(
        dir.join(format!("{stem}.acaprj")),
        format!(
            "[project]\n{save_line}version = \"0.1.0\"\n\n\
             [engine]\nversion = \"{}\"\n\n\
             [engine.packages]\nenabled = []\n",
            acacia_engine_identity::ENGINE_VERSION
        ),
    )
    .unwrap();
    fixture.refocus();
    select(fixture, &dir);
    dir
}

#[test]
fn rename_dialog_shows_save_name_reports_errors_and_renames_closed_project() {
    let mut fixture = Fixture::new();
    let dir = create_closed_project(&mut fixture, "folder-stays", "lantern", Some("legacy-saves"));
    let sheet = fixture.element("rename-project-sheet");
    assert!(!fixture.shows(sheet));

    // Open from the More menu.
    fixture.click(fixture.element("more-actions"));
    assert!(!fixture.disabled(fixture.element("rename-project")));
    fixture.click(fixture.element("rename-project"));
    assert!(fixture.shows(sheet));
    assert!(fixture.state().rename.open);

    // Save name is shown before confirming.
    let note = fixture.label(fixture.element("rename-save-note"));
    assert!(
        note.contains("legacy-saves"),
        "rename dialog must show the save name before confirming: {note}"
    );

    // Invalid name shows error inside the dialog without closing or touching disk.
    fixture.text("rename-project-name", "Invalid Name");
    fixture.click(fixture.element("confirm-rename"));
    assert!(fixture.shows(sheet));
    assert!(fixture.shows(fixture.element("rename-error")));
    let err_text = fixture.label(fixture.element("rename-error"));
    assert!(
        err_text.contains("lowercase"),
        "expected invalid name error: {err_text}"
    );
    assert!(dir.join("lantern.acaprj").is_file());

    // If an editor opens the project while the dialog is open, confirming
    // shows the open-project error inside the dialog.
    let lock = EditorLock::acquire(&dir, HostMode::Live).unwrap();
    fixture.text("rename-project-name", "beacon");
    fixture.click(fixture.element("confirm-rename"));
    assert!(fixture.shows(sheet));
    let open_err = fixture.label(fixture.element("rename-error"));
    assert!(
        open_err.to_ascii_lowercase().contains("open"),
        "expected open-project error in dialog: {open_err}"
    );
    assert!(dir.join("lantern.acaprj").is_file());
    drop(lock);

    // Confirming after the editor closes succeeds and keeps the folder & save_name.
    fixture.click(fixture.element("confirm-rename"));
    assert!(!fixture.shows(sheet));
    assert!(!fixture.state().rename.open);
    assert!(!dir.join("lantern.acaprj").exists());
    assert!(dir.join("beacon.acaprj").is_file());
    assert!(dir.is_dir(), "project folder must never be renamed");
    let state = fixture.state();
    let selected = state.controller.selection().unwrap();
    assert_eq!(selected.name, "beacon");
    assert_eq!(selected.save_name.as_deref(), Some("legacy-saves"));
    assert!(state.status.contains("legacy-saves"));
}

#[test]
fn rename_action_is_disabled_while_project_is_open() {
    let mut fixture = Fixture::new();
    let dir = create_closed_project(&mut fixture, "open-folder", "running-game", None);
    let _lock = EditorLock::acquire(&dir, HostMode::Live).unwrap();
    fixture.refocus();
    select(&mut fixture, &dir);

    fixture.click(fixture.element("more-actions"));
    assert!(fixture.disabled(fixture.element("rename-project")));
}
