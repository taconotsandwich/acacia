use std::cell::RefCell;
use std::fs;

use super::*;
use crate::config::{EditorSession, ProjectRecord};
use crate::test_support::exited_pid;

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
    controller.remove(&first.path, ProjectRemoval::Trash, &trash).unwrap();
    assert_eq!(*trash.1.borrow(), vec![first.path.clone()]);
    assert_eq!(controller.selection().unwrap().path, second.path);
    assert!(matches!(
        controller.remove(&first.path, ProjectRemoval::Trash, &trash),
        Err(LauncherError::ProjectNotListed(_))
    ));
    controller.remove(&second.path, ProjectRemoval::Trash, &trash).unwrap();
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

#[test]
fn refresh_prunes_and_persists_sessions_whose_editor_exited() {
    let temp = tempfile::tempdir().unwrap();
    let store = LauncherStore::at(temp.path().join("state"));
    let mut config = store.load_config().unwrap();
    config.project_root = temp.path().join("projects");
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("running-project"),
        pid: std::process::id(),
    });
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("stale-project"),
        pid: exited_pid(),
    });
    let mut controller = crate::presentation::LauncherController::new(store.clone(), config, None);

    controller.refresh();

    let state = fs::read_to_string(store.state_path()).unwrap();
    assert!(state.contains("running-project"), "{state}");
    assert!(!state.contains("stale-project"), "{state}");
}

#[test]
fn delete_rule_offers_remove_from_list_for_a_missing_internal_project() {
    // The bug this fixes: a project whose folder was deleted while sitting
    // inside the project root used to get NEITHER action -- Delete needs
    // the folder, and Remove-from-List was external-only -- so it was
    // permanently stuck in the list.
    assert!(removable_from_list(false, true));
    assert!(!movable_to_trash(true));
}

#[test]
fn delete_rule_offers_remove_from_list_for_a_missing_external_project() {
    assert!(removable_from_list(true, true));
    assert!(!movable_to_trash(true));
}

#[test]
fn delete_rule_offers_only_trash_for_an_existing_internal_project() {
    assert!(!removable_from_list(false, false));
    assert!(movable_to_trash(false));
}

#[test]
fn delete_rule_offers_both_for_an_existing_external_project() {
    assert!(removable_from_list(true, false));
    assert!(movable_to_trash(false));
}
