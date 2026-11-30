//! Editor Play with the tweening package linked installs the native tween
//! runtime C# scripts drive.

use acacia_editor_runtime::{RuntimePlayBackend, test_support::write_test_manifest};

#[test]
fn scripting_play_app_registers_tween_runtime() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-tweening"], "");
    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(
        &mut app,
        project.path(),
        &["acacia-tweening"],
    )
    .unwrap();

    assert!(
        app.world
            .get_resource::<acacia_tween::runtime::TweenRuntime>()
            .is_some(),
        "scripted editor play must install the native timeline used by C# TweenHandle APIs"
    );
    assert!(
        app.world
            .get_resource::<acacia_tween::TweenRegistry>()
            .is_some(),
        "scripted editor play must install the native tween registry used by C# Tween APIs"
    );
    assert!(
        app.world
            .get_resource::<acacia_tween::CompletionQueueFfi>()
            .is_some(),
        "scripted editor play must install tween completion storage"
    );
}
