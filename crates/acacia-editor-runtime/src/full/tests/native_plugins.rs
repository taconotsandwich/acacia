use super::*;

/// A project that declares a native plugin whose dev dylib has not been built
/// must fail to enter play with a fatal, actionable error - and leave the editor
/// with no active session (never crash it). This proves the manifest resolution
/// and the editor-side surfacing of `setup_native_play_plugins`'s hard error.
#[test]
fn enter_with_unbuilt_native_plugin_fails_actionably() {
    let project = tempfile::tempdir().unwrap();
    let plugin_dir = project.path().join("plugins/ghost");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("Cargo.toml"),
        "[package]\nname = \"ghost\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    write_test_manifest(
        project.path(),
        &[],
        "\n[native_plugins]\nghost = { path = \"plugins/ghost\", importers = false }\n",
    );

    let mut backend = RuntimePlayBackend::new();
    let err = backend
        .enter(&falling_body_world(10.0), project.path())
        .expect_err("an unbuilt native plugin must block entering play");
    let message = err.to_string();
    assert!(
        message.contains("ghost")
            && message.contains("no compiled dylib")
            && message.contains("cargo build"),
        "the error must name the plugin and tell the user to build it: {message}"
    );
    assert!(
        !backend.is_active(),
        "a failed native-plugin load must not leave play active"
    );
}

/// A project that declares a built native plugin loads it into the live play
/// session (the plain fixture is script-less, so it stays in the registry), logs
/// the load, and - after Stop - loads it again on replay into the fresh session.
#[test]
fn enter_loads_built_native_plugin_and_replays() {
    let fixture_dir = build_dylib_fixture("test-plugin");
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(
        project.path(),
        &[],
        &format!(
            "\n[native_plugins]\ndemo = {{ path = {:?}, importers = false }}\n",
            fixture_dir.to_str().unwrap()
        ),
    );

    let mut backend = RuntimePlayBackend::new();
    let result = backend
        .enter(&falling_body_world(10.0), project.path())
        .expect("a project with a built native plugin should enter play");
    assert!(backend.is_active());
    assert!(
        result
            .logs
            .iter()
            .any(|log| log.message.contains("native plugin 'test-plugin'")),
        "entering play must log the loaded native plugin, got {:?}",
        result.logs
    );
    {
        let session = backend.session.as_ref().unwrap();
        assert!(
            session
                .app
                .world
                .get_resource::<acacia_app::app::DylibRegistry>()
                .expect("a native-plugin play session has a dylib registry")
                .is_loaded("test_plugin"),
            "the built native plugin must be loaded into the live play session"
        );
    }

    // Stop, then replay: a second session loads the plugin again into its fresh
    // world (the per-session App and its registry are rebuilt from scratch).
    backend.exit().unwrap();
    assert!(!backend.is_active());
    backend
        .enter(&falling_body_world(10.0), project.path())
        .expect("replaying should load the native plugin again");
    let session = backend.session.as_ref().unwrap();
    assert!(
        session
            .app
            .world
            .get_resource::<acacia_app::app::DylibRegistry>()
            .expect("registry present on replay")
            .is_loaded("test_plugin"),
        "replay must reload the native plugin into the fresh session"
    );
}
