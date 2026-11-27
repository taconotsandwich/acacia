use super::*;

/// A Play host built without audio refuses a project that enables it, where
/// it would otherwise run the project without its audio.
#[cfg(not(feature = "editor-package-acacia-audio"))]
#[test]
fn play_refuses_a_project_package_this_build_lacks() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-audio"], "");
    let mut app = RuntimePlayBackend::build_scripting_app();
    let error = RuntimePlayBackend::apply_project_engine_packages(&mut app, project.path())
        .expect_err("a project package missing from the build must not reach Play");
    let error = error.to_string();
    assert!(error.contains("`acacia-audio`"), "{error}");
    assert!(error.contains("editor-package-acacia-audio"), "{error}");
}

#[test]
fn play_apps_register_ui_canvas_descriptor() {
    let app = RuntimePlayBackend::build_app();
    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(
        registry.get_by_name("UICanvas").is_some(),
        "play simulation must preserve UICanvas when canonicalizing authoring worlds"
    );
    assert!(
        app.world
            .get_resource::<acacia_ui::UiDocumentAssets>()
            .is_some()
    );
}

#[test]
fn scripting_play_app_registers_tween_runtime() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-tweening"], "");
    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut app, project.path()).unwrap();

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
