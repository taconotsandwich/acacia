use std::cell::RefCell;
use std::fs;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use acacia_editor_protocol::editor_lock::{EditorLock, HostMode};
use acacia_editor_protocol::startup::report::StartupReport;
use acacia_editor_protocol::startup::{StartupEvent, StartupStep};

use super::*;
use crate::config::{EditorSession, ProjectRecord};
use crate::launch::progress::StepState;
use crate::test_support::{controller, exited_pid};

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
    controller.store.save_config(&controller.config).unwrap();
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
    let third = controller.create("third-project").unwrap();
    let trash = RecordingTrash(root.path().to_owned(), RefCell::new(Vec::new()));
    let index = controller
        .projects()
        .iter()
        .position(|row| row.path == second.path)
        .unwrap() as i32;
    controller.select(index);

    controller
        .remove(&first.path, ProjectRemoval::Unregister, &trash)
        .unwrap();
    assert!(first.path.is_dir(), "unregister leaves the in-root folder on disk");
    assert!(trash.1.borrow().is_empty());
    assert!(!controller.projects().iter().any(|row| row.path == first.path));
    assert_eq!(controller.selection().unwrap().path, second.path);
    assert!(matches!(
        controller.remove(&first.path, ProjectRemoval::Unregister, &trash),
        Err(LauncherError::ProjectNotListed(_))
    ));

    // A rescan keeps the removed in-root project hidden until it is imported again.
    controller.refresh();
    assert!(!controller.projects().iter().any(|row| row.path == first.path));
    controller.register(first.path.clone()).unwrap();
    assert!(controller.projects().iter().any(|row| row.path == first.path));
    controller.select(
        controller
            .projects()
            .iter()
            .position(|row| row.path == second.path)
            .unwrap() as i32,
    );

    controller.remove(&third.path, ProjectRemoval::Trash, &trash).unwrap();
    assert_eq!(*trash.1.borrow(), vec![third.path.clone()]);
    assert_eq!(controller.selection().unwrap().path, second.path);
    assert!(matches!(
        controller.remove(&third.path, ProjectRemoval::Trash, &trash),
        Err(LauncherError::ProjectNotListed(_))
    ));
    controller.remove(&second.path, ProjectRemoval::Trash, &trash).unwrap();
    assert!(controller.selection().is_none());
    assert_eq!(trash.1.borrow().len(), 2);
}

#[test]
fn an_imported_project_is_listed_and_selected() {
    let root = tempfile::tempdir().unwrap();
    let mut controller = controller(root.path());
    let project = controller.create("elsewhere").unwrap();
    let outside = root.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let moved = outside.join("elsewhere");
    fs::rename(&project.path, &moved).unwrap();
    controller.select(-1);
    let imported = controller.register(moved.clone()).unwrap();
    assert_eq!(imported.path, moved);
    assert_eq!(controller.selection().unwrap().path, moved);
    assert!(controller.selection().unwrap().external);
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
    let mut config = store.load_config().unwrap().config;
    config.project_root = temp.path().join("projects");
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("running-project"),
        pid: std::process::id(),
    });
    config.active_sessions.push(EditorSession {
        project_path: temp.path().join("stale-project"),
        pid: exited_pid(),
    });
    store.save_config(&config).unwrap();
    let mut controller = LauncherController::new(store.clone(), config, None);

    controller.refresh();

    let state = fs::read_to_string(store.state_path()).unwrap();
    assert!(state.contains("running-project"), "{state}");
    assert!(!state.contains("stale-project"), "{state}");
}

#[test]
fn a_controller_takes_in_what_another_program_changed_and_keeps_it() {
    let root = tempfile::tempdir().unwrap();
    let mut first = controller(root.path());
    let mut second = LauncherController::new(first.store.clone(), first.config.clone(), None);
    let made_by_first = first.create("made-by-first").unwrap().path;
    let made_by_second = second.create("made-by-second").unwrap().path;
    second.change_graphics_backend(GraphicsBackendPreference::Wgpu).unwrap();

    first.refresh();

    assert_eq!(first.graphics_backend(), GraphicsBackendPreference::Wgpu);
    for controller in [&first, &second] {
        let listed: Vec<_> = controller.projects().iter().map(|project| &project.path).collect();
        assert_eq!(listed, [&made_by_first, &made_by_second]);
        let opened = |path: &Path| {
            let project = controller.projects().iter().find(|project| project.path == path);
            project.unwrap().last_opened_unix
        };
        assert!(opened(&made_by_first).is_some() && opened(&made_by_second).is_some());
    }
}

