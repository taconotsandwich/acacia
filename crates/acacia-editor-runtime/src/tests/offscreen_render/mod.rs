use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use super::*;
use crate::test_support::{write_test_manifest, write_test_setting};

/// A project whose player settings ask for 30 frames a second, beside the
/// persistence and testing settings only authoring tools read.
fn project_with_authoring_only_settings() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &[], "");
    for (path, content) in [
        ("settings/player/player.acaciadata", "target_frame_rate = 30\n"),
        ("settings/player/persistence.acaciadata", "max_save_slots = 3\n"),
        (
            "settings/project/testing.acaciadata",
            "json_report = \"ci/results.json\"\n",
        ),
    ] {
        write_test_setting(project.path(), path, content);
    }
    project
}

/// The app a world of the project at `project` is drawn in, loaded as
/// offscreen render loads it.
fn offscreen_world(project: &Path) -> Result<App, PlayError> {
    crate::initialize_editor_registry();
    let mut app = crate::RuntimePlayBackend::build_app();
    let composition = PlayerComposition::new(
        Vec::new(),
        acacia_loader::RendererManifest::default(),
        acacia_runtime::PlayerOutput::Headless,
    );
    load_world(
        &mut app,
        None,
        &composition,
        &acacia_editor_play::backend_contract::minimal_world(),
        project,
    )?;
    Ok(app)
}

#[test]
fn offscreen_world_loads_the_projects_settings_beside_authoring_only_ones() {
    let project = project_with_authoring_only_settings();

    let app = offscreen_world(project.path()).unwrap();

    assert_eq!(app.world.resource::<acacia_app::PlayerSettings>().target_frame_rate, 30);
}

/// The frame is drawn as the client's, without the settings of a package the
/// project does not enable.
#[test]
fn offscreen_world_leaves_out_the_settings_of_a_disabled_package() {
    let project = project_with_authoring_only_settings();
    write_test_setting(project.path(), "settings/project/input.acaciadata", "");

    let app = offscreen_world(project.path()).unwrap();

    assert_eq!(app.world.resource::<acacia_app::PlayerSettings>().target_frame_rate, 30);
}

/// Offscreen preview runs without scripts, so project-scope files no engine
/// provider owns (custom `[ProjectSettings]` / `#[project_settings]`) are left
/// out without failing the frame.
#[test]
fn offscreen_world_leaves_out_unowned_project_settings() {
    let project = project_with_authoring_only_settings();
    write_test_setting(project.path(), "settings/project/combat.acaciadata", "max_combo = 5\n");

    let app = offscreen_world(project.path()).unwrap();

    assert_eq!(app.world.resource::<acacia_app::PlayerSettings>().target_frame_rate, 30);
}

/// An unowned file under `settings/player/` still fails offscreen preview.
#[test]
fn offscreen_world_refuses_unowned_player_settings() {
    let project = project_with_authoring_only_settings();
    write_test_setting(project.path(), "settings/player/unowned.acaciadata", "value = 1\n");

    let error = offscreen_world(project.path())
        .err()
        .expect("unowned player settings must fail the frame");

    assert_eq!(
        error.to_string(),
        "failed to load settings: Cannot load settings 'unowned': no registered settings provider owns that key"
    );
}

/// A malformed engine settings file still fails offscreen preview naming the file.
#[test]
fn offscreen_world_refuses_malformed_engine_settings() {
    let project = project_with_authoring_only_settings();
    write_test_setting(
        project.path(),
        "settings/player/player.acaciadata",
        "target_frame_rate = [broken\n",
    );

    let error = offscreen_world(project.path())
        .err()
        .expect("malformed engine settings must fail the frame");
    let message = error.to_string();
    assert!(message.contains("player.acaciadata"), "got: {message}");
}

fn app_with_shutdown_counter(counter: Arc<AtomicUsize>) -> App {
    let mut app = App::new();
    app.add_shutdown_hook("offscreen-test-counter", move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    app
}

fn app_with_shutdown_failure(counter: Arc<AtomicUsize>) -> App {
    let mut app = App::new();
    app.add_shutdown_hook("offscreen-test-failure", move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        Err("injected offscreen shutdown failure".into())
    });
    app
}

#[test]
fn offscreen_app_success_and_error_shutdown_exactly_once() {
    let success_shutdowns = Arc::new(AtomicUsize::new(0));
    let result = with_offscreen_app(app_with_shutdown_counter(success_shutdowns.clone()), |_| Ok(42_u32));
    assert_eq!(result.unwrap(), 42);
    assert_eq!(success_shutdowns.load(Ordering::SeqCst), 1);

    let error_shutdowns = Arc::new(AtomicUsize::new(0));
    let result = with_offscreen_app::<()>(app_with_shutdown_counter(error_shutdowns.clone()), |_| {
        Err(PlayError::backend("injected render failure"))
    });
    assert!(matches!(result, Err(PlayError::Backend(_))));
    assert_eq!(error_shutdowns.load(Ordering::SeqCst), 1);
}

#[test]
fn offscreen_app_reports_and_combines_shutdown_failures() {
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let error = with_offscreen_app(app_with_shutdown_failure(shutdowns.clone()), |_| Ok(42_u32))
        .expect_err("shutdown failure must fail the operation");
    assert!(
        error.to_string().contains("injected offscreen shutdown failure"),
        "got: {error}"
    );
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);

    let shutdowns = Arc::new(AtomicUsize::new(0));
    let error = with_offscreen_app::<()>(app_with_shutdown_failure(shutdowns.clone()), |_| {
        Err(PlayError::backend("injected render failure"))
    })
    .expect_err("operation and shutdown failures must be combined");
    let message = error.to_string();
    assert!(message.contains("injected render failure"), "got: {message}");
    assert!(
        message.contains("injected offscreen shutdown failure"),
        "got: {message}"
    );
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}
