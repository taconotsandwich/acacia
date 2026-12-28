//! The new project sheet: it opens over the launcher and closes again, keeps
//! its draft through a failed create and a reload, and filtered package
//! actions act on the package they show.

use super::*;

/// New Project opens the sheet over the launcher. A click inside it leaves it
/// open; Cancel and a click on the backdrop around it close it.
#[test]
fn the_new_project_sheet_opens_and_closes() {
    let mut fixture = Fixture::new();
    let dialog = fixture.element("new-project-sheet");
    assert!(!fixture.shows(dialog));
    fixture.click(fixture.element("new-project"));
    assert!(fixture.shows(dialog));
    assert!(fixture.state().controller.wizard().open);
    let sheet = {
        let store = fixture.app.world.resource::<UIDocumentStore>();
        let document = store.get(fixture.canvas).unwrap();
        acacia_ui_mount::presentation_element_rect(&fixture.app.world, document, dialog).unwrap()
    };
    assert!(sheet.x > 0.0 && sheet.x + sheet.width.get() < 1120.0, "{sheet:?}");
    assert!(sheet.y > 0.0 && sheet.y + sheet.height.get() < 720.0, "{sheet:?}");

    fixture.click(fixture.element("new-project-title"));
    assert!(fixture.shows(dialog));
    fixture.click(fixture.element("cancel-create"));
    assert!(!fixture.shows(dialog));
    assert!(!fixture.state().controller.wizard().open);

    fixture.click(fixture.element("new-project"));
    assert!(fixture.shows(dialog));
    fixture.click_at([sheet.x / 2.0, sheet.y + sheet.height.get() / 2.0]);
    assert!(!fixture.shows(dialog));
    assert_eq!(fixture.state().status, "Create canceled");
}

/// A reloaded document shows the open sheet again, with the draft name typed
/// into it.
#[test]
fn the_open_sheet_and_its_draft_survive_a_document_reload() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("new-project"));
    fixture.text("project-name", "draft");
    fixture.reload_document();
    assert!(fixture.shows(fixture.element("new-project-sheet")));
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let name = acacia_ui_mount::presentation_text(
        &fixture.app.world,
        store.get(fixture.canvas).unwrap(),
        fixture.element("project-name"),
    )
    .unwrap();
    assert_eq!(name, "draft");
}

#[test]
fn pointer_creation_keeps_failed_drafts_and_selects_created_project() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("new-project"));
    assert!(fixture.state().controller.wizard().open);
    let choices = fixture.state().controller.wizard().rows();
    // The folder appears after the sheet last looked, so Create is still on
    // and the create itself fails.
    fixture.text("project-name", "late-folder");
    std::fs::create_dir_all(fixture.directory.path().join("projects/late-folder")).unwrap();
    fixture.click(fixture.element("create-project"));
    let error = fixture.state().create_error.clone();
    assert!(error.contains("already exists"), "{error}");
    assert_eq!(fixture.label(fixture.element("create-caption")), error);
    assert_eq!(fixture.state().project_name, "late-folder");
    assert_eq!(fixture.state().controller.wizard().rows(), choices);
    assert!(fixture.shows(fixture.element("new-project-sheet")));
    fixture.text("project-name", "new-project");
    fixture.click(fixture.element("create-project"));
    assert!(!fixture.state().controller.wizard().open);
    assert!(!fixture.shows(fixture.element("new-project-sheet")));
    assert!(fixture.state().create_error.is_empty());
    let created = fixture.directory.path().join("projects/new-project");
    assert!(created.join("test-project.acaprj").is_file());
    assert!(created.join(".git").exists());
    assert_eq!(fixture.state().controller.selection().unwrap().path, created);
    // Create and open goes on to open the project it made. The fixture has
    // no editor, so that start fails, and its panel, not the status line,
    // says why.
    assert!(fixture.state().controller.opening(&created).is_some());
    assert_eq!(fixture.state().status, "Created new-project");
}

/// Create makes the project and selects it without opening an editor on it.
#[test]
fn create_alone_does_not_open_the_new_project() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("new-project"));
    fixture.text("project-name", "closed");
    fixture.click(fixture.element("create-only"));
    let created = fixture.directory.path().join("projects/closed");
    assert!(!fixture.state().controller.wizard().open);
    assert!(created.join("test-project.acaprj").is_file());
    assert_eq!(fixture.state().controller.selection().unwrap().path, created);
    assert!(fixture.state().controller.opening(&created).is_none());
    assert_eq!(fixture.state().status, "Created closed");
}

#[test]
fn the_git_toggle_leaves_the_new_project_without_a_repository() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("new-project"));
    assert!(!fixture.state().controller.wizard().skip_git_init);
    fixture.click(fixture.element("create-git"));
    assert!(fixture.state().controller.wizard().skip_git_init);
    fixture.text("project-name", "no-repository");
    fixture.click(fixture.element("create-project"));
    let created = fixture.directory.path().join("projects/no-repository");
    assert!(created.join("test-project.acaprj").is_file());
    assert!(!created.join(".git").exists());
}

#[test]
fn filtered_package_actions_keep_their_package_key() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("new-project"));
    let row = fixture
        .state()
        .controller
        .wizard()
        .rows()
        .into_iter()
        .find(|row| !row.is_header && row.editable && !row.requested && !row.action.is_empty())
        .unwrap();
    fixture.text("package-filter", &row.id);
    fixture.click(fixture.item("packages", &row.id, "package-toggle"));
    assert!(
        fixture
            .state()
            .controller
            .wizard()
            .rows()
            .iter()
            .find(|current| current.id == row.id)
            .unwrap()
            .requested
    );
    assert_eq!(fixture.state().controller.wizard().filter, row.id);
}

/// The sheet says why it cannot create the name typed, and keeps Create off
/// until it can: an empty name, an invalid one, and one whose folder is
/// already in the projects folder.
#[test]
fn the_sheet_checks_the_name_before_create() {
    let mut fixture = Fixture::new();
    std::fs::create_dir_all(fixture.directory.path().join("projects/taken")).unwrap();
    fixture.click(fixture.element("new-project"));
    let caption = fixture.element("create-caption");
    let create = fixture.element("create-project");
    for (name, says) in [
        ("", "Enter a project name to continue"),
        ("Invalid Name", "lowercase letters"),
        ("taken", "A folder named 'taken' already exists"),
    ] {
        fixture.text("project-name", name);
        let text = fixture.label(caption);
        assert!(text.contains(says), "{name}: {text}");
        assert!(fixture.has_class(fixture.element("name-box"), "is-invalid"), "{name}");
        assert!(fixture.disabled(create), "{name}");
    }
    fixture.text("project-name", "free");
    assert!(fixture.label(caption).starts_with("Will be created as \"free\""));
    assert!(!fixture.has_class(fixture.element("name-box"), "is-invalid"));
    assert!(!fixture.disabled(create));
}