#[test]
fn the_package_folder_changes_alone_and_is_kept() {
    let root = tempfile::tempdir().unwrap();
    let mut controller = controller(root.path());
    let projects = controller.project_root().to_owned();
    let kits = root.path().join("kits");

    controller.change_package_root(kits.clone()).unwrap();

    assert_eq!(controller.package_root(), kits);
    assert!(kits.is_dir());
    assert_eq!(controller.project_root(), projects);
    let saved = controller.store.load_config().unwrap().config;
    assert_eq!((saved.package_root, saved.project_root), (kits.clone(), projects));
    assert!(matches!(
        controller.change_package_root(PathBuf::new()),
        Err(LauncherError::EmptyPackageRoot)
    ));
    assert_eq!(controller.package_root(), kits);
}

/// What `probe` finds, once it finds something; the launcher follows an
/// editor from a thread of its own.
fn wait_for<T>(mut probe: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(found) = probe() {
            return found;
        }
        assert!(Instant::now() < deadline, "the follower never got there");
        std::thread::sleep(Duration::from_millis(20));
    }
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
fn delete_rule_offers_both_for_an_existing_internal_project() {
    assert!(removable_from_list(false, false));
    assert!(movable_to_trash(false));
}

#[test]
fn delete_rule_offers_both_for_an_existing_external_project() {
    assert!(removable_from_list(true, false));
    assert!(movable_to_trash(false));
}

fn step(step: StartupStep) -> StartupEvent {
    StartupEvent::Step {
        step,
        detail: String::new(),
    }
}

/// A controller listing one project made for the test.
fn with_project(root: &Path, name: &str) -> (LauncherController, PathBuf) {
    let mut controller = controller(root);
    let path = controller.create(name).unwrap().path;
    (controller, path)
}

/// The report the editor `pid` keeps of its start on the project at `path`.
fn editor_report(controller: &LauncherController, path: &Path, pid: u32) -> StartupReport {
    StartupReport::to_dir(controller.store.startup_files(path), pid).unwrap()
}

/// The test in the place of an editor that has a project open, since a lock is
/// per open file. Dropping it closes the project.
struct TestEditor {
    report: StartupReport,
    _lock: EditorLock,
}

impl TestEditor {
    fn open(controller: &LauncherController, path: &Path) -> Self {
        Self {
            _lock: EditorLock::acquire(path, HostMode::Live).unwrap(),
            report: editor_report(controller, path, std::process::id()),
        }
    }

    fn record(&self, event: StartupEvent) {
        self.report.record(event);
    }
}

/// The news, once there are at least `count` of them.
fn news(controller: &mut LauncherController, count: usize) -> Vec<(PathBuf, EditorNews)> {
    let mut seen = Vec::new();
    wait_for(|| {
        seen.extend(controller.take_news());
        (seen.len() >= count).then(|| seen.clone())
    })
}

/// Follow `child` as an editor this launcher started on `path`.
fn follow_spawned(controller: &mut LauncherController, path: &Path, child: Child) {
    let files = controller.store.startup_files(path);
    controller.follow(
        path.to_owned(),
        Watched {
            files,
            log: controller.store.logs_dir().join("editor.log"),
            log_start: 0,
            editor: EditorProcess::Spawned(child),
        },
        OpeningProgress::new(true, unix_now_ms()),
        Vec::new(),
    );
}

#[test]
fn a_restarted_launcher_follows_an_editor_still_opening_by_its_lock() {
    let root = tempfile::tempdir().unwrap();
    let (mut controller, path) = with_project(root.path(), "opening-project");
    let editor = TestEditor::open(&controller, &path);
    editor.record(step(StartupStep::Boot));
    editor.record(step(StartupStep::Import));

    controller.refresh();

    let opening = wait_for(|| {
        controller
            .opening(&path)
            .filter(|opening| opening.running().map(|step| step.step) == Some(StartupStep::Import))
    });
    assert!(!opening.cancellable);
    assert!(!controller.stop_editor(&path), "it is not this launcher's");

    drop(editor);
    let news = news(&mut controller, 1);
    assert_eq!(
        news,
        [(
            path.clone(),
            EditorNews::Ended(OpeningOutcome::Exited {
                status: None,
                during: Some(StartupStep::Import),
                log_tail: Vec::new(),
            })
        )]
    );
    controller.refresh();
    assert!(
        controller.opening(&path).is_some(),
        "a start that did not open stays until it is dismissed"
    );
    controller.dismiss(&path);
    assert!(controller.opening(&path).is_none());
}

#[test]
fn an_editor_that_reports_no_start_counts_as_open_until_it_closes() {
    let root = tempfile::tempdir().unwrap();
    for (name, mode) in [
        ("windowed-project", HostMode::Live),
        ("headless-project", HostMode::Headless),
    ] {
        let (mut controller, path) = with_project(root.path(), name);
        // An earlier editor's start, under way when that editor died.
        editor_report(&controller, &path, std::process::id() + 1).record(step(StartupStep::Import));
        let lock = EditorLock::acquire(&path, mode).unwrap();

        controller.refresh();

        let opening = controller.opening(&path).expect("the editor holds the lock");
        assert_eq!(opening.outcome, Some(OpeningOutcome::Ready), "{mode:?}");
        assert_eq!(opening.snapshot, None, "{mode:?}");
        assert_eq!(controller.editor_open(&path), Some(EditorOpen { since_ms: None }));

        drop(lock);
        assert_eq!(
            news(&mut controller, 1),
            [(path.clone(), EditorNews::Closed { crash: None })]
        );
        assert_eq!(controller.editor_open(&path), None);
    }
}

