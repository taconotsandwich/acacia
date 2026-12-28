//! Remove from List and Move to Trash ask the OS to confirm, and the answer
//! acts on the project the dialog asked about.

use std::{fs, path::Path};

use acacia_launcher_ui::state::DeleteRequest;

use super::*;

/// Choose `item` in the More menu for the project at `path`, and take the
/// request as the native dialog takes it.
fn ask(fixture: &mut Fixture, path: &Path, item: &str) -> DeleteRequest {
    fixture.click(fixture.item("projects", path.to_str().unwrap(), "project-card"));
    fixture.click(fixture.element("more-actions"));
    fixture.click(fixture.element(item));
    let mut state = fixture.app.world.resource_mut::<LauncherState>();
    state.delete_request.take().unwrap()
}

/// Answer the dialog `request` showed, and read the status line.
fn answer(fixture: &mut Fixture, request: DeleteRequest, removal: Option<ProjectRemoval>) -> String {
    fixture
        .app
        .world
        .resource_mut::<LauncherState>()
        .delete_result(request, removal);
    fixture.settle();
    fixture.state().status.clone()
}

fn listed(fixture: &Fixture, path: &Path) -> bool {
    fixture
        .state()
        .controller
        .projects()
        .iter()
        .any(|project| project.path == path)
}

/// Each menu item asks a native dialog about the one removal it names and says
/// what it does; Cancel, or a dialog that fails, leaves the project alone. The
/// status line keeps what it said, as it does while the folder picker is open.
#[test]
fn removal_asks_a_native_dialog_to_confirm() {
    let mut fixture = Fixture::new();
    let first = {
        let mut state = fixture.app.world.resource_mut::<LauncherState>();
        let first = state.controller.create("first").unwrap().path;
        state.revision += 1;
        first
    };
    fixture.settle();
    let request = ask(&mut fixture, &first, "trash-project");
    assert_eq!(fixture.state().status, "Ready");
    let name = &request.name;
    assert_eq!(
        (&request.message, request.remove, request.trash),
        (
            &format!(
                "Move {name} to Trash?\n\nIts folder moves to the Trash and the project \
                 leaves the list:\n{}",
                first.display()
            ),
            false,
            true
        )
    );
    assert_eq!(answer(&mut fixture, request, None), "Delete canceled");
    assert!(first.is_dir());

    let outside = fixture.directory.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let moved = outside.join("first");
    fs::rename(&first, &moved).unwrap();
    let register = |fixture: &mut Fixture| {
        let mut state = fixture.app.world.resource_mut::<LauncherState>();
        state.controller.register(moved.clone()).unwrap();
        state.revision += 1;
        fixture.settle();
    };
    register(&mut fixture);
    let request = ask(&mut fixture, &moved, "remove-project");
    let name = &request.name;
    assert_eq!(
        (&request.message, request.remove, request.trash),
        (
            &format!(
                "Remove {name} from the list?\n\nIts folder stays where it is:\n{}",
                moved.display()
            ),
            true,
            false
        )
    );
    assert_eq!(
        answer(&mut fixture, request, Some(ProjectRemoval::Unregister)),
        "Removed project from list"
    );
    assert!(moved.is_dir());
    assert!(!listed(&fixture, &moved));

    register(&mut fixture);
    fs::rename(&moved, outside.join("gone")).unwrap();
    fixture.refocus();
    let request = ask(&mut fixture, &moved, "remove-project");
    let name = &request.name;
    assert_eq!(
        (&request.message, request.remove, request.trash),
        (
            &format!(
                "Remove {name} from the list?\n\nIts folder is missing, so only its \
                 entry in the list goes:\n{}",
                moved.display()
            ),
            true,
            false
        )
    );
    assert_eq!(answer(&mut fixture, request, None), "Delete canceled");
    assert!(listed(&fixture, &moved));
}

