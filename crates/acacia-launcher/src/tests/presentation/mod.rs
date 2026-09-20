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

struct RecordingTrash(RefCell<Vec<PathBuf>>);
impl Trash for RecordingTrash {
    fn move_to_trash(&self, path: &Path) -> Result<(), LauncherError> {
        self.0.borrow_mut().push(path.to_owned());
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
fn removal_confirmation_retains_its_target_and_selection_change_cancels_it() {
    let root = tempfile::tempdir().unwrap();
    let mut controller = controller(root.path());
    let first = controller.create("first-project").unwrap();
    let second = controller.create("second-project").unwrap();
    let trash = RecordingTrash(RefCell::new(Vec::new()));
    let index = controller
        .projects()
        .iter()
        .position(|row| row.path == first.path)
        .unwrap() as i32;
    controller.request_removal(index);
    controller.config.recent_projects = vec![ProjectRecord {
        path: second.path.clone(),
        last_opened_unix: Some(1_000_000_000_000),
    }];
    controller.refresh();
    assert_eq!(controller.pending_removal().unwrap().path, first.path);
    controller
        .remove_pending(ProjectRemoval::Trash, &trash)
        .unwrap();
    assert_eq!(*trash.0.borrow(), vec![first.path]);
    assert!(matches!(
        controller.remove_pending(ProjectRemoval::Trash, &trash),
        Err(LauncherError::NoPendingProjectRemoval)
    ));
    let index = controller
        .projects()
        .iter()
        .position(|row| row.path == second.path)
        .unwrap() as i32;
    controller.request_removal(index);
    controller.select(-1);
    assert!(controller.pending_removal().is_none());
    assert!(controller
        .remove_pending(ProjectRemoval::Trash, &trash)
        .is_err());
    assert_eq!(trash.0.borrow().len(), 1);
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