#[test]
fn an_editor_found_open_is_followed_until_it_closes() {
    let root = tempfile::tempdir().unwrap();
    let (mut controller, path) = with_project(root.path(), "open-project");
    let editor = TestEditor::open(&controller, &path);
    editor.record(step(StartupStep::Window));
    editor.record(StartupEvent::Ready);

    controller.refresh();

    let opening = controller.opening(&path).expect("the editor holds the lock");
    assert_eq!(opening.outcome, Some(OpeningOutcome::Ready));
    assert!(opening.steps().iter().all(|step| step.state == StepState::Done));
    assert!(controller.take_news().is_empty(), "its start ended before");

    drop(editor);
    assert_eq!(
        news(&mut controller, 1),
        [(path.clone(), EditorNews::Closed { crash: None })]
    );
    controller.refresh();
    assert!(controller.opening(&path).is_none());
}

#[test]
fn an_editor_found_after_a_failed_start_or_with_no_lock_is_not_followed() {
    let root = tempfile::tempdir().unwrap();
    let (mut controller, path) = with_project(root.path(), "quiet-project");

    // An editor that reported and exited left its snapshot, not its lock.
    let editor = TestEditor::open(&controller, &path);
    editor.record(step(StartupStep::Import));
    drop(editor);
    controller.refresh();
    assert!(controller.opening(&path).is_none());

    let editor = TestEditor::open(&controller, &path);
    editor.record(StartupEvent::Failed {
        reason: "missing world".into(),
    });
    controller.refresh();
    assert!(controller.opening(&path).is_none());
    drop(editor);

    let editor = TestEditor::open(&controller, &path);
    fs::write(controller.store.startup_files(&path).current(), "{").unwrap();
    controller.refresh();
    assert!(controller.opening(&path).is_none());
    drop(editor);
}

#[test]
fn a_project_with_no_editor_to_start_shows_why_until_dismissed() {
    let root = tempfile::tempdir().unwrap();
    let (mut controller, path) = with_project(root.path(), "no-editor-project");
    let index = controller.selected_index();

    let ProjectOpen::NotStarted(reason) = controller.open(index).unwrap() else {
        panic!("the test binary has no editor beside it");
    };

    assert!(reason.contains("editor"), "{reason}");
    let opening = controller.opening(&path).unwrap();
    assert_eq!(
        opening.outcome,
        Some(OpeningOutcome::NotStarted { reason: reason.clone() })
    );
    assert!(!controller.stop_editor(&path));
    controller.refresh();
    assert!(controller.opening(&path).is_some());
    // Opening again tries again.
    assert_eq!(controller.open(index).unwrap(), ProjectOpen::NotStarted(reason));
    controller.dismiss(&path);
    assert!(controller.opening(&path).is_none());
}

#[test]
fn opening_a_project_that_is_opening_leaves_it_to_its_editor() {
    let root = tempfile::tempdir().unwrap();
    let (mut controller, path) = with_project(root.path(), "busy-project");
    let editor = TestEditor::open(&controller, &path);
    editor.record(step(StartupStep::Boot));
    controller.refresh();
    let index = controller.selected_index();

    assert_eq!(controller.open(index).unwrap(), ProjectOpen::Opening);
    controller.dismiss(&path);
    assert!(
        controller.opening(&path).is_some(),
        "a start under way cannot be dismissed"
    );
    drop(editor);
}

#[test]
fn every_start_followed_is_listed_with_its_log_once_there_is_one() {
    let root = tempfile::tempdir().unwrap();
    let mut controller = controller(root.path());
    let failed = controller.create("not-started-project").unwrap().path;
    let opening = controller.create("opening-project").unwrap().path;
    let editor = TestEditor::open(&controller, &opening);
    editor.record(step(StartupStep::Boot));
    controller.refresh();
    let index = controller
        .projects()
        .iter()
        .position(|project| project.path == failed)
        .unwrap();
    let ProjectOpen::NotStarted(reason) = controller.open(index as i32).unwrap() else {
        panic!("the test binary has no editor beside it");
    };

    let followed: Vec<_> = controller
        .openings()
        .map(|(project, progress)| (project.to_owned(), progress.outcome))
        .collect();
    assert_eq!(
        followed,
        [
            (failed.clone(), Some(OpeningOutcome::NotStarted { reason })),
            (opening.clone(), None),
        ]
    );
    assert_eq!(controller.startup_log(&opening), None);
    let log = log_path(&controller.store, &opening);
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(&log, "editor log\n").unwrap();
    assert_eq!(controller.startup_log(&opening), Some(log));
    drop(editor);
}

