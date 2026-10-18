use super::*;
use std::cell::RefCell;

fn controller(root: &Path) -> LauncherController {
    LauncherController::new(
        LauncherStore::at(root.join("user-data")),
        LauncherConfig {
            project_root: root.join("projects"),
            ..Default::default()
        },
        None,
    )
}

/// Moves each folder into `.0`, as the system Trash would, and records it.
struct RecordingTrash(PathBuf, RefCell<Vec<PathBuf>>);
impl Trash for RecordingTrash {
    fn move_to_trash(&self, path: &Path) -> Result<(), LauncherError> {
        std::fs::rename(path, self.0.join(path.file_name().unwrap()))?;
        self.1.borrow_mut().push(path.to_owned());
        Ok(())
    }
}

#[test]
fn refresh_preserves_project_identity_when_list_order_changes() {
    let root = tempfile::tempdir().unwrap();
    let mut controller = controller(root.path());
    let first = controller.create("first-project").unwrap();
    let second = controller.create("second-project").unwrap();
    let first_index = controller
        .projects()
        .iter()
        .position(|row| row.path == first.path)
        .unwrap() as i32;
    controller.select(first_index);
    controller.config.recent_projects = vec![ProjectRecord {
        path: second.path,
        last_opened_unix: Some(1_000_000_000_000),
    }];
    controller.refresh();
    assert_eq!(controller.selection().unwrap().path, first.path);
    assert_eq!(
        controller.projects()[controller.selected_index() as usize].path,
        first.path
    );
}

#[test]
fn removal_acts_on_its_project_and_keeps_another_selection() {
    let root = tempfile::tempdir().unwrap();
    let mut controller = controller(root.path());
    let first = controller.create("first-project").unwrap();
    let second = controller.create("second-project").unwrap();
    let trash = RecordingTrash(root.path().to_owned(), RefCell::new(Vec::new()));
    let index = controller
        .projects()
        .iter()
        .position(|row| row.path == second.path)
        .unwrap() as i32;
    controller.select(index);
    assert!(matches!(
        controller.remove(&first.path, ProjectRemoval::Unregister, &trash),
        Err(LauncherError::ProjectRemovalUnavailable)
    ));
    controller
        .remove(&first.path, ProjectRemoval::Trash, &trash)
        .unwrap();
    assert_eq!(*trash.1.borrow(), vec![first.path.clone()]);
    assert_eq!(controller.selection().unwrap().path, second.path);
    assert!(matches!(
        controller.remove(&first.path, ProjectRemoval::Trash, &trash),
        Err(LauncherError::ProjectNotListed(_))
    ));
    controller
        .remove(&second.path, ProjectRemoval::Trash, &trash)
        .unwrap();
    assert!(controller.selection().is_none());
    assert_eq!(trash.1.borrow().len(), 2);
}

#[test]
fn failed_creation_keeps_wizard_choices_and_applied_template() {
    let root = tempfile::tempdir().unwrap();
    let mut controller = controller(root.path());
    controller.start_create().unwrap();
    let template = controller.wizard().template_id.clone();
    let choices = controller.wizard().rows();
    assert!(controller.create("Invalid Name").is_err());
    assert!(controller.wizard().open);
    assert_eq!(controller.wizard().template_id, template);
    assert_eq!(controller.wizard().rows(), choices);
    assert!(controller.apply_template("missing-template").is_err());
    assert_eq!(controller.wizard().template_id, template);
    let project = controller.create("valid-project").unwrap();
    assert!(!controller.wizard().open);
    assert_eq!(controller.selection().unwrap().path, project.path);
}