/// Project cards act on the project they show. The launcher stays live while
/// the dialog is open, so the selection can move; the answer still removes
/// the project the dialog asked about and leaves the new selection alone.
#[test]
fn collection_actions_and_the_delete_answer_use_project_identity() {
    let mut fixture = Fixture::new();
    let outside = fixture.directory.path().join("outside");
    let (asked, selected) = {
        let mut state = fixture.app.world.resource_mut::<LauncherState>();
        let root = state.controller.project_root().to_owned();
        state.controller.change_project_root(outside).unwrap();
        let asked = state.controller.create("asked").unwrap().path;
        state.controller.change_project_root(root).unwrap();
        let selected = state.controller.create("selected").unwrap().path;
        state.revision += 1;
        (asked, selected)
    };
    fixture.settle();
    let request = ask(&mut fixture, &asked, "remove-project");
    assert!(request.path == asked && request.remove);
    fixture.click(fixture.item("projects", selected.to_str().unwrap(), "project-card"));
    assert_eq!(fixture.state().controller.selection().unwrap().path, selected);
    assert_eq!(
        answer(&mut fixture, request, Some(ProjectRemoval::Unregister)),
        "Removed project from list"
    );
    assert!(!listed(&fixture, &asked));
    assert_eq!(fixture.state().controller.selection().unwrap().path, selected);
    assert!(asked.is_dir() && selected.is_dir());
}

/// The asked-about folder can go while the dialog is open. Move to Trash then
/// says that nothing moved instead of reporting a failed delete, and the
/// project stays in the list as missing.
#[test]
fn a_trash_answer_for_a_folder_that_went_says_nothing_moved() {
    let mut fixture = Fixture::new();
    let first = {
        let mut state = fixture.app.world.resource_mut::<LauncherState>();
        let first = state.controller.create("first").unwrap().path;
        state.revision += 1;
        first
    };
    fixture.settle();
    let request = ask(&mut fixture, &first, "trash-project");
    let gone = fixture.directory.path().join("gone");
    fs::rename(&first, &gone).unwrap();
    assert_eq!(
        answer(&mut fixture, request, Some(ProjectRemoval::Trash)),
        "first's folder is already gone; nothing moved to Trash"
    );
    assert!(listed(&fixture, &first) && gone.is_dir());
}

/// The asked-about project can leave the list while the dialog is open: one
/// found in the project root leaves with its folder. The answer says so
/// instead of reporting a failed delete.
#[test]
fn a_delete_answer_for_a_project_no_longer_listed_says_so() {
    let mut fixture = Fixture::new();
    let loose = fixture.directory.path().join("projects").join("loose");
    fs::create_dir_all(&loose).unwrap();
    fs::write(loose.join("test-project.acaprj"), "").unwrap();
    fixture.refocus();
    let request = ask(&mut fixture, &loose, "trash-project");
    let gone = fixture.directory.path().join("gone");
    fs::rename(&loose, &gone).unwrap();
    assert_eq!(
        answer(&mut fixture, request, Some(ProjectRemoval::Trash)),
        "loose is no longer in the project list"
    );
    assert!(!listed(&fixture, &loose) && gone.is_dir());
}

/// Removing an in-root project from the list keeps its folder on disk, hides it
/// across rescans, and shows it again once imported.
#[test]
fn removing_an_in_root_project_hides_it_across_rescans_until_imported() {
    let mut fixture = Fixture::new();
    let project = {
        let mut state = fixture.app.world.resource_mut::<LauncherState>();
        let path = state.controller.create("in-root").unwrap().path;
        state.revision += 1;
        path
    };
    fixture.settle();

    let request = ask(&mut fixture, &project, "remove-project");
    assert!((request.remove, request.trash) == (true, false));
    assert_eq!(
        answer(&mut fixture, request, Some(ProjectRemoval::Unregister)),
        "Removed project from list"
    );
    assert!(project.is_dir());
    assert!(!listed(&fixture, &project));

    fixture.refocus();
    assert!(!listed(&fixture, &project));

    fixture
        .app
        .world
        .resource_mut::<LauncherState>()
        .folder_result(acacia_launcher_ui::state::FolderTarget::Import, Some(project.clone()));
    fixture.settle();
    assert!(listed(&fixture, &project));
}