#[test]
fn a_start_compares_with_the_last_start_that_opened() {
    let root = tempfile::tempdir().unwrap();
    let (mut controller, path) = with_project(root.path(), "timed-project");
    let editor = TestEditor::open(&controller, &path);
    editor.record(step(StartupStep::Boot));
    std::thread::sleep(Duration::from_millis(5));
    editor.record(step(StartupStep::Import));
    std::thread::sleep(Duration::from_millis(5));
    editor.record(StartupEvent::Ready);
    drop(editor);
    let files = controller.store.startup_files(&path);
    let last = files.read_last().unwrap().unwrap().durations();
    assert_eq!(last.len(), 2);

    let editor = TestEditor::open(&controller, &path);
    editor.record(step(StartupStep::Boot));
    controller.refresh();

    assert_eq!(controller.last_startup(&path), last);
    assert!(controller.last_startup(&root.path().join("elsewhere")).is_empty());
    drop(editor);
}

#[test]
fn an_editor_this_launcher_started_reports_its_start_and_then_how_it_closed() {
    let root = tempfile::tempdir().unwrap();
    for (name, script, crash) in [
        ("closed-project", "sleep 0.5; exit 0", None),
        (
            "crashed-project",
            "sleep 0.5; kill -11 $$",
            Some("signal 11".to_owned()),
        ),
    ] {
        let (mut controller, path) = with_project(root.path(), name);
        let child = Command::new("sh").args(["-c", script]).spawn().unwrap();
        let report = editor_report(&controller, &path, child.id());
        report.record(step(StartupStep::Window));
        report.record(StartupEvent::Ready);

        follow_spawned(&mut controller, &path, child);

        assert_eq!(
            news(&mut controller, 2),
            [
                (path.clone(), EditorNews::Ended(OpeningOutcome::Ready)),
                (path.clone(), EditorNews::Closed { crash }),
            ],
            "{script}"
        );
        assert!(!controller.stop_editor(&path), "an opened editor is not stopped");
        drop(report);
        controller.refresh();
        assert!(controller.opening(&path).is_none());
    }
}

#[test]
fn a_start_this_launcher_began_can_be_stopped_until_it_opens() {
    let root = tempfile::tempdir().unwrap();
    let (mut controller, path) = with_project(root.path(), "cancelled-project");
    let child = Command::new("sleep").arg("30").spawn().unwrap();
    let report = editor_report(&controller, &path, child.id());
    report.record(step(StartupStep::Import));
    follow_spawned(&mut controller, &path, child);
    wait_for(|| controller.opening(&path).filter(|opening| opening.snapshot.is_some()));

    assert!(controller.stop_editor(&path));

    assert_eq!(
        news(&mut controller, 1),
        [(path.clone(), EditorNews::Ended(OpeningOutcome::Cancelled))]
    );
    let opening = wait_for(|| controller.opening(&path).filter(|opening| opening.exited));
    assert!(!controller.stop_editor(&path), "a stopped editor is gone");
    assert_eq!(opening.steps()[3].state, StepState::Cancelled);
    // The stopped editor's lock goes with it.
    drop(report);
    controller.refresh();
    assert!(controller.opening(&path).is_none());
}

#[test]
fn relocate_replaces_a_missing_project_and_keeps_it_on_invalid_destination() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let (mut controller, old_path) = with_project(root.path(), "moved-game");
    let new_path = outside.path().join("moved-game");
    std::fs::rename(&old_path, &new_path).unwrap();
    controller.refresh();
    assert!(controller.projects().iter().any(|p| p.path == old_path && p.missing));

    // An invalid destination (non-project directory) leaves the missing entry alone.
    let bad = outside.path().join("not-a-project");
    std::fs::create_dir(&bad).unwrap();
    assert!(controller.relocate(&old_path, bad).is_err());
    assert!(controller.projects().iter().any(|p| p.path == old_path && p.missing));

    // A valid destination replaces the missing entry and becomes the selection.
    let located = controller.relocate(&old_path, new_path.clone()).unwrap();
    assert_eq!(located.path, new_path);
    assert!(!controller.projects().iter().any(|p| p.path == old_path));
    assert!(controller.projects().iter().any(|p| p.path == new_path && !p.missing));
    assert_eq!(controller.selection().unwrap().path, new_path);

    // Relocating onto the same path keeps the project registered.
    let kept = controller.relocate(&new_path, new_path.clone()).unwrap();
    assert_eq!(kept.path, new_path);
    assert!(controller.projects().iter().any(|p| p.path == new_path));
}
