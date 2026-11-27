//! What the Slint launcher shows and does after each action, checked on the
//! authored launcher.

use std::{
    fs,
    path::{Path, PathBuf},
};

use super::*;

pub(crate) fn create(fixture: &mut Fixture, name: &str) -> PathBuf {
    let path = {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        state.controller.start_create().unwrap();
        let path = state.controller.create(name).unwrap().path;
        state.revision += 1;
        path
    };
    fixture.settle();
    path
}

pub(crate) fn select(fixture: &mut Fixture, path: &Path) {
    fixture.click(fixture.item("projects", path.to_str().unwrap(), "project-card"));
}

fn has_class(fixture: &Fixture, element: acacia_ui_api::UiElementId, class: &str) -> bool {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    let mounted = store.get(fixture.canvas).unwrap();
    let node = mounted.resolve(element).unwrap();
    mounted.view().classes(node).iter().any(|token| token == class)
}

fn input(fixture: &Fixture, id: &str) -> String {
    let store = fixture.app.world.resource::<UiDocumentStore>();
    acacia_ui_mount::presentation_text(store.get(fixture.canvas).unwrap(), fixture.element(id)).unwrap()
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
    fixture.refocus();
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

/// Slint redraws the project list after a selection, and the redraw puts the
/// project root back in its field. Apply stays off while the field names no
/// folder, and the caption under it says why.
#[test]
fn root_field_returns_to_the_project_root_when_the_list_is_redrawn() {
    let mut fixture = Fixture::new();
    let root = fixture.directory.path().join("projects").display().to_string();
    let first = create(&mut fixture, "first");
    fixture.text("root-input", "/somewhere/else");
    select(&mut fixture, &first);
    assert_eq!(fixture.state().project_root_input, root);
    assert_eq!(input(&fixture, "root-input"), root);
    fixture.click(fixture.element("tab-settings"));
    let caption = fixture.element("root-caption");
    assert!(fixture.disabled(fixture.element("apply-root")), "unchanged");
    assert_eq!(fixture.label(caption), "New projects are created here");
    fixture.text("root-input", "");
    assert!(fixture.disabled(fixture.element("apply-root")), "empty");
    assert!(has_class(&fixture, fixture.element("root-box"), "invalid"));
    assert!(has_class(&fixture, caption, "warn"));
    assert_eq!(fixture.label(caption), "Enter the folder new projects go in");
    let elsewhere = fixture.directory.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fixture.text("root-input", elsewhere.to_str().unwrap());
    assert!(!fixture.disabled(fixture.element("apply-root")), "a new folder");
    assert!(!has_class(&fixture, caption, "warn"));
    assert_eq!(fixture.label(caption), "Apply to create new projects here");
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
    assert!(
        fixture
            .state()
            .controller
            .projects()
            .iter()
            .any(|project| project.path == renamed)
    );
}

/// A Slint project card fills while selected and dims a missing project.
#[test]
fn project_cards_show_selection_and_validity() {
    let mut fixture = Fixture::new();
    let first = create(&mut fixture, "first");
    let second = create(&mut fixture, "second");
    select(&mut fixture, &first);
    let key = |path: &Path| path.to_str().unwrap().to_owned();
    let card = |fixture: &Fixture, path: &Path, id: &str| fixture.item("projects", &key(path), id);
    assert!(has_class(&fixture, card(&fixture, &first, "project-card"), "selected"));
    assert!(!has_class(
        &fixture,
        card(&fixture, &second, "project-card"),
        "selected"
    ));
    assert!(!has_class(&fixture, card(&fixture, &first, "card-body"), "invalid"));
    fs::rename(&second, fixture.directory.path().join("gone")).unwrap();
    fixture.refocus();
    assert!(has_class(&fixture, card(&fixture, &second, "card-body"), "missing"));
    assert!(!has_class(&fixture, card(&fixture, &first, "card-body"), "invalid"));
}
