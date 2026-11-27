//! The details pane: the folder picker and the icon buttons' hints.

use acacia_launcher_ui::state::FolderTarget;

use super::*;

#[test]
fn folder_picker_result_updates_the_authored_form_and_survives_document_reload() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("browse-external"));
    assert!(matches!(fixture.state().folder_request, Some(FolderTarget::External)));
    assert!(fixture.state().folder_open);
    let external = fixture.directory.path().join("external");
    fixture
        .app
        .world
        .resource_mut::<LauncherState>()
        .folder_result(FolderTarget::External, Some(external.clone()));
    fixture.settle();
    fixture.reload_document();
    let store = fixture.app.world.resource::<UiDocumentStore>();
    assert_eq!(
        acacia_ui_mount::presentation_text(store.get(fixture.canvas).unwrap(), fixture.element("external-path"))
            .unwrap(),
        external.to_str().unwrap()
    );
    assert!(!fixture.state().folder_open);
}

/// Slint's icon buttons say what they do while the pointer rests on them, and
/// a package card's button says whether it adds or removes its package.
#[test]
fn icon_buttons_say_what_they_do() {
    let mut fixture = Fixture::new();
    for (id, words) in [
        ("refresh", "Refresh project list"),
        ("browse-external", "Browse for folder"),
    ] {
        assert_eq!(fixture.hint(fixture.element(id)).as_deref(), Some(words), "{id}");
    }
    let project = {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        let project = state.controller.create("first").unwrap();
        state.revision += 1;
        project.path
    };
    fixture.settle();
    fixture.click(fixture.item("projects", project.to_str().unwrap(), "project-card"));
    for (id, words) in [("reveal", "Reveal in Finder"), ("delete-project", "Delete project")] {
        assert_eq!(fixture.hint(fixture.element(id)).as_deref(), Some(words), "{id}");
    }
    fixture.click(fixture.element("new-project"));
    let row = fixture
        .state()
        .controller
        .wizard()
        .rows()
        .into_iter()
        .find(|row| !row.is_header && row.editable && row.action == "Add")
        .unwrap();
    fixture.text("package-filter", &row.id);
    let toggle = fixture.item("packages", &row.id, "package-toggle");
    assert_eq!(fixture.hint(toggle).as_deref(), Some("Add package"));
    fixture.click(toggle);
    assert_eq!(fixture.hint(toggle).as_deref(), Some("Remove package"));
}
