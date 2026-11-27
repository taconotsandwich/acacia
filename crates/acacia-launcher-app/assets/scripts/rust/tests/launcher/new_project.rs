//! The new project form: a failed create keeps its draft, and filtered
//! package actions act on the package they show.

use super::*;

#[test]
fn pointer_creation_keeps_failed_drafts_and_selects_created_project() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("new-project"));
    assert!(fixture.state().controller.wizard().open);
    let choices = fixture.state().controller.wizard().rows();
    fixture.text("project-name", "Invalid Name");
    fixture.click(fixture.element("create-project"));
    assert!(!fixture.state().create_error.is_empty());
    assert_eq!(fixture.state().project_name, "Invalid Name");
    assert_eq!(fixture.state().controller.wizard().rows(), choices);
    fixture.text("project-name", "new-project");
    fixture.click(fixture.element("create-project"));
    assert!(!fixture.state().controller.wizard().open);
    assert!(fixture.state().create_error.is_empty());
    let created = fixture.directory.path().join("projects/new-project");
    assert!(created.join("acacia.toml").is_file());
    assert_eq!(fixture.state().controller.selection().unwrap().path, created);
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
