//! What the Slint launcher shows and does after each action, checked on the
//! authored launcher.

use std::{
    fs,
    path::{Path, PathBuf},
};

use super::*;

fn create(fixture: &mut Fixture, name: &str) -> PathBuf {
    let path = {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        let path = state.controller.create(name).unwrap().path;
        state.revision += 1;
        path
    };
    fixture.settle();
    path
}

fn select(fixture: &mut Fixture, path: &Path) {
    fixture.click(fixture.item("projects", path.to_str().unwrap(), "project-card"));
}

fn has_class(fixture: &Fixture, element: acacia_ui_api::UiElementId, class: &str) -> bool {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    let node = document.resolve(element).unwrap();
    document
        .view()
        .classes(node)
        .iter()
        .any(|token| token == class)
}

fn label(fixture: &Fixture, id: &str) -> String {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let document = store.get(fixture.canvas).unwrap();
    text(
        document.view(),
        document.resolve(fixture.element(id)).unwrap(),
    )
}

fn input(fixture: &Fixture, id: &str) -> String {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    acacia_ui::presentation_text(store.get(fixture.canvas).unwrap(), fixture.element(id)).unwrap()
}

/// Slint's delete banner asks only what it offers: Trash for a project in the
/// root, Remove or Trash for an external one, and Remove for a missing one.
#[test]
fn delete_banner_asks_what_it_offers() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    select(&mut fixture, &first);
    fixture.click(fixture.element("delete-project"));
    assert_eq!(label(&fixture, "delete-prompt"), "Move first to Trash?");
    fixture.click(fixture.element("cancel-delete"));

    let outside = fixture.directory.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let moved = outside.join("first");
    fs::rename(&first, &moved).unwrap();
    {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        state.controller.register(moved.clone()).unwrap();
        state.revision += 1;
    }
    fixture.settle();
    select(&mut fixture, &moved);
    let name = fixture.state().controller.selection().unwrap().name.clone();
    fixture.click(fixture.element("delete-project"));
    assert_eq!(
        label(&fixture, "delete-prompt"),
        format!("Remove {name} from the list, or move it to Trash?")
    );
    fixture.click(fixture.element("cancel-delete"));

    fs::rename(&moved, outside.join("gone")).unwrap();
    fixture.click(fixture.element("refresh"));
    select(&mut fixture, &moved);
    let name = fixture.state().controller.selection().unwrap().name.clone();
    fixture.click(fixture.element("delete-project"));
    assert_eq!(
        label(&fixture, "delete-prompt"),
        format!("Remove {name} from the list?")
    );
}

/// Slint dims the detail status only for create mode and a valid selection,
/// and warns otherwise.
#[test]
fn detail_status_warns_until_a_valid_project_is_selected() {
    let mut fixture = Fixture::new();
    let status = fixture.element("detail-status");
    assert!(has_class(&fixture, status, "warn"), "nothing selected");
    let first = create(&mut fixture, "first");
    select(&mut fixture, &first);
    assert!(!has_class(&fixture, status, "warn"), "valid selection");
    fixture.click(fixture.element("new-project"));
    assert!(!has_class(&fixture, status, "warn"), "create mode");
    fixture.click(fixture.element("cancel-create"));
    fs::rename(&first, fixture.directory.path().join("gone")).unwrap();
    fixture.click(fixture.element("refresh"));
    select(&mut fixture, &first);
    assert!(has_class(&fixture, status, "warn"), "missing selection");
}

/// Slint outlines an empty project name and warns in the caption below the
/// form while the name is empty or the last create failed.
#[test]
fn create_form_warns_about_an_empty_name_and_a_failed_create() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("new-project"));
    let caption = fixture.element("create-caption");
    let name_box = fixture.element("name-box");
    assert!(has_class(&fixture, caption, "warn"));
    assert!(has_class(&fixture, name_box, "invalid"));
    fixture.text("project-name", "valid-name");
    assert!(!has_class(&fixture, caption, "warn"));
    assert!(!has_class(&fixture, name_box, "invalid"));
    fixture.text("project-name", "Invalid Name");
    fixture.click(fixture.element("create-project"));
    assert!(!fixture.state().create_error.is_empty());
    assert!(has_class(&fixture, caption, "warn"));
    assert!(!has_class(&fixture, name_box, "invalid"));
}

/// Slint reports a failed Move to Trash as a failed delete. The folder leaves
/// before the confirmation, so nothing reaches the Trash.
#[test]
fn a_failed_trash_says_delete_failed() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    select(&mut fixture, &first);
    fixture.click(fixture.element("delete-project"));
    let gone = fixture.directory.path().join("gone");
    fs::rename(&first, &gone).unwrap();
    fixture.click(fixture.element("trash-project"));
    let status = fixture.state().status.clone();
    assert!(status.starts_with("Delete failed:"), "{status}");
    assert!(gone.is_dir());
}

/// Slint redraws the project list after a selection and after every root
/// change, and the redraw puts the project root back in its field.
#[test]
fn root_field_returns_to_the_project_root_when_the_list_is_redrawn() {
    let mut fixture = Fixture::new();
    let root = fixture
        .directory
        .path()
        .join("projects")
        .display()
        .to_string();
    let first = create(&mut fixture, "first");
    fixture.text("root-input", "/somewhere/else");
    select(&mut fixture, &first);
    assert_eq!(fixture.state().project_root_input, root);
    assert_eq!(input(&fixture, "root-input"), root);
    fixture.text("root-input", "");
    fixture.click(fixture.element("apply-root"));
    let status = fixture.state().status.clone();
    assert!(status.starts_with("Project root failed:"), "{status}");
    assert_eq!(fixture.state().project_root_input, root);
    assert_eq!(input(&fixture, "root-input"), root);
}

/// Slint rescans the projects after Add Existing even when the add fails.
#[test]
fn a_failed_add_existing_still_rescans_the_projects() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    let renamed = fixture.directory.path().join("projects/renamed");
    fs::rename(&first, &renamed).unwrap();
    fixture.click(fixture.element("add-existing"));
    let status = fixture.state().status.clone();
    assert!(status.starts_with("Add external failed:"), "{status}");
    assert!(fixture
        .state()
        .controller
        .projects()
        .iter()
        .any(|project| project.path == renamed));
}

/// A Slint project card fills while selected and marks a missing project.
#[test]
fn project_cards_show_selection_and_validity() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    let second = create(&mut fixture, "second");
    select(&mut fixture, &first);
    let key = |path: &Path| path.to_str().unwrap().to_owned();
    let card = |fixture: &Fixture, path: &Path, id: &str| fixture.item("projects", &key(path), id);
    assert!(has_class(
        &fixture,
        card(&fixture, &first, "project-card"),
        "selected"
    ));
    assert!(!has_class(
        &fixture,
        card(&fixture, &second, "project-card"),
        "selected"
    ));
    assert!(!has_class(
        &fixture,
        card(&fixture, &first, "card-body"),
        "invalid"
    ));
    fs::rename(&second, fixture.directory.path().join("gone")).unwrap();
    fixture.click(fixture.element("refresh"));
    assert!(has_class(
        &fixture,
        card(&fixture, &second, "card-body"),
        "invalid"
    ));
    assert!(!has_class(
        &fixture,
        card(&fixture, &first, "card-body"),
        "invalid"
    ));
}
