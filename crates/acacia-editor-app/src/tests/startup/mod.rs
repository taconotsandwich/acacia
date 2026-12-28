use super::*;
use acacia_editor_protocol::startup::snapshot::StartupVerdict;

#[test]
fn a_start_from_the_launcher_opens_with_the_boot_step_on_its_backend() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path().join("startup"));
    let startup = EditorStartup::open(Some(files.dir().as_os_str()), "metal");

    let snapshot = files.read_current().unwrap().unwrap();
    assert_eq!(snapshot.pid, std::process::id());
    assert_eq!(snapshot.steps.len(), 1);
    assert_eq!(snapshot.steps[0].step, StartupStep::Boot);
    assert_eq!(snapshot.steps[0].detail, "Metal");

    startup.report(StartupEvent::Step {
        step: StartupStep::Packages,
        detail: String::new(),
    });
    let snapshot = files.read_current().unwrap().unwrap();
    assert_eq!(snapshot.running().map(|step| step.step), Some(StartupStep::Packages));
}

/// A UI world that reports its start to `files` and mounts no document yet.
fn starting_world(files: &StartupFiles) -> World {
    let mut world = World::new();
    world.register_component::<UICanvas>("UICanvas");
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(EditorStartup::open(Some(files.dir().as_os_str()), "ash"));
    world
}

/// Mount a shell document on the primary window whose status line reads
/// `status`.
fn mount_shell(world: &mut World, status: &str) {
    let markup = format!(r#"<html><body><label id="status-context">{status}</label></body></html>"#);
    let canvas = world.spawn();
    world.add_component(canvas, UICanvas::default().with_target_window(PRIMARY_WINDOW_ID));
    let document = Arc::new(acacia_editor_test_support::ui_documents::document(&markup));
    let instance = acacia_ui_mount::MountedUIInstance::mount(world, canvas, document, None);
    world.resource_mut::<UIDocumentStore>().insert(canvas, instance);
}

/// The window opens without the project it was started on, and says why.
#[test]
fn a_start_whose_project_did_not_open_tells_the_reason_in_the_window() {
    let notices = |failure: Option<&str>| {
        let mut app = acacia_app::App::new();
        app.add_resource(EditorPlatform::default());
        let startup = EditorStartup::open(None, "ash");
        if let Some(reason) = failure {
            startup.failed(reason.to_owned());
        }
        install(&mut app, startup);
        let notices = std::mem::take(&mut app.world.resource_mut::<EditorPlatform>().notifications);
        notices
            .into_iter()
            .map(|notice| (notice.kind, notice.message))
            .collect::<Vec<_>>()
    };

    assert_eq!(notices(None), []);
    assert_eq!(
        notices(Some("no <name>.acaprj")),
        [(
            NotificationKind::Error,
            "The project could not be opened: no <name>.acaprj".to_owned()
        )]
    );
}

fn reached_ready(files: &StartupFiles) -> bool {
    let snapshot = files.read_current().unwrap().unwrap();
    matches!(snapshot.verdict, Some(StartupVerdict::Ready { .. }))
}

#[test]
fn ready_is_reported_by_the_frame_that_shows_the_status_line() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path().join("startup"));
    let mut world = starting_world(&files);
    let mut report = ready_reporter();

    report(&mut world);
    assert!(!reached_ready(&files), "no document shows a status line yet");

    mount_shell(&mut world, "Ready");
    report(&mut world);
    assert!(reached_ready(&files));
}

#[test]
fn the_documents_are_not_looked_at_again_after_ready() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path().join("startup"));
    let mut world = starting_world(&files);
    let mut report = ready_reporter();
    mount_shell(&mut world, "Ready");
    report(&mut world);
    assert!(reached_ready(&files));

    // Looking at the documents needs their store; a frame after Ready does
    // not.
    world.remove_resource::<UIDocumentStore>();
    report(&mut world);
}
